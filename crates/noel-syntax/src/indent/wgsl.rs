//! WGSL / WESL indentation (4-space WebGPU shader conventions).

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &["argument_list", "param_list"],
    keep: &["block_comment"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["translation_unit"]), Column0, Lvl(0)),
        rule(
            node_is(&["preproc_directive", "preproc_bevy_import", "preproc_custom"]),
            Column0,
            Lvl(0),
        ),
        rule(node_is(&["}", ")", "]"]), ParentBol, Lvl(0)),
        rule(
            and(&[
                node_is(&["else", "else_clause", "else_if_clause"]),
                parent_is(&["if_statement"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        // `case` / `default` clauses indent 1 level inside `switch_body`.
        rule(
            and(&[
                node_is(&["case_clause", "default_alone_clause", "switch_clause"]),
                parent_is(&["switch_body"]),
            ]),
            ParentBol,
            Lvl(1),
        ),
        // `{` of a `compound_statement` inside `function_decl` / `if_clause` / `case_clause`
        // aligns with its header when placed on its own line.
        rule(
            and(&[
                node_is(&["compound_statement", "struct_body", "switch_body"]),
                parent_is(&[
                    "function_decl",
                    "struct_decl",
                    "if_clause",
                    "else_if_clause",
                    "else_clause",
                    "for_statement",
                    "while_statement",
                    "loop_statement",
                    "continuing_statement",
                    "switch_statement",
                    "case_clause",
                    "default_alone_clause",
                ]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            parent_is(&[
                "compound_statement",
                "struct_body",
                "switch_body",
                "case_clause",
                "default_alone_clause",
                "param_list",
                "argument_list",
                "paren_expression",
                "template_list",
                "import_collection",
                "binary_expression",
                "assignment_statement",
                "variable_or_value_statement",
                "global_variable_decl",
                "global_value_decl",
                "return_statement",
                "function_header",
                "if_clause",
                "else_if_clause",
                "for_header",
                "while_statement",
                "call_expression",
                "indexing_expression",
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
