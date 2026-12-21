//! Highlighting with ranked captures (design §15.4): the scheme of noel's
//! own queries for the languages whose Emacs mode is a tree-sitter one.
//! Each capture is `rRANK.FACE`, or `rRANK.FACE.RANGE`: FACE is an Emacs
//! face's name, RANK orders the faces over a character, r1 first and,
//! within a rank, outer nodes before inner ones, and RANGE narrows the
//! node. A character shows the first face, or, for Markdown, all of them
//! as a face list, the first face's attributes over the next's.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ops::{ControlFlow, Range};
use std::time::{Duration, Instant};

use noel_text::Text;
use streaming_iterator::StreamingIterator;
use tree_sitter::{Language, Node, ParseOptions, ParseState, Parser, QueryCursor, Tree};

use crate::highlight::Span;
use crate::queries::HighlightQuery;

/// The font-lock faces ranked captures can name.
pub const FONT_LOCK_FACES: &[&str] = &[
    "font-lock-comment-face",
    "font-lock-comment-delimiter-face",
    "font-lock-doc-face",
    "font-lock-doc-markup-face",
    "font-lock-string-face",
    "font-lock-escape-face",
    "font-lock-regexp-face",
    "font-lock-keyword-face",
    "font-lock-builtin-face",
    "font-lock-function-name-face",
    "font-lock-function-call-face",
    "font-lock-variable-name-face",
    "font-lock-variable-use-face",
    "font-lock-type-face",
    "font-lock-constant-face",
    "font-lock-warning-face",
    "font-lock-negation-char-face",
    "font-lock-preprocessor-face",
    "font-lock-number-face",
    "font-lock-operator-face",
    "font-lock-property-name-face",
    "font-lock-property-use-face",
    "font-lock-punctuation-face",
    "font-lock-bracket-face",
    "font-lock-delimiter-face",
    "font-lock-misc-punctuation-face",
];

/// Other modes' own faces that ranked captures can name.
pub const MODE_FACES: &[&str] = &[
    "sh-heredoc",
    "sh-quoted-exec",
    "typescript-ts-jsx-tag-face",
    "typescript-ts-jsx-attribute-face",
    "css-selector",
    "css-property",
    "error",
];

/// markdown-ts-mode's faces.
pub const MARKDOWN_FACES: &[&str] = &[
    "markdown-ts-delimiter",
    "markdown-ts-heading-1",
    "markdown-ts-heading-2",
    "markdown-ts-heading-3",
    "markdown-ts-heading-4",
    "markdown-ts-heading-5",
    "markdown-ts-heading-6",
    "markdown-ts-setext-heading",
    "markdown-ts-emphasis",
    "markdown-ts-bold",
    "markdown-ts-strikethrough",
    "markdown-ts-block-quote",
    "markdown-ts-link",
    "markdown-ts-link-destination",
    "markdown-ts-code-span",
    "markdown-ts-indented-code-block",
    "markdown-ts-html-tag",
    "markdown-ts-html-block",
    "markdown-ts-thematic-break",
    "markdown-ts-entity-reference",
    "markdown-ts-numeric-character-reference",
    "markdown-ts-latex",
    "markdown-ts-table",
    "markdown-ts-table-header",
    "markdown-ts-table-cell",
    "markdown-ts-table-delimiter-cell",
    "markdown-ts-language-keyword",
    "markdown-ts-list-marker",
    "markdown-ts-hard-line-break-backslash",
    "markdown-ts-hard-line-break-space",
    "markdown-ts-task-unchecked",
    "markdown-ts-task-checked",
];

/// How a capture narrows its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Narrow {
    Whole,
    /// Without a final newline.
    Chomp,
    /// Without its first and last characters.
    Inner,
    /// Its first character.
    First,
    /// Without leading spaces and tabs.
    SkipBlank,
    /// The closing sequence of `#`s of a heading's text: the last run of
    /// them before trailing spaces and tabs, after a space or at the start.
    Closing,
    /// Each `identifier` node in it, itself included.
    Identifiers,
    /// From its first quote, after a string's prefix such as `f` or `rb`.
    Quoted,
    /// The name a C or C++ declarator declares ([`declared`]), in the
    /// face that kind of name has.
    Declarator,
    /// The `-`s it starts with, a Lua comment's.
    Dashes,
    /// The whole node, and only if none of it has a face yet, from a
    /// lower rank or from a node before it in its own: as a font-lock
    /// rule that doesn't override takes a node or leaves it.
    Unfaced,
}

/// What a capture name says: `rRANK.FACE[.RANGE]`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rule {
    rank: u32,
    face: &'static str,
    narrow: Narrow,
}

pub(crate) fn parse_rule(name: &str) -> Option<Rule> {
    let mut parts = name.split('.');
    let rank = parts.next()?.strip_prefix('r')?.parse().ok()?;
    let name = parts.next()?;
    let face = FONT_LOCK_FACES
        .iter()
        .chain(MARKDOWN_FACES)
        .chain(MODE_FACES)
        .chain([&NIL])
        .find(|f| **f == name)?;
    let narrow = match parts.next() {
        None => Narrow::Whole,
        Some("chomp") => Narrow::Chomp,
        Some("inner") => Narrow::Inner,
        Some("first") => Narrow::First,
        Some("skipblank") => Narrow::SkipBlank,
        Some("closing") => Narrow::Closing,
        Some("identifiers") => Narrow::Identifiers,
        Some("quoted") => Narrow::Quoted,
        Some("declarator") => Narrow::Declarator,
        Some("dashes") => Narrow::Dashes,
        Some("unfaced") => Narrow::Unfaced,
        Some(_) => return None,
    };
    parts
        .next()
        .is_none()
        .then_some(Rule { rank, face, narrow })
}

/// The face that claims a character for no face, so that none of a
/// higher rank shows there.
pub const NIL: &str = "nil";

/// A face to put on a range, at its place in the order of the rules.
pub(crate) struct Application {
    rank: u32,
    /// The node's start and the negated end, so that outer nodes come
    /// first, then the pattern.
    order: (usize, std::cmp::Reverse<usize>, usize),
    range: Range<usize>,
    face: &'static str,
    /// Whether it applies only where no character of it has a face
    /// yet ([`Narrow::Unfaced`]).
    whole: bool,
}

/// The spans of `range` that `apps` give. With `lists`, each byte gets
/// the faces of all the applications over it, as a face list ordered by
/// rank, the way Emacs merges one; without, just the first.
pub(crate) fn spans(mut apps: Vec<Application>, range: &Range<usize>, lists: bool) -> Vec<Span> {
    if range.is_empty() {
        return Vec::new();
    }
    apps.sort_by_key(|a| (a.rank, a.order));
    if !lists {
        // Most modes use just one face. Don't allocate a list per byte.
        let mut faces = vec![None; range.len()];
        for a in apps {
            let within = |p: usize| p.clamp(range.start, range.end) - range.start;
            let Some(cells) = faces.get_mut(within(a.range.start)..within(a.range.end)) else {
                continue;
            };
            if a.whole && cells.iter().any(Option::is_some) {
                continue;
            }
            for cell in cells {
                cell.get_or_insert(a.face);
            }
        }
        let mut spans = Vec::new();
        let mut start = range.start;
        for run in faces.chunk_by(|a, b| a == b) {
            let end = start + run.len();
            if let Some(face) = run[0].filter(|f| *f != NIL) {
                spans.push(Span {
                    range: start..end,
                    face,
                    under: Vec::new(),
                });
            }
            start = end;
        }
        return spans;
    }
    let mut faces: Vec<Vec<&'static str>> = vec![Vec::new(); range.len()];
    for a in apps {
        // The part inside `range`: none, for a capture that a match
        // reaching into `range` makes outside it.
        let within = |p: usize| p.clamp(range.start, range.end) - range.start;
        let r = within(a.range.start)..within(a.range.end);
        if a.face == NIL {
            continue;
        }
        if a.whole
            && faces
                .get(r.clone())
                .is_some_and(|f| f.iter().any(|l| !l.is_empty()))
        {
            continue;
        }
        for list in faces.get_mut(r).into_iter().flatten() {
            if !list.contains(&a.face) {
                list.push(a.face);
            }
        }
    }
    let mut spans: Vec<Span> = Vec::new();
    for (i, list) in faces.into_iter().enumerate() {
        let Some((&face, under)) = list.split_first().filter(|(f, _)| **f != NIL) else {
            continue;
        };
        let pos = range.start + i;
        match spans.last_mut() {
            Some(s) if s.range.end == pos && s.face == face && s.under == under => {
                s.range.end = pos + 1
            }
            _ => spans.push(Span {
                range: pos..pos + 1,
                face,
                under: under.to_vec(),
            }),
        }
    }
    spans
}

/// Adds the faces `q`'s captures in `tree` put on `range`.
pub(crate) fn collect(
    q: &HighlightQuery,
    tree: &Tree,
    text: &Text,
    range: &Range<usize>,
    out: &mut Vec<Application>,
) {
    let Some(rules) = &q.ranks else {
        return;
    };
    let rope = text.rope();
    let len = rope.len();
    let source = |node: Node| {
        let r = node.byte_range();
        rope.slice(r.start.min(len)..r.end.min(len))
            .chunks()
            .map(str::as_bytes)
    };
    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(range.clone());
    for root in crate::highlight::query_roots_for(tree, range, q.per_item) {
        let mut captures = cursor.captures(&q.query, root, source);
        while let Some((m, i)) = captures.next() {
            let c = m.captures()[*i];
            let Some(rule) = rules[c.index as usize] else {
                continue;
            };
            let mut push = |node: Range<usize>| {
                out.push(Application {
                    rank: rule.rank,
                    order: (node.start, std::cmp::Reverse(node.end), m.pattern_index),
                    range: narrow(text, node, rule.narrow),
                    face: rule.face,
                    whole: rule.narrow == Narrow::Unfaced,
                })
            };
            if rule.narrow == Narrow::Declarator {
                if let Some((name, face)) = declared(c.node, rule.face) {
                    let node = name.byte_range();
                    out.push(Application {
                        rank: rule.rank,
                        order: (node.start, std::cmp::Reverse(node.end), m.pattern_index),
                        range: node,
                        face,
                        whole: false,
                    });
                }
            } else if rule.narrow == Narrow::Identifiers {
                let mut stack = vec![c.node];
                while let Some(n) = stack.pop() {
                    if n.kind() == "identifier" {
                        push(n.byte_range());
                    }
                    let mut w = n.walk();
                    stack.extend(n.children(&mut w));
                }
            } else {
                push(c.node.byte_range());
            }
        }
    }
}

fn narrow(text: &Text, r: Range<usize>, how: Narrow) -> Range<usize> {
    let first_len = |p: usize| text.char_at(p).map_or(0, char::len_utf8);
    match how {
        Narrow::Whole | Narrow::Identifiers | Narrow::Declarator | Narrow::Unfaced => r,
        Narrow::Chomp if r.end > r.start && text.char_before(r.end) == Some('\n') => {
            r.start..r.end - 1
        }
        Narrow::Chomp => r,
        Narrow::Inner if r.len() >= 2 => {
            let last = text.prev_char_pos(r.end);
            r.start + first_len(r.start)..last.max(r.start + first_len(r.start))
        }
        Narrow::Inner => r.start..r.start,
        Narrow::First => r.start..(r.start + first_len(r.start)).min(r.end),
        Narrow::SkipBlank => {
            let mut s = r.start;
            while s < r.end && matches!(text.char_at(s), Some(' ' | '\t')) {
                s += 1;
            }
            s..r.end
        }
        Narrow::Quoted => {
            let mut s = r.start;
            while s < r.end && text.char_at(s).is_some_and(|c| c.is_ascii_alphabetic()) {
                s += 1;
            }
            s..r.end
        }
        Narrow::Dashes => {
            let mut e = r.start;
            while e < r.end && text.char_at(e) == Some('-') {
                e += 1;
            }
            r.start..e
        }
        Narrow::Closing => {
            let line = text.slice_string(r.clone());
            let body = line.trim_end_matches([' ', '\t', '\n']);
            let open = body.trim_end_matches('#');
            if open.len() == body.len() || !(open.is_empty() || open.ends_with([' ', '\t'])) {
                return r.start..r.start;
            }
            r.start + open.len()..r.start + body.len()
        }
    }
}

/// The name the declarator `node` declares and its face, as c-ts-mode
/// has them: the identifier inside the declarator's pointers,
/// references, arrays, functions, parentheses and attributes, and after
/// a qualified name's scopes. It is a function's name when what holds it
/// (or the qualified name it ends) is a function declarator, a field's
/// when that is a field declaration, and has `face` otherwise. None for
/// a declarator that names something else: an operator, a destructor, a
/// structured binding. A declarator in an error counts only when the
/// error is the whole tree, which is where c-ts-mode looks for a
/// function's declarator outside a definition.
fn declared<'t>(node: Node<'t>, face: &'static str) -> Option<(Node<'t>, &'static str)> {
    if let Some(p) = node.parent()
        && p.is_error()
        && p.parent().is_some()
    {
        return None;
    }
    let mut name = node;
    loop {
        name = match name.kind() {
            "attributed_declarator" | "parenthesized_declarator" => name.named_child(0)?,
            "pointer_declarator" | "reference_declarator" => {
                name.child(name.child_count().checked_sub(1)?)?
            }
            "function_declarator" | "array_declarator" | "init_declarator" => {
                name.child_by_field_name("declarator")?
            }
            "qualified_identifier" => name.child_by_field_name("name")?,
            "identifier" | "field_identifier" => break,
            _ => return None,
        };
    }
    let mut holder = name.parent()?;
    while holder.kind() == "qualified_identifier" {
        holder = holder.parent()?;
    }
    let face = match holder.kind() {
        "field_declaration" => "font-lock-property-name-face",
        "function_declarator" => "font-lock-function-name-face",
        _ => face,
    };
    Some((name, face))
}

/// How long [`parse_node`] may take: what a parse after an edit may
/// (design §15.3).
const NODE_BUDGET: Duration = Duration::from_millis(50);

/// How many texts [`SLOW`] remembers: more than a window shows.
const SLOW_KEPT: usize = 1024;

thread_local! {
    /// The texts whose parse ran out of time, newest last, each as its
    /// grammar, length and hash. They are parsed when text is drawn, so
    /// one tried again each time would be [`NODE_BUDGET`] to wait at
    /// every key.
    static SLOW: RefCell<VecDeque<(Language, usize, u64)>> = const { RefCell::new(VecDeque::new()) };
}

/// The tree that `parser`'s grammar gives the text of `node` alone, as
/// Emacs parses text embedded in another language's. None too for text
/// that takes longer than [`NODE_BUDGET`], until it changes: there are
/// texts a grammar takes time quadratic in their length over, Markdown's
/// inline one over a run of emphasis marks, and seconds over one of a
/// few thousand.
pub(crate) fn parse_node(parser: &mut Parser, text: &Text, node: Node) -> Option<Tree> {
    parse_range(parser, text, node.range())
}

/// Parse an embedded language at its buffer offsets, with the same
/// timeout and retry policy for node contents and whole nodes.
pub(crate) fn parse_range(
    parser: &mut Parser,
    text: &Text,
    range: tree_sitter::Range,
) -> Option<Tree> {
    parser.set_included_ranges(&[range]).ok()?;
    let grammar = (*parser.language()?).clone();
    let rope = text.rope();
    let len = rope.len();
    let r = range.start_byte.min(len)..range.end_byte.min(len);
    let key = || {
        // FNV-1a, which is the same however the rope cuts the text.
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for b in rope.slice(r.clone()).chunks().flat_map(str::bytes) {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        (grammar.clone(), r.len(), hash)
    };
    if SLOW.with_borrow(|slow| !slow.is_empty() && slow.contains(&key())) {
        return None;
    }
    let expired = node_timeout(r.len());
    let mut ran_out = false;
    let mut progress = |_: &ParseState| {
        if expired() {
            ran_out = true;
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    };
    let tree = parser.parse_with_options(
        &mut |byte, _| {
            if byte >= len {
                return &[][..];
            }
            let (chunk, start) = rope.chunk(byte);
            &chunk.as_bytes()[byte - start..]
        },
        None,
        Some(ParseOptions::new().progress_callback(&mut progress)),
    );
    if ran_out {
        SLOW.with_borrow_mut(|slow| {
            if slow.len() == SLOW_KEPT {
                slow.pop_front();
            }
            slow.push_back(key());
        });
    }
    parser.reset();
    tree
}

/// Check the cheaper wall clock first. A preempted editor must not
/// permanently blacklist an ordinary line of markup as slow.
fn node_timeout(bytes: usize) -> impl Fn() -> bool {
    let cpu = crate::parse::short_parse_timeout(bytes, NODE_BUDGET);
    let deadline = Instant::now() + NODE_BUDGET;
    move || Instant::now() >= deadline && cpu.as_ref().is_none_or(|expired| expired())
}

/// How many texts are remembered as too slow to parse.
#[cfg(test)]
pub(crate) fn slow_texts() -> usize {
    SLOW.with_borrow(VecDeque::len)
}

/// JavaScript's doc comments in `range`, `/**` ones, highlighted by the
/// jsdoc grammar and query as js-ts-mode does.
pub(crate) fn collect_jsdoc(
    tree: &Tree,
    text: &Text,
    range: &Range<usize>,
    out: &mut Vec<Application>,
) {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_jsdoc::LANGUAGE.into())
        .is_err()
    {
        return;
    }
    let q = crate::queries::jsdoc_query();
    let mut stack = crate::highlight::query_roots_for(tree, range, true);
    while let Some(n) = stack.pop() {
        let r = n.byte_range();
        if r.end <= range.start || r.start >= range.end {
            continue;
        }
        if n.kind() == "comment" {
            if r.len() >= 3
                && text.starts_with_at(r.start, "/**")
                && let Some(t) = parse_node(&mut parser, text, n)
            {
                collect(&q, &t, text, range, out);
            }
            continue;
        }
        let mut c = n.walk();
        stack.extend(n.children(&mut c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_scheduling_pause_does_not_suppress_short_inline_markup() {
        let short = node_timeout(40);
        let long = node_timeout(4097);
        std::thread::sleep(NODE_BUDGET + Duration::from_millis(10));
        assert!(!short());
        assert!(long());
    }

    #[test]
    fn applications_outside_the_range_give_no_spans() {
        let app = |range: Range<usize>| Application {
            rank: 1,
            order: (range.start, std::cmp::Reverse(range.end), 0),
            range,
            face: "font-lock-keyword-face",
            whole: false,
        };
        let apps = vec![app(2..6), app(8..12), app(14..16), app(30..40)];
        let got: Vec<_> = spans(apps, &(10..20), true)
            .into_iter()
            .map(|s| s.range)
            .collect();
        assert_eq!(got, [10..12, 14..16]);
    }

    #[test]
    fn reads_capture_names() {
        let r = parse_rule("r5.markdown-ts-delimiter.first").unwrap();
        assert_eq!(
            (r.rank, r.face, r.narrow),
            (5, "markdown-ts-delimiter", Narrow::First)
        );
        let r = parse_rule("r2.font-lock-keyword-face").unwrap();
        assert_eq!(
            (r.rank, r.face, r.narrow),
            (2, "font-lock-keyword-face", Narrow::Whole)
        );
        assert!(parse_rule("r5.nonesuch").is_none());
        assert!(parse_rule("r5.markdown-ts-delimiter.sideways").is_none());
        assert!(parse_rule("_x").is_none());
        assert!(parse_rule("keyword").is_none());
    }
}
