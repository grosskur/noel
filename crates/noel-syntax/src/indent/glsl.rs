//! GLSL indentation (C-style shader conventions).

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &[],
    keep: &["string_literal", "comment"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["translation_unit"]), Column0, Lvl(0)),
        // Preprocessor directives sit at column 0.
        rule(
            node_is(&[
                "preproc_call",
                "preproc_def",
                "preproc_function_def",
                "preproc_if",
                "preproc_ifdef",
                "preproc_elif",
                "preproc_elifdef",
                "preproc_else",
                "preproc_include",
                "preproc_extension",
                "#if",
                "#ifdef",
                "#ifndef",
                "#elif",
                "#else",
                "#endif",
                "#define",
                "#include",
            ]),
            Column0,
            Lvl(0),
        ),
        rule(node_is(&["}", ")", "]"]), ParentBol, Lvl(0)),
        // Allman-style `{` on its own line aligns with its declaration/statement.
        rule(
            and(&[
                node_is(&[
                    "compound_statement",
                    "field_declaration_list",
                    "enumerator_list",
                ]),
                parent_is(&[
                    "function_definition",
                    "declaration",
                    "if_statement",
                    "else_clause",
                    "for_statement",
                    "while_statement",
                    "do_statement",
                    "switch_statement",
                    "struct_specifier",
                    "union_specifier",
                    "enum_specifier",
                ]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[
                node_is(&["else", "else_clause"]),
                parent_is(&["if_statement"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[
                node_is(&["case_statement"]),
                parent_is(&["compound_statement"]),
            ]),
            ParentBol,
            Lvl(1),
        ),
        rule(
            parent_is(&[
                "compound_statement",
                "field_declaration_list",
                "enumerator_list",
                "parameter_list",
                "argument_list",
                "initializer_list",
                "parenthesized_expression",
                "layout_qualifiers",
                "case_statement",
                "if_statement",
                "else_clause",
                "for_statement",
                "while_statement",
                "do_statement",
                "switch_statement",
                "binary_expression",
                "conditional_expression",
                "assignment_expression",
                "declaration",
                "init_declarator",
                "return_statement",
                "call_expression",
            ]),
            ParentBol,
            Lvl(1),
        ),
        rule(
            parent_is(&[
                "preproc_if",
                "preproc_ifdef",
                "preproc_elif",
                "preproc_else",
            ]),
            ParentBol,
            Lvl(0),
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
