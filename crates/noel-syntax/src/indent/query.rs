//! Tree-sitter's queries, indented as noel's own are written, after the
//! way Lisp is: what a node, a list or a predicate holds is one level in
//! from its opening bracket, wherever on the line that is, what a group
//! holds lines up with its first pattern, a column in, and the closing
//! bracket lines up with the opening one.

use super::rules::{
    self, Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, node_is, parent_is, rule,
};
use super::{Bracket, Cx, Indentation, bracket, generic};

static TABLE: Table = Table {
    // A predicate's parameters start after its name, not at its bracket.
    transparent: &["parameters"],
    keep: &[],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(node_is(&[")", "]"]), Parent, Cols(0)),
        rule(parent_is(&["program"]), Column0, Lvl(0)),
        rule(parent_is(&["grouping"]), Parent, Cols(1)),
        rule(Always, Parent, Lvl(1)),
    ],
};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    // In a pattern that isn't closed yet, the bracket around the line
    // decides, in the same way: a `(` before a pattern, a list or a
    // string opens a group.
    if let Some(open) = generic::unclosed(cx) {
        let col = cx.column(open.start_byte());
        let closing = !cx.blank && {
            let n = cx.smallest_at(cx.bol);
            n.start_byte() == cx.bol && bracket(n) == Some(Bracket::Close)
        };
        let group = open.kind() == "("
            && matches!(cx.text.byte_at(open.end_byte()), Some(b'(' | b'[' | b'"'));
        return Indentation::Column(match (closing, group) {
            (true, _) => col,
            (false, true) => col + 1,
            (false, false) => col + cx.opts.offset,
        });
    }
    let site = Site::new(cx, TABLE.transparent);
    Indentation::Column(rules::column(cx, &TABLE, &site).unwrap_or(0))
}
