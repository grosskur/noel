//! Odin indentation (`odinfmt` / Odin core library tab conventions).

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &[],
    keep: &["string", "block_comment"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["source_file"]), Column0, Lvl(0)),
        rule(node_is(&["}", ")", "]"]), ParentBol, Lvl(0)),
        // `case` aligns with its enclosing `switch` statement.
        rule(
            and(&[
                node_is(&["switch_case"]),
                parent_is(&["block", "switch_statement"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[
                node_is(&["else", "else_clause", "else_if_clause", "else_when_clause"]),
                parent_is(&["if_statement", "when_statement"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            parent_is(&[
                "block",
                "switch_case",
                "struct_type",
                "enum_type",
                "union_type",
                "bit_field_type",
                "struct",
                "parameters",
                "polymorphic_parameters",
                "call_expression",
                "selector_call_expression",
                "foreign_block",
                "parenthesized_expression",
                "tuple_type",
                "array_type",
                "slice_expression",
                "index_expression",
                "attributes",
                "binary_expression",
                "ternary_expression",
                "variable_declaration",
                "const_declaration",
                "assignment_statement",
                "return_statement",
                "if_statement",
                "when_statement",
                "for_statement",
                "switch_statement",
                "where_clause",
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
        && matches!(t.kind(), "{" | "(" | "[" | ":")
    {
        return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
    }
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}
