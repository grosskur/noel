//! Gleam indentation (2-space `gleam format` conventions).

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &["function_body", "case_clauses", "data_constructors"],
    keep: &["string"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["source_file"]), Column0, Lvl(0)),
        rule(node_is(&["}", ")", "]", ">>"]), ParentBol, Lvl(0)),
        rule(
            and(&[node_is(&["{"]), parent_is(&["case"])]),
            ParentBol,
            Lvl(0),
        ),
        // Pipe and binary operator chains (and comments between their operands)
        // keep the chain root's indentation.
        rule(
            and(&[
                parent_is(&["binary_expression"]),
                Pred(is_binary_chain_continuation),
            ]),
            Fn(binary_chain_anchor),
            Lvl(0),
        ),
        rule(
            parent_is(&[
                "block",
                "case",
                "case_clause",
                "function",
                "external_function",
                "anonymous_function",
                "type_definition",
                "data_constructors",
                "data_constructor_arguments",
                "arguments",
                "function_parameters",
                "function_parameter_types",
                "tuple",
                "tuple_type",
                "tuple_pattern",
                "list",
                "list_pattern",
                "bit_string",
                "bit_string_pattern",
                "unqualified_imports",
                "record_update_arguments",
                "record_pattern_arguments",
                "type_arguments",
                "type_parameters",
                "let",
                "let_assert",
                "use",
                "constant",
                "type_alias",
                "binary_expression",
                "function_call",
                "field_access",
                "assert",
                "panic",
                "todo",
                "echo",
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
        && matches!(t.kind(), "{" | "(" | "[" | "<<" | "->")
    {
        return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
    }
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

fn is_binary_chain_continuation(s: &Site, cx: &Cx) -> bool {
    let Some(node) = s.node else {
        return false;
    };
    let op_or_comment = node.kind() == "comment"
        || s.parent
            .child_by_field_name("operator")
            .is_some_and(|op| op.start_byte() == node.start_byte());
    if !op_or_comment {
        return false;
    }
    let root = binary_chain_root(s.parent);
    cx.text.line_of(root.start_byte()) < cx.line
}

fn binary_chain_root(mut n: Node) -> Node {
    while let Some(p) = n.parent() {
        if p.kind() == "binary_expression" {
            n = p;
        } else {
            break;
        }
    }
    n
}

fn binary_chain_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let root = binary_chain_root(s.parent);
    let root_bol = cx.bol_column(root.start_byte());
    let root_col = cx.column(root.start_byte());
    if root_col == root_bol {
        Some(root_bol)
    } else {
        // Inside `let x = a\n  |> b` or `return a\n  + b`.
        Some(root_bol + cx.opts.offset)
    }
}
