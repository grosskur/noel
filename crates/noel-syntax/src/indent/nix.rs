//! Nix, in 2-space `nixfmt` (RFC 166) style.

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, field_is, node_is, parent_is,
    rule,
};
use super::{Cx, Indentation, children, generic, rules};

/// Bracketed and block-like containers whose children indent one level.
const CONTAINERS: &[&str] = &[
    "attrset_expression",
    "rec_attrset_expression",
    "let_attrset_expression",
    "list_expression",
    "parenthesized_expression",
    "formals",
    "formal",
    "interpolation",
    "binding",
    "apply_expression",
    "inherit",
    "inherit_from",
];

/// Prefix expression wrappers (`x: body`, `with e; body`, `assert c; body`)
/// whose body stays at the wrapper's own column when the wrapper starts its
/// line, and indents one level when the wrapper began mid-line (e.g. after `=`).
const WRAPPERS: &[&str] = &[
    "function_expression",
    "with_expression",
    "assert_expression",
];

pub(crate) static TABLE: Table = Table {
    transparent: &["binding_set", "inherited_attrs"],
    keep: &["indented_string_expression", "string_expression", "comment"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        // Top-level expressions.
        rule(parent_is(&["source_code"]), Column0, Lvl(0)),
        rule(
            NPGp(None, Some(&["ERROR"]), Some(&["source_code"])),
            Column0,
            Lvl(0),
        ),
        // `inherit (expr)`'s closing `)` aligns with its opening `(`.
        rule(
            and(&[node_is(&[")"]), parent_is(&["inherit_from"])]),
            Fn(inherit_paren_bol),
            Lvl(0),
        ),
        // Other closing delimiters align with their parent's start line.
        rule(node_is(&[")", "]", "}"]), ParentBol, Lvl(0)),
        // `inherit` expression inside `(...)` indents one level from its `(`.
        rule(
            and(&[parent_is(&["inherit_from"]), field_is(&["expression"])]),
            Fn(inherit_paren_bol),
            Lvl(1),
        ),
        // `let ... in body`: `in`, the body, and comments after `in` align
        // with `let`; bindings between `let` and `in` indent one level.
        rule(
            and(&[node_is(&["in"]), parent_is(&["let_expression"])]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[parent_is(&["let_expression"]), Pred(after_in)]),
            ParentBol,
            Lvl(0),
        ),
        rule(parent_is(&["let_expression"]), ParentBol, Lvl(1)),
        // `if cond then a else b`: `then`, `else`, chained `else if`, and
        // comments introducing `then`/`else` align with `if`; branch bodies
        // indent one level.
        rule(
            and(&[node_is(&["then", "else"]), parent_is(&["if_expression"])]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[
                node_is(&["if_expression"]),
                parent_is(&["if_expression"]),
                field_is(&["alternative"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[
                node_is(&["comment"]),
                parent_is(&["if_expression"]),
                Pred(before_if_clause),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(parent_is(&["if_expression"]), ParentBol, Lvl(1)),
        // `x: body`, `with e; body`, `assert c; body`.
        rule(
            and(&[parent_is(WRAPPERS), Pred(after_wrapper_sep)]),
            Fn(wrapper_body_col),
            Lvl(0),
        ),
        rule(parent_is(WRAPPERS), ParentBol, Lvl(1)),
        // Binary operators, comments between operands, and operands in a
        // binary chain align with the chain's start line (RFC 166).
        rule(
            parent_is(&["binary_expression", "has_attr_expression"]),
            Fn(binary_col),
            Lvl(0),
        ),
        // `.attr` on a line of its own after a multi-line expression aligns
        // with the expression.
        rule(
            and(&[node_is(&["."]), parent_is(&["select_expression"])]),
            ParentBol,
            Lvl(0),
        ),
        rule(parent_is(&["select_expression"]), ParentBol, Lvl(1)),
        // Bracketed collections, bindings, function calls, and `inherit`.
        rule(parent_is(CONTAINERS), ParentBol, Lvl(1)),
        rule(NoNode, ParentBol, Lvl(1)),
    ],
};

/// Indent `cx` according to Nix rules, handling unfinished openers when
/// pressing `RET` in incomplete code.
pub(crate) fn indent(cx: &Cx) -> Indentation {
    if let Some(i) = rules::keep(cx, &TABLE) {
        return i;
    }
    if cx.blank
        && let Some(t) = generic::last_token_before(cx, cx.root, cx.start)
        && matches!(t.kind(), "let" | "then" | "else" | "=" | "{" | "[" | "(")
    {
        return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
    }
    if let Some(col) = generic::recover(cx, false) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

/// Column of `inherit_from`'s opening `(`.
fn inherit_paren_bol(s: &Site, cx: &Cx) -> Option<usize> {
    let open = children(s.parent).find(|c| !c.is_named() && c.kind() == "(")?;
    Some(cx.bol_column(open.start_byte()))
}

/// Whether `s` sits after the `in` token of a `let_expression`.
fn after_in(s: &Site, _: &Cx) -> bool {
    let Some(in_tok) = children(s.parent).find(|c| !c.is_named() && c.kind() == "in") else {
        return false;
    };
    s.pos >= in_tok.end_byte()
}

/// Whether a comment inside `if_expression` precedes `then`, `else`, or a
/// chained `if_expression` alternative.
fn before_if_clause(s: &Site, _: &Cx) -> bool {
    let Some(node) = s.node else {
        return false;
    };
    let mut next = node.next_sibling();
    while let Some(n) = next {
        if n.kind() == "comment" {
            next = n.next_sibling();
            continue;
        }
        return matches!(n.kind(), "then" | "else" | "if_expression");
    }
    false
}

/// Whether `s` sits after `:` (in `function_expression`) or `;` (in
/// `with_expression` / `assert_expression`).
fn after_wrapper_sep(s: &Site, _: &Cx) -> bool {
    let sep = if s.parent.kind() == "function_expression" {
        ":"
    } else {
        ";"
    };
    let Some(tok) = children(s.parent).find(|c| !c.is_named() && c.kind() == sep) else {
        return false;
    };
    s.pos >= tok.end_byte()
}

/// Body column for `function_expression`, `with_expression`, or
/// `assert_expression`: stay at the wrapper chain's start column when the
/// chain starts its line (`{ pkgs }:\nlet ...`), or indent one level when
/// it started mid-line (`foo = x:\n  body`).
fn wrapper_body_col(s: &Site, cx: &Cx) -> Option<usize> {
    let mut top = s.parent;
    let line = cx.text.line_of(top.start_byte());
    while let Some(p) = top.parent() {
        if WRAPPERS.contains(&p.kind()) && cx.text.line_of(p.start_byte()) == line {
            top = p;
        } else {
            break;
        }
    }
    let base = cx.bol_column(top.start_byte());
    if cx.standalone(top) {
        Some(base)
    } else {
        Some(base + cx.opts.offset)
    }
}

/// Column for lines inside a `binary_expression` / `has_attr_expression`.
/// Walk up to the outermost binary expression on the same operator chain
/// (stopping if an outer operator wrapped its right operand onto a new line,
/// as in `a\n&&\n  b\n  == c`).
fn binary_col(s: &Site, cx: &Cx) -> Option<usize> {
    if let Some(op) = s.parent.child_by_field_name("operator")
        && cx.text.line_of(op.end_byte()) < cx.line
    {
        return Some(cx.bol_column(op.start_byte()) + cx.opts.offset);
    }
    let mut top = s.parent;
    while let Some(p) = top.parent() {
        if !matches!(p.kind(), "binary_expression" | "has_attr_expression") {
            break;
        }
        if let Some(op) = p.child_by_field_name("operator")
            && p.child_by_field_name("right")
                .is_some_and(|r| r.id() == top.id())
            && cx.text.line_of(op.end_byte()) < cx.text.line_of(top.start_byte())
        {
            break;
        }
        top = p;
    }
    let base = cx.bol_column(top.start_byte());
    if is_binary_op_or_comment(s.node) || cx.standalone(top) {
        Some(base)
    } else {
        Some(base + cx.opts.offset)
    }
}

fn is_binary_op_or_comment(node: Option<Node>) -> bool {
    node.is_some_and(|n| {
        n.kind() == "comment"
            || (!n.is_named()
                && matches!(
                    n.kind(),
                    "++" | "//"
                        | "&&"
                        | "||"
                        | "->"
                        | "=="
                        | "!="
                        | "<"
                        | "<="
                        | ">"
                        | ">="
                        | "+"
                        | "-"
                        | "*"
                        | "/"
                        | "?"
                ))
    })
}
