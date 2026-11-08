//! Markdown highlighting, with the faces of Emacs's markdown-ts-mode:
//! the block grammar's tree, and the inline grammar's for the text of
//! each `inline` node in it, each with its query, whose captures rank the
//! faces they put on (`runtime/queries/markdown/highlights.scm`, and
//! [`crate::ranked`]). Each
//! character ends up with a list of faces, ordered by rank, merged as
//! Emacs merges a face list: the first face's attributes over the
//! next's, and so on.
//!
//! Only the inline nodes that the range highlighted overlaps are parsed,
//! each on its own, when highlighting. Emacs parses all of them as one
//! text, which differs only for markup that would span paragraphs.

use std::ops::Range;

use noel_text::Text;
use tree_sitter::{Node, Parser, Tree};

use crate::highlight::Span;
use crate::parse::SyntaxState;
use crate::queries::{highlight_query, markdown_inline_query};
use crate::ranked;

/// The inline grammar.
pub fn inline_language() -> tree_sitter::Language {
    tree_sitter_md::INLINE_LANGUAGE.into()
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
    ranked::collect(&block, tree, text, &range, &mut apps);
    let inline = markdown_inline_query();
    let mut parser = Parser::new();
    if parser.set_language(&inline_language()).is_ok() {
        for node in inline_nodes(tree, &range) {
            if let Some(t) = parse_inline(&mut parser, text, node) {
                ranked::collect(&inline, &t, text, &range, &mut apps);
            }
        }
    }
    ranked::spans(apps, &range, true)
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
