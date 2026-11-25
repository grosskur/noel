//! Go, as gofmt indents it: one tab per level. A block's contents are one
//! level in from the line its statement starts on; anything else that
//! spans lines (arguments, composite literals, parameters, operands) is
//! one level in from the line where it starts.

use super::Cx;
use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};

const CLOSE: &[&str] = &[")", "]", "}"];
const CASES: &[&str] = &[
    "expression_case",
    "default_case",
    "type_case",
    "communication_case",
];
const SWITCHES: &[&str] = &[
    "expression_switch_statement",
    "type_switch_statement",
    "select_statement",
];

pub(crate) static TABLE: Table = Table {
    transparent: &["statement_list"],
    keep: &[
        "raw_string_literal",
        "interpreted_string_literal",
        "comment",
    ],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        // A block's closing brace lines up with the line its statement
        // starts on, even after a header that spans lines.
        rule(
            and(&[node_is(&["}"]), parent_is(&["block"])]),
            Fn(block_bol),
            Lvl(0),
        ),
        rule(node_is(CLOSE), ParentBol, Lvl(0)),
        rule(
            parent_is(&["source_file", "package_clause"]),
            Column0,
            Lvl(0),
        ),
        // A label is one level out from the statements around it.
        rule(
            and(&[node_is(&["labeled_statement"]), parent_is(&["block"])]),
            Fn(block_bol),
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["labeled_statement"]), parent_is(CASES)]),
            ParentBol,
            Lvl(0),
        ),
        rule(parent_is(&["block"]), Fn(block_bol), Lvl(1)),
        rule(node_is(CASES), ParentBol, Lvl(0)),
        rule(parent_is(CASES), ParentBol, Lvl(1)),
        rule(
            and(&[node_is(&["comment"]), parent_is(SWITCHES)]),
            Fn(comment_in_switch),
            Lvl(0),
        ),
        // A blank line after a case is for the case's statements.
        rule(
            and(&[NoNode, parent_is(SWITCHES), Pred(after_case)]),
            ParentBol,
            Lvl(1),
        ),
        rule(parent_is(SWITCHES), ParentBol, Lvl(0)),
        rule(parent_is(&["labeled_statement"]), ParentBol, Lvl(1)),
        // Everything else continues its parent.
        rule(Always, ParentBol, Lvl(1)),
    ],
};

/// The indentation of the line where a block's statement starts: the
/// block's own line for a block statement, or the line of the `if`, `for`
/// or `func` the block belongs to.
fn block_bol(s: &Site, cx: &Cx) -> Option<usize> {
    let block = s.parent;
    let owner = match block.parent() {
        Some(p) if !matches!(p.kind(), "statement_list" | "block") => p,
        _ => block,
    };
    Some(cx.bol_column(owner.start_byte()))
}

fn after_case(s: &Site, _: &Cx) -> bool {
    let mut prev = s.prev_child();
    while let Some(p) = prev
        && p.is_extra()
    {
        prev = p.prev_sibling();
    }
    prev.is_some_and(|c| CASES.contains(&c.kind()))
}

/// A comment between the cases of a switch. Before a case, gofmt keeps it
/// lined up with the case or with the statements of the case before;
/// before the closing brace, it goes with the statements.
fn comment_in_switch(s: &Site, cx: &Cx) -> Option<usize> {
    let base = cx.bol_column(s.parent.start_byte());
    let inner = base + cx.opts.offset;
    let node = s.node?;
    let mut next = node.next_sibling();
    while let Some(n) = next
        && n.kind() == "comment"
    {
        next = n.next_sibling();
    }
    let before_case = next.is_some_and(|n| CASES.contains(&n.kind()));
    let after_open = s.prev_child().is_some_and(|c| c.kind() == "{");
    let cur = cx.current();
    Some(if before_case && (cur == base || after_open) {
        base
    } else {
        inner
    })
}
