//! Prisma schema indentation (2-space `prisma format` style).

use super::rules::{Anchor::*, Comments, Matcher::*, Offset::*, Table, node_is, parent_is, rule};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &[],
    keep: &["string"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["program"]), Column0, Lvl(0)),
        rule(
            NPGp(None, Some(&["ERROR"]), Some(&["program"])),
            Column0,
            Lvl(0),
        ),
        rule(node_is(&["}", ")", "]"]), ParentBol, Lvl(0)),
        rule(
            parent_is(&[
                "statement_block",
                "enum_block",
                "arguments",
                "array",
                "call_expression",
                "column_declaration",
                "assignment_expression",
                "attribute",
                "block_attribute_declaration",
            ]),
            ParentBol,
            Lvl(1),
        ),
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
