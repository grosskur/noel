//! Nushell indentation (4-space stdlib conventions).

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &["record_body", "list_body", "attribute_list", "pipe_element"],
    keep: &["val_string", "val_interpolated"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["nu_script"]), Column0, Lvl(0)),
        rule(node_is(&["}", ")", "]"]), ParentBol, Lvl(0)),
        // Attributes (`@example ...`) and leading keywords (`export`, `def`, `extern`)
        // in a declaration stay aligned with the declaration's start.
        rule(
            and(&[
                node_is(&[
                    "attribute",
                    "export",
                    "def",
                    "extern",
                    "alias",
                    "module",
                    "type",
                    "const",
                ]),
                parent_is(&[
                    "decl_def",
                    "decl_extern",
                    "decl_alias",
                    "decl_module",
                    "decl_type",
                    "decl_export",
                    "stmt_const",
                ]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["else"]), parent_is(&["ctrl_if"])]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["catch", "finally"]), parent_is(&["ctrl_try"])]),
            ParentBol,
            Lvl(0),
        ),
        // Pipelines in parentheses/blocks stay aligned with the first command in the pipeline.
        rule(
            and(&[node_is(&["|"]), parent_is(&["pipeline"])]),
            ParentBol,
            Lvl(0),
        ),
        // Multi-line command arguments inside `(\n    cmd\n    arg1\n    arg2\n)` align
        // with `cmd` when `cmd` started on its own line inside `(...)`.
        rule(
            and(&[parent_is(&["command"]), Pred(command_in_multiline_parens)]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            parent_is(&[
                "block",
                "val_record",
                "val_list",
                "val_table",
                "val_closure",
                "val_binary",
                "ctrl_match",
                "match_arm",
                "default_arm",
                "ctrl_if",
                "ctrl_for",
                "ctrl_while",
                "ctrl_loop",
                "ctrl_try",
                "decl_def",
                "decl_extern",
                "decl_module",
                "decl_export",
                "parameter_bracks",
                "parameter_parens",
                "expr_parenthesized",
                "expr_interpolated",
                "stmt_let",
                "stmt_mut",
                "stmt_const",
                "assignment",
                "expr_binary",
                "command",
                "command_list",
                "record_entry",
                "val_entry",
                "attribute_list",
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
        && matches!(t.kind(), "{" | "(" | "[" | "=>")
    {
        return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
    }
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

fn command_in_multiline_parens(s: &Site, cx: &Cx) -> bool {
    let mut cur = s.parent.parent();
    while let Some(p) = cur {
        if matches!(p.kind(), "pipe_element" | "pipeline") {
            cur = p.parent();
            continue;
        }
        return p.kind() == "expr_parenthesized"
            && cx.text.line_of(p.start_byte()) < cx.text.line_of(s.parent.start_byte());
    }
    false
}
