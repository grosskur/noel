//! Rego indentation (`opa fmt` conventions).

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &["query"],
    keep: &[
        "quoted_string",
        "raw_string",
        "interpolated_string_double",
        "interpolated_string_raw",
    ],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["module", "source_file"]), Column0, Lvl(0)),
        // Rego's closing delimiters are named nodes.
        rule(
            node_is(&["close_curly", "close_bracket", "close_paren", "}", "]", ")"]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["else"]), parent_is(&["rule", "rule_body"])]),
            ParentBol,
            Lvl(0),
        ),
        // `with ... as ...` modifiers on a continuation line indent 1 level past
        // the expression (`rule_body` BOL + 2 levels).
        rule(
            and(&[node_is(&["with_modifier"]), parent_is(&["rule_body"])]),
            ParentBol,
            Lvl(2),
        ),
        rule(
            parent_is(&[
                "rule_body",
                "array",
                "array_compr",
                "object",
                "object_compr",
                "set",
                "set_compr",
                "non_empty_set",
                "expr_parens",
                "fn_args",
                "rule_args",
                "object_item",
                "rule",
                "rule_head",
                "expr",
                "expr_infix",
                "expr_call",
                "expr_every",
                "logical_and",
                "logical_or",
                "logical_group",
                "with_modifier",
                "interpolation",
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
        && matches!(
            t.kind(),
            "{" | "(" | "[" | "open_curly" | "open_paren" | "open_bracket"
        )
    {
        return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
    }
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}
