//! Searching the rope with `regex-cursor` (design §8.6): forward, backward
//! and anchored, for Emacs regexps (translated by [`crate::regex`]) and
//! literal strings.

use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use regex_cursor::engines::meta;
use regex_cursor::regex_automata::Anchored;
use regex_cursor::regex_automata::util::captures::Captures;
use regex_cursor::{Cursor, Input};
use ropey::{ChunkCursor, RopeSlice};

use crate::Text;
use crate::regex::{
    BoundaryKind, RegexError, SyntaxTable, Translated, literal, separator, translate_with_syntax,
};

thread_local! {
    /// The flag that ends a long search early ([`watch_quit`]).
    static QUIT: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// Has this thread's searches for long patterns give up, finding
/// nothing, once `flag` is set: the editor's quit flag, which `C-g`
/// sets, as a search in Emacs quits. `None` has them run to their end.
pub fn watch_quit(flag: Option<Arc<AtomicBool>>) {
    QUIT.with(|q| *q.borrow_mut() = flag);
}

fn quit_requested() -> bool {
    QUIT.with(|q| {
        q.borrow()
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Relaxed))
    })
}

/// A pattern longer than this, in bytes, is long ([`Regex::long`]).
const LONG_PATTERN: usize = 1024;

#[derive(Clone, Debug)]
enum Engine {
    Rope(meta::Regex),
    Backref(Box<Backref>),
}

#[derive(Clone, Debug)]
struct Backref {
    re: fancy_regex::Regex,
    first: Option<fancy_regex::ByteSet>,
    max_bytes: Option<usize>,
}

/// An upper bound on the bytes a match can consume, for searching one
/// block at a time. Count characters first, since folding case can change
/// their byte width. Only the translator's one-character boundary probes
/// use lookaround. Unknown or unbounded widths need the full search range.
fn max_match_bytes(pattern: &str) -> Option<usize> {
    use fancy_regex::Expr;

    fn width(expr: &Expr, groups: &mut Vec<usize>) -> Option<usize> {
        match expr {
            Expr::Empty | Expr::Assertion(_) | Expr::LookAround(..) => Some(0),
            Expr::Literal { val, .. } => Some(val.chars().count()),
            Expr::Any { .. } | Expr::Delegate { .. } => Some(1),
            Expr::Group(child) => {
                let n = groups.len();
                groups.push(0);
                let size = width(child, groups)?;
                groups[n] = size;
                Some(size)
            }
            Expr::Backref { group, .. } => groups.get(*group).copied(),
            Expr::Repeat { child, hi, .. } => width(child, groups)?.checked_mul(*hi),
            Expr::Concat(parts) => parts
                .iter()
                .try_fold(0usize, |n, p| n.checked_add(width(p, groups)?)),
            Expr::Alt(parts) => parts
                .iter()
                .try_fold(0usize, |n, p| Some(n.max(width(p, groups)?))),
            _ => None,
        }
    }

    let tree = Expr::parse_tree(pattern).ok()?;
    width(&tree.expr, &mut vec![0])?.checked_mul(4)
}

enum Direction {
    Forward,
    Backward,
    Here,
}

/// A compiled search pattern.
#[derive(Clone, Debug)]
pub struct Regex {
    engine: Engine,
    user_groups: Vec<usize>,
    boundaries: Vec<(usize, BoundaryKind)>,
    syntax: SyntaxTable,
    /// Whether the pattern is a long one: a big yank searched for, or a
    /// symbol that fills the buffer. Looking for one from every position
    /// at once, as the automaton does, can take its length times the
    /// text's, so it is tried at one position after another, as Emacs's
    /// matcher goes, which a quit can come between.
    long: bool,
    /// For a long pattern, where it may start: at a boundary it begins
    /// with, and with a literal's first character.
    lead: Option<BoundaryKind>,
    first: Option<(char, bool)>,
}

impl Regex {
    /// Compiles an Emacs regexp using text mode's syntax table. With
    /// `case_fold`, letters match either case (`case-fold-search`).
    pub fn new(pattern: &str, case_fold: bool) -> Result<Regex, RegexError> {
        Self::compile_emacs(pattern, case_fold, SyntaxTable::text_mode())
    }

    /// Compiles an Emacs regexp using a mode's ASCII word and symbol
    /// characters for `\w`, `\s_`, `\<`, `\>`, `\_<`, `\_>`, `\b` and `\B`.
    pub fn new_with_syntax(
        pattern: &str,
        case_fold: bool,
        word_ascii: &str,
        symbol_ascii: &str,
    ) -> Result<Regex, RegexError> {
        Self::compile_emacs(
            pattern,
            case_fold,
            SyntaxTable::new(word_ascii, symbol_ascii),
        )
    }

    fn compile_emacs(
        pattern: &str,
        case_fold: bool,
        syntax: SyntaxTable,
    ) -> Result<Regex, RegexError> {
        let t = translate_with_syntax(pattern, &syntax)?;
        if t.backrefs {
            return Self::backref(t, case_fold, syntax);
        }
        Regex::build(
            &t.pattern,
            case_fold,
            true,
            t.user_groups,
            t.boundaries,
            syntax,
        )
    }

    fn backref(t: Translated, case_fold: bool, syntax: SyntaxTable) -> Result<Regex, RegexError> {
        let mut options = fancy_regex::RegexOptionsBuilder::new();
        options
            .case_insensitive(case_fold)
            .build_delegate_prefilter(false);
        let first = options.start_bytes(&t.pattern).ok().flatten();
        let max_bytes = max_match_bytes(&t.pattern);
        let re = options.build(t.pattern).map_err(|e| RegexError {
            message: format!("Invalid regexp: {e}"),
            unsupported: false,
        })?;
        Ok(Regex {
            engine: Engine::Backref(Box::new(Backref {
                re,
                first,
                max_bytes,
            })),
            user_groups: t.user_groups,
            boundaries: t.boundaries,
            syntax,
            long: false,
            lead: None,
            first: None,
        })
    }

    /// A literal string. With `lax_whitespace`, a run of spaces matches
    /// any run of spaces and tabs. Its automaton has no size limit, as
    /// the literal's size bounds it: a long one, like a big yank searched
    /// for, still compiles.
    pub fn literal(s: &str, case_fold: bool, lax_whitespace: bool) -> Regex {
        let mut re = Regex::build(
            &literal(s, lax_whitespace),
            case_fold,
            false,
            Vec::new(),
            Vec::new(),
            SyntaxTable::text_mode(),
        )
        .expect("an escaped literal always compiles");
        // A space may stand for a run of blanks.
        re.first = s
            .chars()
            .next()
            .filter(|c| !c.is_whitespace())
            .map(|c| (c, case_fold));
        re
    }

    /// Words or symbols separated by anything else, as `word-search-regexp`
    /// and `isearch-symbol-regexp` match them: `words` in order, each
    /// literal, with a run of separators between them, and before them
    /// with `lead`, after them with `trail`, or alone if there are none.
    /// Separators are what isn't a word, or with `symbols` a word or
    /// symbol, in a mode whose ASCII ones are letters, digits and `ascii`.
    pub fn separated(
        words: &[&str],
        lead: bool,
        trail: bool,
        ascii: &str,
        symbols: bool,
        case_fold: bool,
    ) -> Regex {
        let sep = separator(ascii, symbols);
        let words: Vec<String> = words.iter().map(|w| literal(w, false)).collect();
        let mut pattern = String::new();
        if lead || words.is_empty() {
            pattern.push_str(&sep);
        }
        pattern.push_str(&words.join(&sep));
        if trail && !words.is_empty() {
            pattern.push_str(&sep);
        }
        // No size limit, as for a literal: the words' size bounds it.
        Regex::build(
            &pattern,
            case_fold,
            false,
            Vec::new(),
            Vec::new(),
            SyntaxTable::text_mode(),
        )
        .expect("separated words always compile")
    }

    #[cfg(test)]
    fn compile(pattern: &str, case_fold: bool) -> Result<Regex, RegexError> {
        Regex::build(
            pattern,
            case_fold,
            true,
            Vec::new(),
            Vec::new(),
            SyntaxTable::text_mode(),
        )
    }

    /// Compiles a pattern, its automaton's size limited with `limited`.
    fn build(
        pattern: &str,
        case_fold: bool,
        limited: bool,
        user_groups: Vec<usize>,
        boundaries: Vec<(usize, BoundaryKind)>,
        syntax: SyntaxTable,
    ) -> Result<Regex, RegexError> {
        // A boundary the whole pattern begins with, when no alternative
        // could begin without it.
        let lead = boundaries
            .first()
            .filter(|(group, _)| *group == 1 && pattern.starts_with("()") && !pattern.contains('|'))
            .map(|&(_, kind)| kind);
        let long = pattern.len() > LONG_PATTERN;
        let pattern = if case_fold {
            format!("(?i:{pattern})")
        } else {
            pattern.to_string()
        };
        let mut builder = meta::Regex::builder();
        if !limited {
            builder.configure(meta::Regex::config().nfa_size_limit(None));
        }
        builder
            .build(&pattern)
            .map(|re| Regex {
                engine: Engine::Rope(re),
                user_groups,
                boundaries,
                syntax,
                long,
                lead,
                first: None,
            })
            .map_err(|e| RegexError {
                message: format!("Invalid regexp: {e}"),
                unsupported: false,
            })
    }

    /// Capturing groups, not counting the whole match.
    pub fn groups(&self) -> usize {
        if let Engine::Rope(re) = &self.engine
            && self.boundaries.is_empty()
        {
            re.captures_len().saturating_sub(1)
        } else {
            self.user_groups.len().saturating_sub(1)
        }
    }
}

/// A match: the whole match and each group that took part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    groups: Vec<Option<Range<usize>>>,
}

impl Match {
    /// A match of `range` with no groups, as the match data is after a
    /// replacement.
    pub fn from_range(range: Range<usize>) -> Match {
        Match {
            groups: vec![Some(range)],
        }
    }

    /// Map the endpoints of the match and all its participating groups,
    /// including a group whose original text was edited or deleted.
    pub fn map_positions(&self, mut map: impl FnMut(usize) -> usize) -> Match {
        Match {
            groups: self
                .groups
                .iter()
                .map(|g| g.as_ref().map(|r| map(r.start)..map(r.end)))
                .collect(),
        }
    }

    /// The match moved by `delta` bytes, after text before it changed.
    pub fn shifted(&self, delta: isize) -> Match {
        self.map_positions(|p| p.saturating_add_signed(delta))
    }

    pub fn start(&self) -> usize {
        self.range().start
    }

    pub fn end(&self) -> usize {
        self.range().end
    }

    pub fn range(&self) -> Range<usize> {
        self.groups[0].clone().expect("group 0 always matches")
    }

    /// Group `i` (0 is the whole match), if it took part in the match.
    pub fn group(&self, i: usize) -> Option<Range<usize>> {
        self.groups.get(i).cloned().flatten()
    }

    /// Groups 0 to the last, as `match-data` lists them.
    pub fn len(&self) -> usize {
        self.groups.len()
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
}

impl Text {
    fn input(&self, range: Range<usize>) -> Input<RopeCursor<'_>> {
        // The engine must see the restriction as the entire haystack,
        // including for anchors. Its offsets are relative to this slice.
        let base = self.point_min();
        let slice = self.rope().slice(base..self.point_max());
        Input::new(RopeCursor::new(slice)).range(range.start - base..range.end - base)
    }

    fn build_match(&self, re: &Regex, caps: &Captures) -> Match {
        let base = self.point_min();
        let groups = if re.boundaries.is_empty() {
            (0..caps.group_len())
                .map(|i| caps.get_group(i).map(|s| base + s.start..base + s.end))
                .collect()
        } else {
            re.user_groups
                .iter()
                .map(|&i| caps.get_group(i).map(|s| base + s.start..base + s.end))
                .collect()
        };
        Match { groups }
    }

    fn check_boundary(&self, pos: usize, kind: BoundaryKind, syntax: &SyntaxTable) -> bool {
        let before = self.char_before(pos).filter(|_| pos > self.point_min());
        let after = self.char_at(pos).filter(|_| pos < self.point_max());
        match kind {
            BoundaryKind::WordStart => {
                !before.is_some_and(|c| syntax.is_word_char(c))
                    && after.is_some_and(|c| syntax.is_word_char(c))
            }
            BoundaryKind::WordEnd => {
                before.is_some_and(|c| syntax.is_word_char(c))
                    && !after.is_some_and(|c| syntax.is_word_char(c))
            }
            BoundaryKind::WordBound => {
                pos == self.point_min()
                    || pos == self.point_max()
                    || (before.is_some_and(|c| syntax.is_word_char(c))
                        != after.is_some_and(|c| syntax.is_word_char(c)))
            }
            BoundaryKind::NotWordBound => {
                pos > self.point_min()
                    && pos < self.point_max()
                    && (before.is_some_and(|c| syntax.is_word_char(c))
                        == after.is_some_and(|c| syntax.is_word_char(c)))
            }
            BoundaryKind::SymStart => {
                !before.is_some_and(|c| syntax.is_symbol_or_word_char(c))
                    && after.is_some_and(|c| syntax.is_symbol_or_word_char(c))
            }
            BoundaryKind::SymEnd => {
                before.is_some_and(|c| syntax.is_symbol_or_word_char(c))
                    && !after.is_some_and(|c| syntax.is_symbol_or_word_char(c))
            }
        }
    }

    /// Returns `None` if every active boundary probe in `caps` holds, or
    /// `Some(pos)` with the byte offset of the first failing probe.
    fn failed_boundary(&self, re: &Regex, caps: &Captures) -> Option<usize> {
        for &(group, kind) in &re.boundaries {
            if let Some(span) = caps.get_group(group)
                && !self.check_boundary(self.point_min() + span.start, kind, &re.syntax)
            {
                return Some(self.point_min() + span.start);
            }
        }
        None
    }

    fn captures(
        &self,
        re: &Regex,
        engine: &meta::Regex,
        input: Input<RopeCursor<'_>>,
    ) -> Option<Match> {
        let mut caps: Captures = engine.create_captures();
        engine.search_captures(input, &mut caps);
        if !caps.is_match() {
            return None;
        }
        Some(self.build_match(re, &caps))
    }

    /// Backreferences need contiguous text. Divide candidate starts into
    /// blocks in search order, including overlapping backward matches. Each
    /// block also needs the longest possible match after its last start,
    /// and one character on either side for anchors and word boundaries.
    fn search_backref(
        &self,
        pattern: &Backref,
        range: Range<usize>,
        direction: Direction,
    ) -> Option<Match> {
        let block = pattern.max_bytes.map_or(usize::MAX, |n| n.max(16 * 1024));
        let mut pos = match direction {
            Direction::Backward => range.end,
            _ => range.start,
        };
        let mut text = String::new();
        loop {
            let (first, last) = match direction {
                Direction::Here => (pos, pos),
                Direction::Forward => (
                    pos,
                    self.rope()
                        .floor_char_boundary(pos.saturating_add(block).min(range.end)),
                ),
                Direction::Backward => (
                    self.rope()
                        .ceil_char_boundary(pos.saturating_sub(block).max(range.start)),
                    pos,
                ),
            };
            let end = pattern.max_bytes.map_or(range.end, |n| {
                self.rope()
                    .floor_char_boundary(last.saturating_add(n).min(range.end))
            });
            let base = self.prev_char_pos(first).max(self.point_min());
            text.clear();
            for chunk in self
                .slice(base..self.next_char_pos(end).min(self.point_max()))
                .chunks()
            {
                if quit_requested() {
                    return None;
                }
                text.push_str(chunk);
            }
            let input = fancy_regex::RegexInput::new(text.as_str())
                .range(first - base..end - base)
                .anchored(true);
            loop {
                let i = pos - base;
                if quit_requested() {
                    return None;
                }
                if pattern
                    .first
                    .is_none_or(|bytes| text.as_bytes().get(i).is_some_and(|&b| bytes.contains(b)))
                    && let Some(caps) = pattern.re.captures_input(input.clone().from_pos(i)).ok()?
                {
                    let groups = caps
                        .iter()
                        .map(|g| g.map(|m| base + m.start()..base + m.end()))
                        .collect();
                    return Some(Match { groups });
                }
                match direction {
                    Direction::Forward if pos < range.end => {
                        pos += text[i..].chars().next()?.len_utf8()
                    }
                    Direction::Backward if pos > range.start => {
                        pos -= text[..i].chars().next_back()?.len_utf8()
                    }
                    _ => return None,
                }
                if pos < first || pos > last {
                    break;
                }
            }
        }
    }

    /// The first match starting at or after `from` and ending by `bound`
    /// (`re-search-forward`). Assertions like `^` and `\b` see the text
    /// outside the range.
    pub fn search_forward(&self, re: &Regex, from: usize, bound: usize) -> Option<Match> {
        if bound > self.len() {
            return None;
        }
        let from = from.max(self.point_min());
        let bound = bound.min(self.point_max());
        if from > bound {
            return None;
        }
        let engine = match &re.engine {
            Engine::Rope(engine) => engine,
            Engine::Backref(engine) => {
                return self.search_backref(engine, from..bound, Direction::Forward);
            }
        };
        if re.long {
            let mut pos = from;
            loop {
                if quit_requested() {
                    return None;
                }
                if self.may_start(re, pos)
                    && let Some(m) = self.match_at(re, pos, bound)
                {
                    return Some(m);
                }
                if pos >= bound {
                    return None;
                }
                pos = self.next_char_pos(pos);
            }
        }
        if re.boundaries.is_empty() {
            return self.captures(re, engine, self.input(from..bound));
        }
        let mut caps: Captures = engine.create_captures();
        let mut cur = from;
        loop {
            engine.search_captures(self.input(cur..bound), &mut caps);
            if !caps.is_match() {
                return None;
            }
            let span = caps.get_group(0).unwrap();
            let whole = self.point_min() + span.start..self.point_min() + span.end;
            match self.failed_boundary(re, &caps) {
                None => return Some(self.build_match(re, &caps)),
                Some(bpos) => {
                    if bpos > whole.start
                        && whole.end > whole.start
                        && let Some(m) =
                            self.match_at(re, whole.start, self.prev_char_pos(whole.end))
                    {
                        return Some(m);
                    }
                    if whole.start >= bound {
                        return None;
                    }
                    cur = self.next_char_pos(whole.start);
                }
            }
        }
    }

    /// The match starting nearest before `from`, at or after `bound`, and
    /// ending by `from` (`re-search-backward`). It searches forward in a
    /// window before `from`, doubling the window until a match turns up.
    pub fn search_backward(&self, re: &Regex, from: usize, bound: usize) -> Option<Match> {
        if from > self.len() {
            return None;
        }
        let from = from.min(self.point_max());
        let bound = bound.max(self.point_min());
        if bound > from {
            return None;
        }
        let engine = match &re.engine {
            Engine::Rope(engine) => engine,
            Engine::Backref(engine) => {
                return self.search_backref(engine, bound..from, Direction::Backward);
            }
        };
        if re.long {
            let mut pos = from;
            loop {
                if quit_requested() {
                    return None;
                }
                if self.may_start(re, pos)
                    && let Some(m) = self.match_at(re, pos, from)
                {
                    return Some(m);
                }
                if pos <= bound {
                    return None;
                }
                pos = self.prev_char_pos(pos);
            }
        }
        let mut size = 1024;
        loop {
            let lo = from.saturating_sub(size).max(bound);
            let lo = self.rope().floor_char_boundary(lo).max(bound);
            if re.boundaries.is_empty() {
                // The last of the non-overlapping matches, then any later one
                // that overlaps it, searching on from each next start.
                let last = engine.find_iter(self.input(lo..from)).last();
                if let Some(m) = last {
                    let mut start = self.point_min() + m.start();
                    while start < from {
                        match engine.find(self.input(self.next_char_pos(start)..from)) {
                            Some(m) => start = self.point_min() + m.start(),
                            None => break,
                        }
                    }
                    let mut input = self.input(start..from);
                    input.set_anchored(Anchored::Yes);
                    return self.captures(re, engine, input);
                }
            } else {
                let mut best: Option<Match> = None;
                let mut cur = lo;
                while let Some(m) = self.search_forward(re, cur, from) {
                    let s = m.start();
                    best = Some(m);
                    if s >= from {
                        break;
                    }
                    cur = self.next_char_pos(s);
                }
                if best.is_some() {
                    return best;
                }
            }
            if lo == bound {
                return None;
            }
            size *= 2;
        }
    }

    /// Whether a long pattern could match from `pos`: at the boundary it
    /// begins with, and on a literal's first character. With case
    /// folding only ASCII is told apart, as letters outside it fold to
    /// ASCII ones.
    fn may_start(&self, re: &Regex, pos: usize) -> bool {
        if let Some(kind) = re.lead
            && !self.check_boundary(pos, kind, &re.syntax)
        {
            return false;
        }
        match (re.first, self.char_at(pos)) {
            (Some(_), None) => false,
            (Some((first, false)), Some(c)) => c == first,
            (Some((first, true)), Some(c)) if first.is_ascii() && c.is_ascii() => {
                c.eq_ignore_ascii_case(&first)
            }
            _ => true,
        }
    }

    /// The match starting exactly at `pos` and ending by `bound`
    /// (`looking-at`).
    pub fn match_at(&self, re: &Regex, pos: usize, bound: usize) -> Option<Match> {
        if bound > self.len() {
            return None;
        }
        let bound = bound.min(self.point_max());
        if pos > bound || pos < self.point_min() {
            return None;
        }
        let engine = match &re.engine {
            Engine::Rope(engine) => engine,
            Engine::Backref(engine) => {
                return self.search_backref(engine, pos..bound, Direction::Here);
            }
        };
        if re.boundaries.is_empty() {
            let mut input = self.input(pos..bound);
            input.set_anchored(Anchored::Yes);
            return self.captures(re, engine, input);
        }
        let mut caps: Captures = engine.create_captures();
        let mut limit = bound;
        loop {
            let mut input = self.input(pos..limit);
            input.set_anchored(Anchored::Yes);
            engine.search_captures(input, &mut caps);
            if !caps.is_match() {
                return None;
            }
            let span = caps.get_group(0).unwrap();
            let whole = self.point_min() + span.start..self.point_min() + span.end;
            match self.failed_boundary(re, &caps) {
                None => return Some(self.build_match(re, &caps)),
                Some(bpos) if bpos > pos && whole.end > pos => {
                    limit = self.prev_char_pos(whole.end);
                }
                Some(_) => return None,
            }
        }
    }
}

/// A [`regex_cursor::Cursor`] over a rope's chunks. Ropey never splits a
/// character between chunks, so the cursor is UTF-8 aware.
#[derive(Clone)]
pub struct RopeCursor<'a> {
    chunks: ChunkCursor<'a>,
    len: usize,
}

impl<'a> RopeCursor<'a> {
    pub fn new(slice: RopeSlice<'a>) -> RopeCursor<'a> {
        RopeCursor {
            chunks: slice.chunk_cursor(),
            len: slice.len(),
        }
    }
}

impl Cursor for RopeCursor<'_> {
    fn chunk(&self) -> &[u8] {
        self.chunks.chunk().as_bytes()
    }

    fn advance(&mut self) -> bool {
        self.chunks.next()
    }

    fn backtrack(&mut self) -> bool {
        self.chunks.prev()
    }

    fn total_bytes(&self) -> Option<usize> {
        Some(self.len)
    }

    fn offset(&self) -> usize {
        self.chunks.byte_offset()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex_cursor::Input;
    use regex_cursor::engines::meta::Regex;
    use ropey::Rope;

    #[test]
    fn finds_matches_across_chunks() {
        let mut text = String::new();
        for i in 0..5000 {
            text.push_str(&format!("line {i} fn foo_{i}() {{}}\n"));
        }
        let rope = Rope::from_str(&text);
        assert!(rope.chunks().count() > 10, "test needs many chunks");
        let re = Regex::new(r"\bfoo_4999\b").unwrap();
        let m = re
            .find(Input::new(RopeCursor::new(rope.slice(..))))
            .unwrap();
        assert_eq!(&text[m.start()..m.end()], "foo_4999");
        let words = Regex::new(r"\<line\>").unwrap();
        assert_eq!(
            words
                .find_iter(Input::new(RopeCursor::new(rope.slice(..))))
                .count(),
            5000
        );
        let re = Regex::new(r"é+").unwrap();
        let rope = Rope::from_str(&"aé".repeat(3000));
        assert_eq!(
            re.find_iter(Input::new(RopeCursor::new(rope.slice(..))))
                .count(),
            3000
        );
    }
}

#[cfg(test)]
mod separated_tests {
    use super::*;

    fn find(re: &Regex, s: &str) -> Option<String> {
        let t = Text::from_str(s);
        t.search_forward(re, 0, t.len())
            .map(|m| t.slice_string(m.range()))
    }

    #[test]
    fn separators_follow_the_modes_ascii_words() {
        // Text mode: `'` is in a word; `_` separates words.
        let text = Regex::separated(&["don", "t"], false, false, "$%'", false, false);
        assert_eq!(find(&text, "don't don t"), Some("don t".into()));
        let text = Regex::separated(&["foo", "bar"], false, false, "$%'", false, false);
        assert_eq!(find(&text, "foo_bar"), Some("foo_bar".into()));
        // Python: `'` separates words. Go: `_` is in them.
        let py = Regex::separated(&["don", "t"], false, false, "", false, false);
        assert_eq!(find(&py, "we don't"), Some("don't".into()));
        let go = Regex::separated(&["foo", "bar"], false, false, "$_", false, false);
        assert_eq!(find(&go, "foo_bar foo bar"), Some("foo bar".into()));
    }

    #[test]
    fn symbol_separators_leave_out_non_ascii_symbols() {
        let re = Regex::separated(&["a", "b"], false, false, "$%'&*+-/<=>_|", true, false);
        assert_eq!(find(&re, "a → b a « b"), Some("a « b".into()));
        let words = Regex::separated(&["a", "b"], false, false, "$%'", false, false);
        assert_eq!(find(&words, "a → b"), Some("a → b".into()));
    }

    #[test]
    fn leading_and_trailing_separators() {
        let re = Regex::separated(&["foo"], true, true, "$%'", false, true);
        assert_eq!(find(&re, "xfoo, a FOO."), Some(" FOO.".into()));
        let re = Regex::separated(&[], true, true, "$%'", false, false);
        assert_eq!(find(&re, "ab, c"), Some(", ".into()));
    }

    #[test]
    fn symbol_chars() {
        for c in ['_', '|', '→', '€', '©', '∑'] {
            assert!(crate::regex::is_symbol_char(c), "{c}");
        }
        for c in ['a', '.', '\'', '«', '—', 'é', ' '] {
            assert!(!crate::regex::is_symbol_char(c), "{c}");
        }
    }
}

#[cfg(test)]
mod big_literal_tests {
    use super::*;

    #[test]
    fn a_long_literal_compiles_and_is_found() {
        // 200 KB, which ignoring case is past the default automaton limit.
        let lines: String = (1..=8000)
            .map(|i| format!("line {i} of the big hunk\n"))
            .collect();
        assert!(Regex::compile(&literal(&lines, false), true).is_err());
        let re = Regex::literal(&lines, true, false);
        let text = Text::from_str(&format!("zero\n{}end\n", lines.to_uppercase()));
        let found = |m: Option<Match>| m.map(|m| m.start());
        assert_eq!(found(text.search_forward(&re, 0, text.len())), Some(5));
        assert_eq!(found(text.search_backward(&re, text.len(), 0)), Some(5));
    }
}

#[cfg(test)]
mod long_pattern_tests {
    use super::*;

    /// Every match of `re` in `text` forward from each position and
    /// backward from each, with the pattern taken for a long one or not.
    fn all(text: &Text, re: &Regex, long: bool) -> Vec<Option<Range<usize>>> {
        let re = Regex { long, ..re.clone() };
        let mut out = Vec::new();
        let positions: Vec<usize> = text
            .slice_string(0..text.len())
            .char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        for &p in &positions {
            out.push(text.search_forward(&re, p, text.len()).map(|m| m.range()));
            out.push(text.search_backward(&re, p, 0).map(|m| m.range()));
        }
        out
    }

    /// A long pattern is tried at one position after another, which
    /// finds what the automaton finds from all of them at once.
    #[test]
    fn a_long_pattern_matches_as_a_short_one_does() {
        let text = Text::from_str("ab Ab_ab ab-ab  ſab kab Kab\nab\tb ab");
        let syntax = SyntaxTable::text_mode();
        let translated = |p: &str| {
            let t = translate_with_syntax(p, &syntax).unwrap();
            Regex::build(
                &t.pattern,
                true,
                true,
                t.user_groups,
                t.boundaries,
                syntax.clone(),
            )
            .unwrap()
        };
        for re in [
            Regex::literal("ab", false, false),
            Regex::literal("ab", true, false),
            Regex::literal("b ab", true, true),
            Regex::literal(" ab", false, true),
            Regex::literal("kab", true, false),
            Regex::literal("ſab", true, false),
            translated(r"\_<ab\_>"),
            translated(r"\<ab\>"),
            translated(r"\_<ab\|b"),
            translated(r"a?b\b"),
        ] {
            assert_eq!(all(&text, &re, true), all(&text, &re, false), "{re:?}");
        }
    }

    /// A symbol that fills the buffer, highlighted or searched for: each
    /// of its characters could start a match of the same letters, which
    /// took the automaton the symbol's length squared.
    #[test]
    fn a_long_symbol_is_found_without_trying_inside_it() {
        let symbol = "r".repeat(30_000);
        let text = Text::from_str(&format!("x {symbol} y\n"));
        let syntax = SyntaxTable::text_mode();
        let t = translate_with_syntax(&format!(r"\_<{symbol}\_>"), &syntax).unwrap();
        let re = Regex::build(&t.pattern, true, true, t.user_groups, t.boundaries, syntax).unwrap();
        assert!(re.long && re.lead.is_some());
        let m = text.search_forward(&re, 0, text.len()).unwrap();
        assert_eq!(m.range(), 2..30_002);
        assert_eq!(text.search_forward(&re, 3, text.len()), None);
        let m = text.search_backward(&re, text.len(), 0).unwrap();
        assert_eq!(m.range(), 2..30_002);
    }

    /// A word search for a word past the automaton's default size
    /// limit compiles, as a literal that long does: random keys typed
    /// 240,402 `é` and searched for the symbol at point.
    #[test]
    fn a_long_word_compiles_and_is_found() {
        let word = "é".repeat(150_000);
        let re = Regex::separated(&[&word], false, false, "", true, true);
        assert!(re.long);
        let text = Text::from_str(&format!("{word}\n"));
        let m = text.search_forward(&re, 0, text.len()).unwrap();
        assert_eq!(m.range(), 0..word.len());
    }

    /// Once the quit flag is set, a search for a long pattern finds
    /// nothing, where it would have gone on for the pattern's length
    /// times the text's.
    #[test]
    fn a_quit_ends_a_search_for_a_long_pattern() {
        let re = Regex::literal(&format!("{}x", "r".repeat(2000)), true, false);
        let text = Text::from_str(&format!("{}x", "r".repeat(4000)));
        assert!(re.long);
        let flag = Arc::new(AtomicBool::new(false));
        watch_quit(Some(flag.clone()));
        assert_eq!(
            text.search_forward(&re, 0, text.len()).map(|m| m.range()),
            Some(2000..4001)
        );
        flag.store(true, Ordering::SeqCst);
        assert_eq!(text.search_forward(&re, 0, text.len()), None);
        assert_eq!(text.search_backward(&re, text.len(), 0), None);
        watch_quit(None);
        assert!(text.search_backward(&re, text.len(), 0).is_some());
    }
}

#[cfg(test)]
mod backref_tests {
    use super::*;

    #[test]
    fn backrefs_observe_the_search_limits_and_buffer_context() {
        let text = Text::from_str("éaaaaa!\naa\n");
        let re = Regex::new(r"\(a+\)\1", false).unwrap();
        assert_eq!(re.groups(), 1);
        let m = text.match_at(&re, 2, 5).unwrap();
        assert_eq!(m.range(), 2..4);
        assert_eq!(m.group(1), Some(2..3));
        assert_eq!(text.match_at(&re, 0, 6), None);
        assert_eq!(text.search_backward(&re, 7, 2).unwrap().range(), 5..7);
        assert_eq!(text.search_forward(&re, 2, 3), None);
        for pat in [r"^\(a\)\1", r"\(a\)\1$", r"\<\(a\)\1", r"\(a\)\1\>"] {
            let re = Regex::new(pat, false).unwrap();
            assert_eq!(text.search_forward(&re, 3, 5), None, "{pat}");
            assert_eq!(text.match_at(&re, 9, 11).unwrap().range(), 9..11, "{pat}");
        }
        let text = Text::from_str("_aa_ aa");
        let re = Regex::new_with_syntax(r"\<\(a\)\1\>", false, "_", "").unwrap();
        assert_eq!(
            text.search_forward(&re, 0, text.len()).unwrap().range(),
            5..7
        );
    }

    #[test]
    fn backreferences_span_blocks_in_both_directions() {
        // Put a multibyte character on either side of the cut between
        // blocks. Only the first occurrence starts at a word boundary.
        let pad = "!".repeat(16 * 1024 - 1);
        let src = format!("{pad}éaéaéa{pad}");
        let t = Text::from_str(&src);
        let a = pad.len();
        let re = Regex::new(r"\(É[ab]\)\1", true).unwrap();
        assert_eq!(t.search_forward(&re, 0, t.len()).unwrap().range(), a..a + 6);
        assert_eq!(
            t.search_backward(&re, t.len(), 0).unwrap().range(),
            a + 3..a + 9
        );
        assert_eq!(t.match_at(&re, a, a + 5), None);
        let re = Regex::new(r"\<\(éa\)\1", false).unwrap();
        assert_eq!(
            t.search_backward(&re, t.len(), 0).unwrap().range(),
            a..a + 6
        );
        assert_eq!(t.search_forward(&re, a + 2, t.len()), None);
        assert_eq!(
            t.search_forward(&re, 0, t.len()).unwrap().group(1),
            Some(a..a + 3)
        );
    }

    #[test]
    fn backreferences_handle_long_and_empty_captures() {
        let s = "é".repeat(10_000);
        let src = format!("!{s}:{s}!");
        let t = Text::from_str(&src);
        let re = Regex::new(r"\(é+\):\1", false).unwrap();
        let m = t.search_forward(&re, 0, t.len()).unwrap();
        assert_eq!(m.range(), 1..t.len() - 1);
        assert_eq!(m.group(1), Some(1..s.len() + 1));

        let re = Regex::new(r"\(a?\)\1", false).unwrap();
        let end = t.len();
        assert_eq!(t.search_backward(&re, end, 0).unwrap().range(), end..end);
        assert_eq!(t.match_at(&re, end, end).unwrap().range(), end..end);
    }

    #[test]
    fn quit_stops_a_backreference_search() {
        let re = Regex::new(r"\(a\)\1", false).unwrap();
        let text = Text::from_str("aa");
        watch_quit(Some(Arc::new(AtomicBool::new(true))));
        assert_eq!(text.search_forward(&re, 0, 2), None);
        assert_eq!(text.search_backward(&re, 2, 0), None);
        assert_eq!(text.match_at(&re, 0, 2), None);
        watch_quit(None);
        assert_eq!(text.match_at(&re, 0, 2).unwrap().range(), 0..2);
    }
}
