//! Erlang indentation (4-space `erlfmt` / OTP conventions).

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &["clause_body", "exprs"],
    keep: &["string"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["source_file"]), Column0, Lvl(0)),
        // Subsequent function clauses start at column 0.
        rule(
            and(&[node_is(&["function_clause"]), parent_is(&["fun_decl"])]),
            Column0,
            Lvl(0),
        ),
        // `->` on its own line after a multi-line clause head/guard aligns with the clause.
        rule(
            and(&[
                node_is(&["clause_body", "->"]),
                parent_is(&["function_clause", "cr_clause", "if_clause", "catch_clause"]),
                Pred(starts_with_arrow),
            ]),
            ParentBol,
            Lvl(0),
        ),
        // Guard clauses after `when\n    G1;` align with the guard's first clause.
        rule(
            and(&[node_is(&["guard_clause"]), parent_is(&["guard"])]),
            ParentBol,
            Lvl(0),
        ),
        // `when` in `-spec` / `-callback` aligns with the attribute.
        rule(node_is(&["type_guards"]), ParentBol, Lvl(0)),
        // Closing brackets and block-ending keywords/clauses align with their parent's line.
        rule(
            node_is(&[
                ")",
                "]",
                "}",
                ">>",
                "end",
                "after",
                "catch",
                "of",
                "try_after",
                "try_catch",
            ]),
            ParentBol,
            Lvl(0),
        ),
        // Union types and cons-tail `|` chains align with the first item of the `pipe` chain.
        rule(
            and(&[node_is(&["|"]), parent_is(&["pipe"])]),
            Fn(pipe_chain_bol),
            Lvl(0),
        ),
        // Chained binary operators (`orelse`, `andalso`, `++`, `+`, ...) align with the
        // chain root rather than indenting per nesting level.
        rule(parent_is(&["binary_op_expr"]), Fn(binary_chain_col), Lvl(0)),
        // Clause headers and bodies indent one level inside their enclosing construct.
        rule(
            parent_is(&[
                "function_clause",
                "cr_clause",
                "if_clause",
                "catch_clause",
                "case_expr",
                "if_expr",
                "try_expr",
                "try_after",
                "try_catch",
                "receive_expr",
                "block_expr",
                "anonymous_fun",
                "tuple",
                "list",
                "map_expr",
                "map_expr_update",
                "record_expr",
                "record_update_expr",
                "record_decl",
                "binary",
                "args",
                "expr_args",
                "var_args",
                "list_comprehension",
                "binary_comprehension",
                "map_comprehension",
                "spec",
                "callback",
                "type_alias",
                "opaque",
                "nominal",
                "export_attribute",
                "export_type_attribute",
                "import_attribute",
                "pp_define",
                "match_expr",
                "call",
                "paren_expr",
                "guard",
                "guard_clause",
                "type_sig",
                "type_guards",
                "ann_type",
                "pipe",
                "lc_exprs",
                "bc_exprs",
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
            "{" | "("
                | "["
                | "<<"
                | "->"
                | "of"
                | "begin"
                | "try"
                | "receive"
                | "if"
                | "after"
                | "catch"
        )
    {
        return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
    }
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

fn starts_with_arrow(_s: &Site, cx: &Cx) -> bool {
    cx.text.starts_with_at(cx.bol, "->")
}

fn pipe_chain_bol(s: &Site, cx: &Cx) -> Option<usize> {
    let mut root = s.parent;
    while let Some(p) = root.parent() {
        if p.kind() == "pipe" {
            root = p;
        } else {
            break;
        }
    }
    Some(cx.bol_column(root.start_byte()))
}

fn binary_chain_col(s: &Site, cx: &Cx) -> Option<usize> {
    let mut root: Node = s.parent;
    while let Some(p) = root.parent() {
        if p.kind() == "binary_op_expr" {
            root = p;
        } else {
            break;
        }
    }
    let root_bol = cx.bol_column(root.start_byte());
    let root_col = cx.column(root.start_byte());
    if root_col == root_bol {
        // Chain began at start of a line; indent continuation once if the first
        // operand is on the same line, or align with subsequent operands.
        let prev_is_root_line = cx.text.line_of(root.start_byte()) + 1 == cx.line;
        if prev_is_root_line {
            Some(root_bol + cx.opts.offset)
        } else {
            // Check whether the parent binary_op_expr's lhs starts on the root line.
            Some(root_bol + cx.opts.offset)
        }
    } else {
        Some(root_bol + cx.opts.offset)
    }
}
