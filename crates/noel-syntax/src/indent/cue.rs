//! CUE indentation (`cue fmt` tab conventions).

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &[],
    keep: &["string"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["source_file"]), Column0, Lvl(0)),
        rule(node_is(&["}", ")", "]"]), ParentBol, Lvl(0)),
        rule(
            and(&[
                node_is(&["else_clause", "else"]),
                parent_is(&["comprehension"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        // Binary operator chains (`&`, `|`, `+`, ...) align with the chain root.
        rule(
            and(&[
                parent_is(&["binary_expression"]),
                Pred(is_binary_chain_line),
            ]),
            Fn(binary_chain_anchor),
            Lvl(0),
        ),
        rule(
            parent_is(&[
                "struct_lit",
                "list_lit",
                "import_spec_list",
                "parenthesized_expression",
                "arguments",
                "parameters",
                "field",
                "let_clause",
                "comprehension",
                "binary_expression",
                "call_expression",
                "index_expression",
                "function",
                "interpolation",
                "raw_interpolation",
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

fn is_binary_chain_line(s: &Site, cx: &Cx) -> bool {
    let mut root: Node = s.parent;
    while let Some(p) = root.parent() {
        if p.kind() == "binary_expression" {
            root = p;
        } else {
            break;
        }
    }
    cx.text.line_of(root.start_byte()) < cx.line
}

fn binary_chain_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let mut root: Node = s.parent;
    while let Some(p) = root.parent() {
        if p.kind() == "binary_expression" {
            root = p;
        } else {
            break;
        }
    }
    let root_bol = cx.bol_column(root.start_byte());
    let root_col = cx.column(root.start_byte());
    if root_col == root_bol {
        Some(root_bol)
    } else {
        Some(root_bol + cx.opts.offset)
    }
}
