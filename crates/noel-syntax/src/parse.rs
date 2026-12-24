//! Incremental parsing with time budgets (design §15.3).
//!
//! After each command, before redisplay, the editor calls
//! [`SyntaxState::update`]: the edits since the last update are applied to
//! the tree with `Tree::edit`, and the text is parsed again incrementally
//! within a time budget. If the budget runs out, the edited old tree stays
//! in use, since its positions are still right, and a worker thread parses
//! a snapshot of the text. [`SyntaxState::poll`] adopts the worker's tree
//! when it is done.

mod pool;

use std::ops::{ControlFlow, Range};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use noel_text::{Edit, Rope, Text};
use tree_sitter::{InputEdit, ParseOptions, ParseState, Parser, Point, Tree};

use crate::language::Lang;
use crate::mhtml::{self, MhtmlTrees};

/// A scheduling pause can outlast the entire budget for a small
/// parse. Charge only the editor thread's work when possible. Large
/// inputs and platforms without the clock keep their elapsed deadlines.
pub(crate) fn short_parse_timeout(bytes: usize, budget: Duration) -> Option<impl Fn() -> bool> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use rustix::time::{ClockId, clock_gettime};
        let now = || Duration::try_from(clock_gettime(ClockId::ThreadCPUTime)).unwrap();
        (bytes <= 4096).then(|| {
            let deadline = now() + budget;
            move || now() >= deadline
        })
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (bytes, budget);
        None::<fn() -> bool>
    }
}

/// Called from a worker thread when its parse is done.
pub type Notifier = Arc<dyn Fn() + Send + Sync>;

/// A buffer's parser and syntax tree.
pub struct SyntaxState {
    pub(crate) layers: crate::layers::Layers,
    pub(crate) items: crate::items::Items,
    lang: Lang,
    pub(crate) sgml_punctuation: Option<usize>,
    parser: Parser,
    tree: Option<Tree>,
    /// The embedded trees of a page: those of
    /// `tree`, and edited along with it, so they are current when it is
    /// and their positions are right when its are.
    mhtml: Option<MhtmlTrees>,
    /// The text tick that `tree`'s positions match.
    tick: u64,
    /// Incremented whenever `tree` is replaced or edited.
    generation: u64,
    /// Whether `tree` is a full parse of the text at `tick`, not an older
    /// tree edited to match it.
    current: bool,
    worker: Option<Worker>,
    visible: bool,
    notifier: Option<Notifier>,
    /// The budget of the last update, for the parse that brings a
    /// worker's tree up to date.
    budget: Duration,
    /// Tests hold the next worker until they send on this channel's
    /// sender.
    #[cfg(test)]
    gate: Option<Receiver<()>>,
}

struct Worker {
    /// The tick of the snapshot being parsed.
    tick: u64,
    result: Receiver<(Tree, Option<MhtmlTrees>)>,
    task: pool::Ticket,
}

impl std::fmt::Debug for SyntaxState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyntaxState")
            .field("lang", &self.lang)
            .field("tick", &self.tick)
            .field("current", &self.current)
            .field("worker", &self.worker.as_ref().map(|w| w.tick))
            .finish_non_exhaustive()
    }
}

impl SyntaxState {
    pub fn new(lang: Lang) -> SyntaxState {
        SyntaxState {
            layers: Default::default(),
            items: Default::default(),
            lang,
            parser: new_parser(lang),
            sgml_punctuation: None,
            tree: None,
            mhtml: None,
            tick: 0,
            generation: 0,
            current: false,
            worker: None,
            visible: true,
            notifier: None,
            budget: Duration::from_millis(50),
            #[cfg(test)]
            gate: None,
        }
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    /// Monotonic counter incremented each time the syntax tree changes.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Sets the function a worker calls when its parse is done, so the
    /// editor can wake up and call [`SyntaxState::poll`]. Workers started
    /// afterwards use it.
    pub fn set_notifier(&mut self, f: Notifier) {
        self.notifier = Some(f);
    }

    /// Give buffers on screen priority over hidden ones, including when
    /// a window switch makes a waiting parse visible.
    pub fn set_visible(&mut self, visible: bool) {
        if self.visible != visible {
            self.visible = visible;
            if let Some(w) = &self.worker {
                w.task.set_visible(visible);
            }
        }
    }

    /// Redisplay can use the edited tree. In wide C translation units,
    /// visiting thousands of siblings can take longer than the edit
    /// budget between parser checkpoints. Hand those directly to a
    /// worker. Commands such as electric indentation get their usual
    /// chance to obtain a fresh tree before choosing a column.
    pub fn update_for_display(&mut self, text: &Text) {
        if matches!(self.lang, Lang::C | Lang::Cpp)
            && text.len() >= 64 << 10
            && self
                .tree
                .as_ref()
                .is_some_and(|tree| tree.root_node().child_count() >= 1024)
        {
            self.update(text, Duration::ZERO);
        } else {
            self.update_for_command(text);
        }
    }

    /// Uses the editor's interactive parse budgets (design §15.3).
    pub fn update_for_command(&mut self, text: &Text) {
        let edit = if text.len() > 1 << 20 {
            Duration::from_millis(1)
        } else if text.len() >= 64 << 10
            && matches!(
                self.lang,
                Lang::Rust
                    | Lang::Go
                    | Lang::JavaScript
                    | Lang::TypeScript
                    | Lang::Tsx
                    | Lang::C
                    | Lang::Cpp
            )
        {
            Duration::from_micros(200)
        } else {
            Duration::from_millis(50)
        };
        // A late initial parse may need edits replayed when it arrives.
        // Its catch-up parse runs on a keystroke, not on file open.
        let budget = if self.tree.is_none() && self.worker.is_none() {
            Duration::from_millis(500)
        } else {
            edit
        };
        self.update(text, budget);
        self.budget = edit;
    }

    /// Brings the tree up to date with `text`: applies the edits since
    /// the last update (or starts over if the change log no longer
    /// reaches back), then parses incrementally for at most `budget`.
    /// If the budget runs out, the edited old tree stays in use and a
    /// worker parses a snapshot. Edits arriving while it waits replace
    /// that snapshot without starting a second foreground parse.
    pub fn update(&mut self, text: &Text, budget: Duration) {
        self.budget = budget;
        self.adopt(text);
        self.apply_edits(text);
        if let Some(worker) = &mut self.worker {
            // An intermediate frame may already have moved the tree to
            // this tick without touching the worker's older snapshot.
            if worker.tick != text.tick()
                && worker
                    .task
                    .supersede(text.changes_since(worker.tick).is_some())
            {
                self.start_worker(text);
            }
        } else if !self.current {
            self.parse(text, budget);
        }
    }

    /// Picks up a finished worker's tree: applies the edits made since
    /// its snapshot, adopts it, and if there were any, parses again within
    /// the last update's budget. Returns whether the tree changed.
    pub fn poll(&mut self, text: &Text) -> bool {
        if !self.adopt(text) {
            return false;
        }
        if !self.current {
            self.parse(text, self.budget);
        }
        true
    }

    /// The tree, whose positions match the text as of the last update or
    /// poll. `None` before the first parse finishes.
    pub fn tree(&self) -> Option<&Tree> {
        self.tree.as_ref()
    }

    /// The tree, if its positions match `text`: no edits since the last
    /// update or poll.
    pub fn tree_for(&self, text: &Text) -> Option<&Tree> {
        self.tree.as_ref().filter(|_| self.tick == text.tick())
    }

    /// The embedded trees of a page, which
    /// are there whenever the tree is, and as current as it is.
    pub fn mhtml_trees(&self) -> Option<&MhtmlTrees> {
        self.mhtml.as_ref()
    }

    /// The embedded trees of a page, if
    /// their positions match `text`.
    pub fn mhtml_trees_for(&self, text: &Text) -> Option<&MhtmlTrees> {
        self.mhtml.as_ref().filter(|_| self.tick == text.tick())
    }

    /// Record the syntax table used in the raw text up to point.
    /// An incomplete block has HTML syntax until its tags pair again.
    pub fn note_page_scan(&mut self, pos: usize) {
        if self.lang == Lang::Mhtml
            && let (Some(page), Some(tree)) = (&mut self.mhtml, &self.tree)
            && !page
                .scanned
                .as_ref()
                .is_some_and(|(r, _)| r.start <= pos && pos <= r.end)
            && let Some(at) = pos.checked_sub(1)
            && let Some(node) = tree.root_node().descendant_for_byte_range(at, pos)
            && node.kind() == "raw_text"
        {
            page.scanned = Some((node.start_byte()..pos, page.edit_lang_at(at).lang()));
        }
    }

    /// Indent-region consults the whole page even when every
    /// line in the selection already has the requested indentation.
    pub fn widen_page(&mut self) {
        if let Some(page) = &mut self.mhtml {
            page.narrowed = None;
        }
    }

    /// SGML syntax properties survive widening. If the start of a
    /// region cuts a tag, its closing angle bracket was a stray '>'
    /// during the scan and remains punctuation until the next edit.
    pub fn note_narrowed_scan(&mut self, text: &Text, region: Range<usize>) {
        // Counting sentences within an embedded block restricts its
        // parser until the next edit. Keep the fragment for structural
        // commands without changing the trees used by redisplay.
        if self.lang == Lang::Mhtml
            && let Some(page) = &mut self.mhtml
        {
            let deadline = Instant::now() + self.budget;
            page.narrowed = page
                .block_range_at(region.start)
                .filter(|(_, block)| region.end <= block.end)
                .and_then(|(lang, block)| {
                    let tree = parse_range(lang.lang(), text, region, None, || {
                        Instant::now() >= deadline
                    })?;
                    Some((block, tree))
                });
            return;
        }
        if self.lang != Lang::Html || region.is_empty() {
            return;
        }
        let Some(tree) = &self.tree else {
            return;
        };
        let root = tree.root_node();
        let Some(leaf) = root.descendant_for_byte_range(region.start, region.start + 1) else {
            return;
        };
        if let Some(tag) = crate::up::chain(root, leaf)
            .find(|n| matches!(n.kind(), "start_tag" | "end_tag" | "self_closing_tag"))
            && tag.start_byte() < region.start
            && tag.end_byte() <= region.end
            && let Some(close) = tag.child(tag.child_count().saturating_sub(1))
            && matches!(close.kind(), ">" | "/>")
            && !close.is_missing()
        {
            self.sgml_punctuation = Some(close.end_byte() - 1);
        }
    }

    /// Embedded language at point, including inline template expressions.
    pub fn embedded_lang_at(&self, text: &Text, pos: usize) -> Option<Lang> {
        let page = self.mhtml_trees_for(text)?;
        if let Some((lang, _)) = page.embedded_at(pos) {
            return Some(lang);
        }
        self.inline_expression(text, pos).map(|(lang, _)| lang)
    }

    /// Bounds of the inline code, excluding the enclosing template delimiters.
    pub fn inline_expression(
        &self,
        text: &Text,
        pos: usize,
    ) -> Option<(Lang, std::ops::Range<usize>)> {
        let page = self.mhtml_trees_for(text)?;
        if self.lang == Lang::Erb {
            let ruby = &page.ruby_ranges;
            let range = ruby.get(ruby.partition_point(|r| r.end <= pos))?;
            return range.contains(&pos).then(|| (Lang::Ruby, range.clone()));
        }
        mhtml::expression_at(self.lang, self.tree_for(text)?, Some(page), pos)
            .map(|(lang, node)| (lang, node.byte_range()))
    }

    /// Whether the tree is a full parse of the text as of the last update
    /// or poll, rather than an older tree edited to match it.
    pub fn is_current(&self) -> bool {
        self.current
    }

    /// Whether a worker thread is parsing.
    pub fn is_parsing(&self) -> bool {
        self.worker.is_some()
    }

    /// A fresh tree for the declaration on the preceding line. A newly
    /// inserted closing delimiter can fall outside the old node's range.
    pub fn closing_line_tree(&self, text: &Text, bol: usize) -> Option<Tree> {
        let end = text.eol(bol);
        let range = self.tree_for(text).map_or(0..end, |tree| {
            let item = enclosing_item(tree, bol);
            item.start.min(bol)..item.end.max(end)
        });
        // A malformed snapshot can split a function into statements.
        // An isolated statement is not enough context to drop existing
        // indentation. Leave the line alone if recovery is ambiguous.
        if range.start == bol && matches!(text.byte_at(bol), Some(b' ' | b'\t')) {
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(1);
        // Reparse Go declarations in isolation. With subtree reuse,
        // retyping a nested call in a composite literal could lose its tab.
        let old = self.tree_for(text).filter(|_| self.lang != Lang::Go);
        parse_range(self.lang, text, range, old, || Instant::now() >= deadline)
            .filter(|t| !t.root_node().has_error())
    }

    /// Align existing trees with the new text for an intermediate
    /// frame. Leave parsing and worker scheduling to the next update.
    pub fn apply_edits(&mut self, text: &Text) {
        if self.tick == text.tick() {
            return;
        }
        self.sgml_punctuation = None;
        let mut unchanged = false;
        if let Some(tree) = &mut self.tree {
            match text.changes_since(self.tick) {
                Some(mut edits) => {
                    let first = edits.next();
                    if self.current
                        && let Some(e) = first
                        && e.tick == text.tick()
                    {
                        unchanged = same_token(self.lang, tree, text, e);
                    }
                    for e in first.into_iter().chain(edits) {
                        let e = input_edit(e);
                        tree.edit(&e);
                        if let Some(m) = &mut self.mhtml {
                            m.edit(&e);
                        }
                    }
                }
                None => {
                    self.tree = None;
                    self.mhtml = None;
                }
            }
        }
        self.tick = text.tick();
        self.generation = self.generation.wrapping_add(1);
        self.current = unchanged;
    }

    /// Parses `text`, whose tick must be `self.tick`, within `budget`, or
    /// else starts a worker.
    fn parse(&mut self, text: &Text, budget: Duration) {
        if budget.is_zero() {
            self.start_worker(text);
            return;
        }
        let deadline = Instant::now() + budget;
        let expired = || Instant::now() >= deadline;
        let rope = text.rope();
        let tree = parse_rope(&mut self.parser, rope, self.tree.as_ref(), expired);
        // The embedded trees are part of the parse, within the same
        // budget.
        let parsed = match tree {
            Some(tree) if self.lang.is_page() => {
                let old = self.tree.as_ref().zip(self.mhtml.as_ref());
                mhtml::parse_page(self.lang, &tree, rope, old, &expired).map(|m| (tree, Some(m)))
            }
            tree => tree.map(|tree| (tree, None)),
        };
        match parsed {
            Some((tree, mhtml)) => {
                self.tree = Some(tree);
                self.mhtml = mhtml;
                self.generation = self.generation.wrapping_add(1);
                self.current = true;
                self.worker = None;
            }
            None => {
                // The worker has the same snapshot and can resume a
                // suspended parser. The foreground gets a fresh parser.
                self.start_worker(text);
            }
        }
    }

    fn start_worker(&mut self, text: &Text) {
        let lang = self.lang;
        let (task, parser) = if let Some(worker) = self.worker.take() {
            // The previous parser belongs to an obsolete snapshot. Make
            // its replacement on the worker only if this job gets to run.
            (worker.task, None)
        } else {
            let Some(task) = pool::ticket(self.visible) else {
                // Thread creation failed. Retry from the edited tree on
                // the next update, never from another snapshot's parser.
                self.parser.reset();
                return;
            };
            (
                task,
                Some(std::mem::replace(&mut self.parser, new_parser(lang))),
            )
        };
        let rope = text.rope().clone();
        let old = self.tree.clone();
        let old_mhtml = self.mhtml.clone();
        let notifier = self.notifier.clone();
        let (tx, rx) = mpsc::channel();
        #[cfg(test)]
        let gate = self.gate.take();
        task.submit(move |stop| {
            #[cfg(test)]
            if let Some(gate) = gate {
                let _ = gate.recv();
            }
            let expired = || stop.load(Ordering::Relaxed);
            let mut parser = parser.unwrap_or_else(|| new_parser(lang));
            let tree = parse_rope(&mut parser, &rope, old.as_ref(), expired);
            let parsed = match tree {
                Some(tree) if lang.is_page() => {
                    let old = old.as_ref().zip(old_mhtml.as_ref());
                    mhtml::parse_page(lang, &tree, &rope, old, &expired).map(|m| (tree, Some(m)))
                }
                tree => tree.map(|tree| (tree, None)),
            };
            if let Some(parsed) = parsed
                && !expired()
                && tx.send(parsed).is_ok()
                && let Some(notify) = notifier
            {
                notify();
            }
        });
        self.worker = Some(Worker {
            tick: self.tick,
            result: rx,
            task,
        });
    }

    /// Adopts a finished worker's tree, with the edits made since its
    /// snapshot applied. Returns whether it did.
    fn adopt(&mut self, text: &Text) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        let (mut tree, mut mhtml) = match worker.result.try_recv() {
            Ok(parsed) => parsed,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                self.worker = None;
                return false;
            }
        };
        let tick = worker.tick;
        self.worker = None;
        let Some(edits) = text.changes_since(tick) else {
            // The worker's tree can't be brought up to date. Keep the
            // edited one, and parse again.
            self.apply_edits(text);
            self.start_worker(text);
            return false;
        };
        let mut edited = false;
        for e in edits {
            let e = input_edit(e);
            tree.edit(&e);
            if let Some(m) = &mut mhtml {
                m.edit(&e);
            }
            edited = true;
        }
        self.mhtml = mhtml;
        self.tree = Some(tree);
        self.tick = text.tick();
        self.generation = self.generation.wrapping_add(1);
        self.current = !edited;
        true
    }
}

/// Tree::edit alone gives the complete new tree when a letter
/// changes strictly inside one token and its kind cannot change.
/// In large Rust and Go files reparsing thousands of top-level items
/// for every letter of a name otherwise takes longer than a frame.
fn same_token(lang: Lang, tree: &Tree, text: &Text, e: &Edit) -> bool {
    if !e.ascii_letter || e.start == 0 {
        return false;
    }
    if lang == Lang::Markdown {
        // A letter beside a word in fenced code cannot change the
        // delimiters or any Markdown punctuation. Its language layer
        // still gets the edit, even when the host needs no reparse.
        return text
            .byte_at(e.start - 1)
            .is_some_and(|b| b == b' ' || b.is_ascii_alphabetic())
            && text
                .byte_at(e.new_end)
                .is_some_and(|b| b.is_ascii_alphabetic())
            && tree
                .root_node()
                .descendant_for_byte_range(e.start, e.start + 1)
                .is_some_and(|n| n.kind() == "code_fence_content" && e.start > n.start_byte());
    }
    if !matches!(lang, Lang::Rust | Lang::Go)
        || ![e.start - 1, e.new_end]
            .into_iter()
            .all(|p| text.byte_at(p).is_some_and(|b| b.is_ascii_alphabetic()))
    {
        return false;
    }
    let root = tree.root_node();
    let Some(node) = root.descendant_for_byte_range(e.start - 1, e.old_end + 1) else {
        return false;
    };
    if node.child_count() != 0 || node.is_error() {
        return false;
    }
    match node.kind() {
        "identifier" | "type_identifier" | "field_identifier" | "package_identifier" => {
            // A keyword or primitive type can alter the surrounding
            // parse. Only inspect short names, independently of file size.
            let len = node.byte_range().len() - (e.old_end - e.start) + (e.new_end - e.start);
            if len > 32 {
                return true;
            }
            let word = text.slice_string(node.start_byte()..node.start_byte() + len);
            let grammar = tree.language();
            grammar.id_for_node_kind(&word, false) == 0
                && grammar.id_for_node_kind(&word, true) == 0
                && !matches!(
                    word.as_str(),
                    "true" | "false" | "bool" | "char" | "str" | "usize" | "isize"
                )
        }
        "comment"
        | "line_comment"
        | "block_comment"
        | "doc_comment"
        | "string_content"
        | "interpreted_string_literal_content"
        | "raw_string_literal_content" => true,
        _ => false,
    }
}

fn new_parser(lang: Lang) -> Parser {
    let mut parser = Parser::new();
    parser
        .set_language(&lang.grammar())
        .expect("every grammar works with this tree-sitter");
    parser
}

/// The top-level node spanning the byte before a position, or the
/// preceding node if the position is between declarations.
pub(crate) fn enclosing_item(tree: &Tree, pos: usize) -> Range<usize> {
    let mut cursor = tree.walk();
    if cursor.goto_first_child_for_byte(pos).is_none() {
        cursor.goto_last_child();
    } else if cursor.node().start_byte() >= pos {
        cursor.goto_previous_sibling();
    }
    cursor.node().byte_range()
}

/// Parse just this range, keeping buffer coordinates. Tree-sitter can
/// reuse subtrees from the full parse outside the changed edges.
pub(crate) fn parse_range(
    lang: Lang,
    text: &Text,
    range: Range<usize>,
    old: Option<&Tree>,
    expired: impl Fn() -> bool,
) -> Option<Tree> {
    let mut parser = new_parser(lang);
    parser
        .set_included_ranges(&[tree_sitter::Range {
            start_byte: range.start,
            end_byte: range.end,
            start_point: point(text.point_at(range.start)),
            end_point: point(text.point_at(range.end)),
        }])
        .ok()?;
    parse_rope(&mut parser, text.rope(), old, expired)
}

/// Use the same scanner character classes for whole buffers, worker
/// snapshots, embedded languages and partial reparses.
pub(crate) fn parse_rope(
    parser: &mut Parser,
    rope: &Rope,
    old: Option<&Tree>,
    expired: impl Fn() -> bool,
) -> Option<Tree> {
    let mut progress = |_: &ParseState| {
        if expired() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    // A lexer can rescan a long suffix many times before tree-sitter
    // calls the progress callback again. Check the same budget every
    // few chunks even within one token (Gleam error recovery).
    let mut reads = 0u32;
    let mut stopped = false;
    let mut input = |byte, _| {
        reads = reads.wrapping_add(1);
        if stopped || (reads.is_multiple_of(32) && expired()) {
            stopped = true;
            return &[][..];
        }
        read(rope, byte)
    };
    let tree = crate::ctype::with_utf8(|| {
        let options = ParseOptions::new().progress_callback(&mut progress);
        parser.parse_with_options(&mut input, old, Some(options))
    });
    if stopped {
        // The lexer saw a false EOF. Neither the tree nor a suspended
        // parser can be reused. The worker must start at the old tree.
        parser.reset();
        return None;
    }
    tree
}

/// The text from `byte` to the end of its rope chunk.
fn read(rope: &Rope, byte: usize) -> &[u8] {
    if byte >= rope.len() {
        return &[];
    }
    let (chunk, start) = rope.chunk(byte);
    &chunk.as_bytes()[byte - start..]
}

pub(crate) fn point(p: noel_text::Point) -> Point {
    Point {
        row: p.row,
        column: p.column,
    }
}

pub(crate) fn input_edit(e: &Edit) -> InputEdit {
    InputEdit {
        start_byte: e.start,
        old_end_byte: e.old_end,
        new_end_byte: e.new_end,
        start_position: point(e.start_point),
        old_end_position: point(e.old_end_point),
        new_end_position: point(e.new_end_point),
    }
}

/// Whether to parse a buffer at all: not if it is larger than `max_size`
/// bytes (`syntax-max-file-size`, 5 MB), or has a line longer than
/// `long_line` characters (`long-line-threshold`, 50 000).
pub fn should_parse(text: &Text, max_size: usize, long_line: usize) -> bool {
    if text.len() > max_size {
        return false;
    }
    // Characters since the last newline, counting the bytes that start
    // one.
    let mut run = 0;
    for chunk in text.rope().chunks() {
        for &b in chunk.as_bytes() {
            if b == b'\n' {
                run = 0;
            } else if b & 0xC0 != 0x80 {
                run += 1;
                if run > long_line {
                    return false;
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use std::sync::{Condvar, Mutex};

    use super::*;

    const SAMPLES: &[(Lang, &str)] = &[
        (
            Lang::Go,
            include_str!("../../../tests/highlight/samples/cache.go"),
        ),
        (
            Lang::Rust,
            include_str!("../../../tests/highlight/samples/ring.rs"),
        ),
        (
            Lang::Tsx,
            include_str!("../../../tests/highlight/samples/TaskList.tsx"),
        ),
        (
            Lang::Yaml,
            include_str!("../../../tests/highlight/samples/deploy.yaml"),
        ),
        (
            Lang::Json,
            include_str!("../../../tests/highlight/samples/fixture.json"),
        ),
        (
            Lang::Starlark,
            include_str!("../../../tests/highlight/samples/BUILD.bazel"),
        ),
    ];

    const LONG: Duration = Duration::from_secs(30);

    fn fresh(lang: Lang, text: &Text) -> Tree {
        parse_rope(&mut new_parser(lang), text.rope(), None, || false).unwrap()
    }

    // A single large string can keep the scanner reading without a
    // parser progress callback. There is no parse budget in the oracle.
    #[test]
    fn cancel_during_a_token_discards_the_partial_parse() {
        let text = Text::from_str(&format!("pub fn f() {{ \"{}\" }}\n", "a".repeat(128 << 10)));
        let mut parser = new_parser(Lang::Gleam);
        assert!(parse_rope(&mut parser, text.rope(), None, || true).is_none());
        let tree = parse_rope(&mut parser, text.rope(), None, || false).unwrap();
        assert!(!tree.root_node().has_error());
        assert_eq!(tree.root_node().end_byte(), text.len());
    }

    fn sexp(state: &SyntaxState) -> String {
        state.tree().unwrap().root_node().to_sexp()
    }

    /// A tiny deterministic PRNG.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }

    const SNIPPETS: &[&str] = &[
        "x",
        "_",
        "1",
        " ",
        "\n",
        "(",
        ")",
        "{",
        "}",
        "[",
        "]",
        "\"",
        "'",
        ",",
        ";",
        ":",
        "=",
        "// note\n",
        "# note\n",
        "foo(bar)",
        "\n\n",
        "\t",
        "é",
        "-",
    ];

    /// Makes a random insertion, deletion or replacement at character
    /// boundaries, and returns its inverse.
    fn random_edit(rng: &mut Rng, text: &mut Text) -> (std::ops::Range<usize>, String) {
        let rope = text.rope();
        let start = rope.floor_char_boundary(rng.below(text.len() + 1));
        let end = rope.floor_char_boundary((start + rng.below(12)).min(text.len()));
        let (end, new) = match rng.below(3) {
            0 => (start, SNIPPETS[rng.below(SNIPPETS.len())]),
            1 => (end, ""),
            _ => (end, SNIPPETS[rng.below(SNIPPETS.len())]),
        };
        let old = text.slice_string(start..end);
        text.replace(start..end, new).unwrap();
        (start..start + new.len(), old)
    }

    #[test]
    fn incremental_updates_match_a_fresh_parse() {
        for (k, &(lang, src)) in SAMPLES.iter().enumerate() {
            let mut text = Text::from_str(src);
            let original = fresh(lang, &text).root_node().to_sexp();
            assert!(!original.contains("ERROR"), "{lang:?} sample has errors");
            let mut state = SyntaxState::new(lang);
            state.update(&text, LONG);
            assert!(state.is_current());
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ k as u64);
            let mut undo = Vec::new();
            let mut compared = 0;
            for _ in 0..300 {
                // Sometimes several edits between updates.
                for _ in 0..1 + rng.below(3) {
                    undo.push(random_edit(&mut rng, &mut text));
                }
                state.update(&text, LONG);
                assert!(state.is_current());
                // Error recovery may legitimately differ between an
                // incremental and a fresh parse, so compare only trees
                // without errors.
                let want = fresh(lang, &text);
                let want = want.root_node();
                if !want.has_error() {
                    let got = state.tree().unwrap().root_node();
                    assert_eq!(got.to_sexp(), want.to_sexp(), "{lang:?}");
                    assert_eq!(got.byte_range(), want.byte_range(), "{lang:?}");
                    compared += 1;
                }
                // Now and then, undo everything: the text is valid again.
                if rng.below(3) == 0 {
                    while let Some((range, old)) = undo.pop() {
                        text.replace(range, &old).unwrap();
                    }
                    state.update(&text, LONG);
                    assert_eq!(sexp(&state), original, "{lang:?}");
                    compared += 1;
                }
            }
            assert!(compared > 50, "{lang:?}: only {compared} comparisons");
        }
    }

    #[test]
    fn edits_inside_tokens_and_changes_to_keywords_agree_with_a_fresh_parse() {
        for (lang, src, name, keyword) in [
            (
                Lang::Go,
                "package p\nfunc f() { var value string; print(value) } // some text",
                "value",
                "var",
            ),
            (
                Lang::Rust,
                "fn f() { let value = \"some text\"; }",
                "value",
                "let",
            ),
        ] {
            let mut text = Text::from_str(src);
            let mut state = SyntaxState::new(lang);
            state.update(&text, LONG);
            for word in [name, "some", keyword] {
                let at = src.find(word).unwrap() + 1;
                text.insert(at, "x").unwrap();
                state.update(&text, LONG);
                assert!(state.is_current());
                let want = fresh(lang, &text);
                if !want.root_node().has_error() {
                    assert_eq!(sexp(&state), want.root_node().to_sexp());
                }
                assert_eq!(
                    state.tree().unwrap().root_node().has_changes(),
                    word != keyword
                );
                text.delete(at..at + 1).unwrap();
                state.update(&text, LONG);
                assert_eq!(sexp(&state), fresh(lang, &text).root_node().to_sexp());
            }
        }
    }

    #[test]
    fn a_local_parse_sees_the_inserted_delimiter_in_buffer_coordinates() {
        let mut text = Text::from_str("package p\n\nimport (\n\t\"time\"\n");
        let mut state = SyntaxState::new(Lang::Go);
        state.update(&text, LONG);
        let bol = text.len();
        text.insert(bol, ")\n").unwrap();
        // Stop between editing the old tree and adopting a fresh one.
        state.apply_edits(&text);
        assert!(!state.is_current());
        let tree = state.closing_line_tree(&text, bol).unwrap();
        let root = tree.root_node();
        assert!(!root.has_error(), "{}", root.to_sexp());
        assert_eq!(root.start_byte(), "package p\n\n".len());
        let close = root.descendant_for_byte_range(bol, bol + 1).unwrap();
        assert_eq!(close.kind(), ")");
        assert_eq!(close.start_position(), point(text.point_at(bol)));
    }

    /// A Rust file of about `kb` kilobytes.
    fn big(kb: usize) -> String {
        let (_, ring) = SAMPLES[1];
        ring.repeat(kb * 1024 / ring.len() + 1)
    }

    /// A notifier, and a function that waits until it has been called `n`
    /// times.
    fn notifier() -> (Notifier, impl Fn(usize)) {
        let calls = Arc::new((Mutex::new(0), Condvar::new()));
        let c = calls.clone();
        let notify: Notifier = Arc::new(move || {
            *c.0.lock().unwrap() += 1;
            c.1.notify_all();
        });
        let wait = move |n: usize| {
            let (lock, cv) = &*calls;
            let guard = lock.lock().unwrap();
            let (guard, timeout) = cv.wait_timeout_while(guard, LONG, |c| *c < n).unwrap();
            drop(guard);
            assert!(!timeout.timed_out(), "no notification after {LONG:?}");
        };
        (notify, wait)
    }

    #[test]
    fn intermediate_frames_leave_parsing_to_the_next_update() {
        for lang in [Lang::C, Lang::Cpp] {
            let mut text = Text::from_str(&"int another_top_level_declaration;\n".repeat(2048));
            let mut state = SyntaxState::new(lang);
            let (notify, wait) = notifier();
            state.set_notifier(notify);
            state.update(&text, LONG);
            text.insert(0, "// 🦀\n").unwrap();
            state.apply_edits(&text);
            assert!(!state.is_current() && !state.is_parsing());
            assert_eq!(
                state.tree_for(&text).unwrap().root_node().end_byte(),
                text.len()
            );
            let (release, gate) = mpsc::channel();
            state.gate = Some(gate);
            state.update_for_display(&text);
            assert!(state.is_parsing());
            assert!(state.budget.is_zero());
            release.send(()).unwrap();
            wait(1);
            assert!(state.poll(&text));
            assert_eq!(sexp(&state), fresh(lang, &text).root_node().to_sexp());
            state.update_for_command(&text);
            assert_eq!(state.budget, Duration::from_micros(200));
        }
    }

    #[test]
    fn an_overrun_keeps_the_edited_tree_and_parses_in_the_background() {
        let mut text = Text::from_str(&big(500));
        let mut state = SyntaxState::new(Lang::Rust);
        let (notify, wait) = notifier();
        state.set_notifier(notify);
        state.update(&text, LONG);
        assert!(state.is_current() && !state.is_parsing());

        // Putting every item in a module means reparsing all of them,
        // which can't be done in no time. The worker waits for `release`.
        let (release, gate) = mpsc::channel();
        state.gate = Some(gate);
        text.insert(0, "mod m {\n").unwrap();
        state.update(&text, Duration::ZERO);
        assert!(!state.is_current() && state.is_parsing());
        // The old tree, edited to match, which highlighting can use.
        let root = state.tree().unwrap().root_node();
        assert_eq!(root.end_byte(), text.len());
        let end = text.line_start(100);
        let spans = crate::highlight::highlight(&state, &text, 0..end);
        assert!(!spans.is_empty());
        assert!(spans.iter().all(|s| s.range.end <= end));

        // Replace the pending snapshot, keeping the edited tree for
        // display. The first gate may still be queued or already open
        // on the worker, so hold the replacement separately.
        let stop = state.worker.as_ref().unwrap().task.cancel.clone();
        let (resume, gate) = mpsc::channel();
        state.gate = Some(gate);
        text.insert(text.len(), "}\n").unwrap();
        text.insert(text.len(), "fn tail() {}\n").unwrap();
        state.apply_edits(&text);
        assert!(!stop.load(Ordering::Relaxed));
        state.update(&text, LONG);
        assert!(stop.load(Ordering::Relaxed));
        assert!(!state.is_current() && !state.poll(&text));
        assert_eq!(state.tree().unwrap().root_node().end_byte(), text.len());

        drop(release);
        resume.send(()).unwrap();
        wait(1);
        assert!(state.poll(&text));
        assert!(state.is_current() && !state.is_parsing());
        assert_eq!(sexp(&state), fresh(Lang::Rust, &text).root_node().to_sexp());
        assert!(!state.poll(&text));
    }

    #[test]
    fn edits_wait_for_the_first_parse() {
        let mut text = Text::from_str(&big(500));
        let mut state = SyntaxState::new(Lang::Rust);
        let (notify, wait) = notifier();
        state.set_notifier(notify);
        let (release, gate) = mpsc::channel();
        state.gate = Some(gate);
        state.update(&text, Duration::ZERO);
        assert!(state.tree().is_none() && state.is_parsing());
        state.update_for_display(&text);
        assert_eq!(state.budget, Duration::from_micros(200));
        state.update(&text, LONG);
        assert!(state.tree().is_none() && state.is_parsing());
        // An edit after the snapshot and before the wake must be
        // replayed even when no further update preceded the poll.
        text.insert(0, "// first\n").unwrap();
        release.send(()).unwrap();
        wait(1);
        assert!(state.poll(&text));
        assert!(state.is_current());
        assert_eq!(sexp(&state), fresh(Lang::Rust, &text).root_node().to_sexp());
    }

    #[test]
    fn a_gap_in_the_change_log_means_a_full_parse() {
        let mut text = Text::from_str(SAMPLES[0].1);
        let mut state = SyntaxState::new(Lang::Go);
        state.update(&text, LONG);
        for _ in 0..5000 {
            text.insert(text.len(), "\n").unwrap();
        }
        assert!(text.changes_since(state.tick).is_none());
        text.insert(text.len(), "var x = 1\n").unwrap();
        state.update(&text, LONG);
        assert!(state.is_current());
        assert_eq!(sexp(&state), fresh(Lang::Go, &text).root_node().to_sexp());
    }

    #[test]
    fn a_finished_snapshot_older_than_the_change_log_is_never_published() {
        let mut text = Text::from_str(&big(100));
        let mut state = SyntaxState::new(Lang::Rust);
        let (notify, wait) = notifier();
        state.set_notifier(notify);
        state.update(&text, Duration::ZERO);
        wait(1);
        // Change the text before handling the first result. It cannot be
        // used even as a temporary tree once the log no longer reaches it.
        for _ in 0..5000 {
            text.insert(text.len(), "\n").unwrap();
        }
        text.insert(text.len(), "fn last() {}\n").unwrap();
        assert!(text.changes_since(state.tick).is_none());
        assert!(!state.poll(&text));
        assert!(state.tree().is_none() && state.is_parsing());
        wait(2);
        assert!(state.poll(&text));
        assert!(state.is_current());
        assert_eq!(sexp(&state), fresh(Lang::Rust, &text).root_node().to_sexp());
    }

    #[test]
    fn dropping_the_state_stops_its_worker() {
        let text = Text::from_str(&big(2000));
        let mut state = SyntaxState::new(Lang::Rust);
        state.update(&text, Duration::ZERO);
        assert!(state.is_parsing());
        let cancel = state.worker.as_ref().unwrap().task.cancel.clone();
        drop(state);
        assert!(cancel.load(Ordering::Relaxed));
    }

    #[test]
    fn should_parse_checks_size_and_line_length() {
        let t = Text::from_str("ab\ncdé\n");
        assert!(should_parse(&t, 100, 3));
        assert!(!should_parse(&t, 6, 3));
        assert!(!should_parse(&t, 100, 2));
        // Characters, not bytes.
        let t = Text::from_str(&"é".repeat(10));
        assert!(should_parse(&t, 100, 10));
        assert!(!should_parse(&t, 100, 9));
        assert!(should_parse(&Text::new(), 0, 0));
    }
}
