//! OCaml indentation (2-space `ocamlformat` conventions, `.ml` and `.mli`).

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &[],
    keep: &["string", "quoted_string", "comment"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["compilation_unit"]), Column0, Lvl(0)),
        // Leading semicolons in records, lists, and arrays align with the opening
        // delimiter `{` or `[` (`Parent`), handling both BOL `{` and inline `( {`.
        rule(
            and(&[
                node_is(&[";"]),
                parent_is(&[
                    "record_expression",
                    "record_declaration",
                    "record_pattern",
                    "list_expression",
                    "list_pattern",
                    "array_expression",
                    "array_pattern",
                ]),
            ]),
            Parent,
            Lvl(0),
        ),
        // Multi-line function type arrows `val f :\n     a\n  -> b\n  -> c`:
        // `->` aligns at `value_specification`/`type_binding` BOL + 2.
        rule(
            and(&[node_is(&["->"]), parent_is(&["function_type"])]),
            Fn(function_type_arrow_col),
            Lvl(0),
        ),
        // First argument type of a multi-line `val f :\n     a\n  -> b`:
        // aligns under the type after `-> ` (BOL + 5) when followed by `->` on a later line.
        rule(
            and(&[
                node_is(&["function_type"]),
                parent_is(&["value_specification", "type_binding"]),
                Pred(multiline_function_type),
            ]),
            ParentBol,
            Cols(5),
        ),
        // Closing delimiters and keywords align with their opener's line.
        rule(
            node_is(&[
                ")", "]", "}", "|]", "end", "done", "in", "then", "else", "with", "and",
            ]),
            ParentBol,
            Lvl(0),
        ),
        // `| pat ->` in `match`/`try`/`function`:
        rule(
            and(&[
                node_is(&["|", "match_case"]),
                parent_is(&["function_expression", "match_expression", "try_expression"]),
            ]),
            Fn(bar_anchor),
            Lvl(0),
        ),
        // Variant type constructors `| A | B`.
        rule(
            and(&[
                node_is(&["|", "constructor_declaration"]),
                parent_is(&["variant_declaration", "type_binding"]),
            ]),
            Fn(variant_bar_anchor),
            Lvl(0),
        ),
        // `when` guard in a `match_case` aligns with the pattern (`Parent`), not +2.
        rule(
            and(&[node_is(&["guard"]), parent_is(&["match_case"])]),
            Parent,
            Lvl(0),
        ),
        // Inside `| pat ->\n    body`, `match_case` starts at `pat` (2 columns past `|`),
        // so anchoring at `Parent` + 1 level gives +4 from `|`.
        rule(
            and(&[parent_is(&["match_case"]), Pred(match_case_after_bar)]),
            Parent,
            Lvl(1),
        ),
        // Wrapped parameters of `let f a b\n    c =` indent 2 levels (4 spaces) so they
        // stay distinct from the 2-space body.
        rule(
            and(&[node_is(&["parameter"]), parent_is(&["let_binding"])]),
            ParentBol,
            Lvl(2),
        ),
        // `else_clause` aligns with `if_expression`.
        rule(
            and(&[node_is(&["else_clause"]), parent_is(&["if_expression"])]),
            ParentBol,
            Lvl(0),
        ),
        // `let ... in\nbody` keeps body aligned with `let_expression`.
        rule(
            and(&[parent_is(&["let_expression"]), FieldIs(&["body"])]),
            ParentBol,
            Lvl(0),
        ),
        rule(parent_is(&["sequence_expression"]), ParentBol, Lvl(0)),
        // Chained infix operators (`|>`, `>>=`, `&&`, `||`, `$`, ...) keep the chain
        // root's column instead of indenting deeper at each link.
        rule(
            and(&[parent_is(&["infix_expression"]), Pred(is_infix_operator)]),
            Fn(infix_chain_anchor),
            Lvl(0),
        ),
        // Continuation of `application_expression`.
        rule(
            parent_is(&["application_expression"]),
            Fn(application_anchor),
            Lvl(1),
        ),
        rule(
            parent_is(&[
                "structure",
                "signature",
                "object_expression",
                "begin_expression",
                "let_binding",
                "value_definition",
                "value_specification",
                "type_definition",
                "type_binding",
                "variant_declaration",
                "record_declaration",
                "record_expression",
                "record_pattern",
                "list_expression",
                "list_pattern",
                "array_expression",
                "array_pattern",
                "parenthesized_expression",
                "parenthesized_pattern",
                "parenthesized_type",
                "module_definition",
                "module_binding",
                "module_type_definition",
                "fun_expression",
                "function_expression",
                "match_expression",
                "match_case",
                "try_expression",
                "if_expression",
                "then_clause",
                "else_clause",
                "for_expression",
                "while_expression",
                "do_clause",
                "infix_expression",
                "product_expression",
                "field_expression",
                "field_declaration",
                "method_definition",
                "class_definition",
                "class_binding",
                "external",
                "exception_definition",
                "attribute",
                "item_attribute",
                "floating_attribute",
                "extension",
                "item_extension",
                "function_type",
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
    {
        let t_bol_col = cx.bol_column(t.start_byte());
        if t.kind() == "->" {
            let line_start = cx.text.bol(t.start_byte());
            let first = cx
                .text
                .chars_from(line_start)
                .find(|&(_, c)| c != ' ' && c != '\t')
                .map(|(_, c)| c);
            let extra = if first == Some('|') {
                cx.opts.offset * 2
            } else {
                cx.opts.offset
            };
            return Indentation::Column(t_bol_col + extra);
        }
        if matches!(
            t.kind(),
            "{" | "("
                | "["
                | "[|"
                | "struct"
                | "sig"
                | "begin"
                | "object"
                | "then"
                | "else"
                | "do"
                | "="
                | "with"
                | "of"
                | "function"
                | ":"
        ) {
            return Indentation::Column(t_bol_col + cx.opts.offset);
        }
        if matches!(t.kind(), "in" | ";;") {
            return Indentation::Column(t_bol_col);
        }
    }
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

fn function_type_root(mut n: Node) -> Node {
    while let Some(p) = n.parent() {
        if p.kind() == "function_type" {
            n = p;
        } else {
            break;
        }
    }
    n
}

fn function_type_arrow_col(s: &Site, cx: &Cx) -> Option<usize> {
    let root = function_type_root(s.parent);
    if let Some(p) = root.parent()
        && matches!(
            p.kind(),
            "value_specification" | "type_binding" | "external" | "method_specification"
        )
    {
        return Some(cx.bol_column(p.start_byte()) + cx.opts.offset);
    }
    Some(cx.bol_column(root.start_byte()))
}

fn multiline_function_type(s: &Site, cx: &Cx) -> bool {
    let Some(ft) = s.node else {
        return false;
    };
    cx.text.line_of(ft.start_byte()) < cx.text.line_of(ft.end_byte())
}

fn bar_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let p = s.parent;
    let p_bol = cx.bol_column(p.start_byte());
    let p_col = cx.column(p.start_byte());
    if p_col == p_bol {
        return Some(p_bol);
    }
    // `( match x with\n| A ->` aligns `|` with `(` at `p_bol`.
    if p.kind() == "match_expression"
        && p.parent()
            .is_some_and(|gp| gp.kind() == "parenthesized_expression")
        && cx.text.line_of(p.start_byte()) == cx.text.line_of(p.parent().unwrap().start_byte())
    {
        return Some(p_bol);
    }
    Some(p_bol + cx.opts.offset)
}

fn variant_bar_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let mut p = s.parent;
    if p.kind() == "variant_declaration"
        && let Some(gp) = p.parent()
        && gp.kind() == "type_binding"
    {
        p = gp;
    }
    let p_bol = cx.bol_column(p.start_byte());
    Some(p_bol + cx.opts.offset)
}

fn match_case_after_bar(s: &Site, cx: &Cx) -> bool {
    let p_col = cx.column(s.parent.start_byte());
    let p_bol = cx.bol_column(s.parent.start_byte());
    p_col == p_bol + 2
}

fn is_infix_operator(s: &Site, _cx: &Cx) -> bool {
    let Some(n) = s.node else {
        return false;
    };
    n.kind().ends_with("_operator")
        || matches!(
            n.kind(),
            "::" | "*" | "#" | "<-" | "or" | "mod" | "land" | "lor" | "lxor"
        )
}

fn infix_chain_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let mut root: Node = s.parent;
    while let Some(p) = root.parent() {
        if p.kind() == "infix_expression" {
            root = p;
        } else {
            break;
        }
    }
    let root_bol = cx.bol_column(root.start_byte());
    let root_col = cx.column(root.start_byte());
    if root_col == root_bol {
        return Some(root_bol);
    }
    // Inside `( a\n$ b )`, `$` aligns with `(` at `root_bol`.
    if let Some(p) = root.parent()
        && p.kind() == "parenthesized_expression"
        && cx.text.line_of(p.start_byte()) == cx.text.line_of(root.start_byte())
    {
        return Some(root_bol);
    }
    Some(root_bol + cx.opts.offset)
}

fn application_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let p_col = cx.column(s.parent.start_byte());
    let p_bol = cx.bol_column(s.parent.start_byte());
    if s.parent.parent().is_some_and(|gp| {
        matches!(
            gp.kind(),
            "infix_expression" | "list_expression" | "match_case"
        )
    }) {
        Some(p_col)
    } else {
        Some(p_bol)
    }
}
