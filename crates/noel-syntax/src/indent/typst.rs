//! Typst indentation (2-space `typstyle` conventions).

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

const CONTINUATIONS: &[&str] = &[
    "let", "set", "show", "import", "include", "assign", "lambda", "return", "tagged", "call",
    "field", "add", "sub", "mul", "div", "and", "or", "cmp", "in", "context",
];

pub(crate) static TABLE: Table = Table {
    transparent: &["section", "code", "formula", "parbreak"],
    keep: &["raw_blck", "raw_span", "string", "comment"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        // Top-level source stays at column 0; section bodies align with their
        // heading (column 0 at top level, or the heading's column inside `[...]`).
        rule(parent_is(&["source_file"]), Column0, Lvl(0)),
        rule(
            and(&[parent_is(&["content"]), Pred(is_section_content)]),
            ParentBol,
            Lvl(0),
        ),
        // Closing brackets and block-math `$` align with their opener's line.
        rule(node_is(&["}", ")", "]", "$"]), ParentBol, Lvl(0)),
        // Alignment points `&` in multi-line math blocks align with the first `&`
        // on the preceding math line (`a & = b \\\n  & = c`).
        rule(
            and(&[node_is(&["align"]), parent_is(&["math", "group", "call"])]),
            Fn(math_align_col),
            Lvl(0),
        ),
        // `else` aligns with its `if` (`branch`).
        rule(
            and(&[node_is(&["else"]), parent_is(&["branch"])]),
            ParentBol,
            Lvl(0),
        ),
        // Code blocks `{...}`, argument/tuple groups `(...)`, bracketed content
        // `[...]`, and multi-line `$ ... $` math blocks indent one level.
        rule(parent_is(&["block", "group", "math"]), ParentBol, Lvl(1)),
        rule(
            and(&[parent_is(&["content"]), Pred(is_bracketed_content)]),
            ParentBol,
            Lvl(1),
        ),
        // List items and term lists indent continuation/nested lines one level.
        rule(parent_is(&["item", "term"]), ParentBol, Lvl(1)),
        // Wrapped statements, definitions, calls, and expressions indent one level.
        rule(parent_is(CONTINUATIONS), ParentBol, Lvl(1)),
        rule(parent_is(&["branch", "for", "while"]), ParentBol, Lvl(1)),
        rule(NoNode, ParentBol, Lvl(1)),
    ],
};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if let Some(i) = rules::keep(cx, &TABLE) {
        return i;
    }
    if cx.blank
        && let Some(t) = generic::last_token_before(cx, cx.root, cx.start)
        && matches!(t.kind(), "{" | "(" | "[")
    {
        return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
    }
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

fn is_bracketed_content(s: &Site, _: &Cx) -> bool {
    has_brackets(s.parent)
}

fn is_section_content(s: &Site, _: &Cx) -> bool {
    !has_brackets(s.parent) && s.parent.parent().is_some_and(|p| p.kind() == "section")
}

fn has_brackets(node: Node) -> bool {
    node.child(0).is_some_and(|c| c.kind() == "[")
}

/// Align a leading `&` in a multi-line math formula with the first `&` on an
/// earlier line in the same enclosing math/group/call node.
fn math_align_col(s: &Site, cx: &Cx) -> Option<usize> {
    let mut best = None;
    let mut stack = vec![s.parent];
    while let Some(n) = stack.pop() {
        if n.start_byte() >= cx.start {
            continue;
        }
        if n.kind() == "align" {
            let line = cx.text.line_of(n.start_byte());
            if line < cx.line {
                match best {
                    Some((prev_line, _)) if prev_line == line => {}
                    _ => best = Some((line, cx.column(n.start_byte()))),
                }
            }
            continue;
        }
        let mut c = n.walk();
        let kids: Vec<_> = n.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
    best.map(|(_, col)| col)
}
