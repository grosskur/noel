//! Markdown highlighting, with the faces of Emacs's markdown-ts-mode:
//! the block grammar's tree, and the inline grammar's for the text of
//! each `inline` node in it, each with its query, whose captures rank the
//! faces they put on (`runtime/queries/markdown/highlights.scm`). Each
//! character ends up with a list of faces, ordered by rank, merged as
//! Emacs merges a face list: the first face's attributes over the
//! next's, and so on.
//!
//! Only the inline nodes that the range highlighted overlaps are parsed,
//! each on its own, when highlighting. Emacs parses all of them as one
//! text, which differs only for markup that would span paragraphs.

use std::ops::Range;

use noel_text::Text;
use streaming_iterator::StreamingIterator;
use tree_sitter::{Node, Parser, QueryCursor, Tree};

use crate::highlight::Span;
use crate::parse::SyntaxState;
use crate::queries::{HighlightQuery, highlight_query, markdown_inline_query};

/// The inline grammar.
pub fn inline_language() -> tree_sitter::Language {
    tree_sitter_md::INLINE_LANGUAGE.into()
}

/// markdown-ts-mode's faces, which the captures name without their
/// `markdown-ts-` prefix.
pub const FACES: &[&str] = &[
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
}

/// What a capture name says: `rRANK.FACE[.RANGE]`.
#[derive(Clone, Copy, Debug)]
struct Rule {
    rank: u32,
    face: &'static str,
    narrow: Narrow,
}

fn parse_rule(name: &str) -> Option<Rule> {
    let mut parts = name.split('.');
    let rank = parts.next()?.strip_prefix('r')?.parse().ok()?;
    let suffix = parts.next()?;
    let face = FACES
        .iter()
        .find(|f| f.strip_prefix("markdown-ts-") == Some(suffix))?;
    let narrow = match parts.next() {
        None => Narrow::Whole,
        Some("chomp") => Narrow::Chomp,
        Some("inner") => Narrow::Inner,
        Some("first") => Narrow::First,
        Some("skipblank") => Narrow::SkipBlank,
        Some("closing") => Narrow::Closing,
        Some(_) => return None,
    };
    parts
        .next()
        .is_none()
        .then_some(Rule { rank, face, narrow })
}

/// A face to put on a range, at its place in the order of the rules.
struct Application {
    rank: u32,
    /// The node's start and the negated end, so that outer nodes come
    /// first, then the pattern.
    order: (usize, std::cmp::Reverse<usize>, usize),
    range: Range<usize>,
    face: &'static str,
}

/// The faces of the bytes in `range` of `text`, a Markdown buffer whose
/// block tree is `state`'s.
pub fn highlight(state: &SyntaxState, text: &Text, range: Range<usize>) -> Vec<Span> {
    let Some(tree) = state.tree() else {
        return Vec::new();
    };
    let range = range.start.min(text.len())..range.end.min(text.len());
    if range.is_empty() {
        return Vec::new();
    }
    let mut apps = Vec::new();
    let block = highlight_query(crate::Lang::Markdown);
    collect(&block, tree, text, &range, &mut apps);
    let inline = markdown_inline_query();
    let mut parser = Parser::new();
    if parser.set_language(&inline_language()).is_ok() {
        for node in inline_nodes(tree, &range) {
            if let Some(t) = parse_inline(&mut parser, text, node) {
                collect(&inline, &t, text, &range, &mut apps);
            }
        }
    }
    apps.sort_by_key(|a| (a.rank, a.order));
    // Each byte's faces, first the one shown, as font-lock's face lists
    // are.
    let mut lists: Vec<Vec<&'static str>> = vec![Vec::new(); range.len()];
    for a in apps {
        let r =
            a.range.start.max(range.start) - range.start..a.range.end.min(range.end) - range.start;
        for list in &mut lists[r] {
            if !list.contains(&a.face) {
                list.push(a.face);
            }
        }
    }
    let mut spans: Vec<Span> = Vec::new();
    for (i, list) in lists.into_iter().enumerate() {
        let Some((&face, under)) = list.split_first() else {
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
fn collect(
    q: &HighlightQuery,
    tree: &Tree,
    text: &Text,
    range: &Range<usize>,
    out: &mut Vec<Application>,
) {
    let rules: Vec<Option<Rule>> = q
        .query
        .capture_names()
        .iter()
        .map(|n| parse_rule(n))
        .collect();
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
    let mut captures = cursor.captures(&q.query, tree.root_node(), source);
    while let Some((m, i)) = captures.next() {
        let c = m.captures()[*i];
        let Some(rule) = rules[c.index as usize] else {
            continue;
        };
        let node = c.node.byte_range();
        out.push(Application {
            rank: rule.rank,
            order: (node.start, std::cmp::Reverse(node.end), m.pattern_index),
            range: narrow(text, node, rule.narrow),
            face: rule.face,
        });
    }
}

fn narrow(text: &Text, r: Range<usize>, how: Narrow) -> Range<usize> {
    let first_len = |p: usize| text.char_at(p).map_or(0, char::len_utf8);
    match how {
        Narrow::Whole => r,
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

/// The `inline` nodes of the block tree that `range` overlaps.
fn inline_nodes<'t>(tree: &'t Tree, range: &Range<usize>) -> Vec<Node<'t>> {
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        let r = n.byte_range();
        if r.end < range.start || r.start > range.end {
            continue;
        }
        if n.kind() == "inline" {
            if r.end > range.start && r.start < range.end {
                out.push(n);
            }
            continue;
        }
        let mut c = n.walk();
        let children: Vec<Node> = n.children(&mut c).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

/// The inline grammar's tree of the text of `node`, an `inline` node.
fn parse_inline(parser: &mut Parser, text: &Text, node: Node) -> Option<Tree> {
    parser.set_included_ranges(&[node.range()]).ok()?;
    let rope = text.rope();
    let tree = parser.parse_with_options(
        &mut |byte, _| {
            if byte >= rope.len() {
                return &[][..];
            }
            let (chunk, start) = rope.chunk(byte);
            &chunk.as_bytes()[byte - start..]
        },
        None,
        None,
    );
    parser.reset();
    tree
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_capture_names() {
        let r = parse_rule("r5.delimiter.first").unwrap();
        assert_eq!(
            (r.rank, r.face, r.narrow),
            (5, "markdown-ts-delimiter", Narrow::First)
        );
        assert!(parse_rule("r5.nonesuch").is_none());
        assert!(parse_rule("r5.delimiter.sideways").is_none());
        assert!(parse_rule("_x").is_none());
    }
}
