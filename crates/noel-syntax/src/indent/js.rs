//! JavaScript, TypeScript and TSX, as dprint indents them (2 columns):
//! anything that spans lines is one level in from the line where it
//! starts, and a closing bracket or tag lines up with that line.
//!
//! Prettier and Biome indent the same way, except around conditionals:
//! they count a branch's `? ` or `: ` as part of the line's indentation,
//! and indent a conditional nested in another's `: ` branch. dprint does
//! neither. Where the two differ, a line that already has Prettier's
//! column keeps it; otherwise it gets dprint's.

use tree_sitter::Node;

use super::rules::{
    self, Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation};
use crate::Lang;

pub(crate) static TABLE: Table = Table {
    transparent: &[],
    keep: &["template_string", "string", "comment", "regex"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        // A block whose `{` ends a later line of its statement's head,
        // of a parameter list's or a condition's, goes by the line the
        // statement starts on.
        rule(
            and(&[
                node_is(&["}"]),
                parent_is(&["statement_block"]),
                Pred(after_a_head),
            ]),
            Fn(statement_line),
            Lvl(0),
        ),
        rule(
            and(&[parent_is(&["statement_block"]), Pred(after_a_head)]),
            Fn(statement_line),
            Lvl(1),
        ),
        rule(node_is(&[")", "]", "}"]), Fn(parent_line), Lvl(0)),
        rule(
            and(&[
                node_is(&[">"]),
                parent_is(&["type_arguments", "type_parameters", "jsx_opening_element"]),
            ]),
            Fn(parent_line),
            Lvl(0),
        ),
        rule(
            node_is(&["/>", "jsx_closing_element", "else_clause"]),
            Fn(parent_line),
            Lvl(0),
        ),
        // The `while` that ends a `do`.
        rule(
            and(&[node_is(&["while"]), parent_is(&["do_statement"])]),
            Fn(parent_line),
            Lvl(0),
        ),
        // A class's `{` on a line of its own, where Prettier puts it
        // after an `extends` or `implements` on a line of its own, and
        // an `implements` there, which lines up with the `extends`.
        rule(node_is(&["class_body"]), Fn(parent_line), Lvl(0)),
        rule(
            and(&[
                node_is(&["implements_clause"]),
                parent_is(&["class_heritage"]),
            ]),
            Fn(grandparent_inner),
            Lvl(0),
        ),
        rule(parent_is(&["program"]), Column0, Lvl(0)),
        // Text in an element, past its first line.
        rule(parent_is(&["jsx_text"]), Fn(grandparent_inner), Lvl(0)),
        // The `|` lines of a union that starts a line of its own.
        rule(
            and(&[
                node_is(&["|", "&"]),
                parent_is(&["union_type", "intersection_type"]),
            ]),
            Fn(union_line),
            Lvl(0),
        ),
        // What follows a decorator lines up with it.
        rule(Pred(after_decorator), Parent, Lvl(0)),
        rule(
            parent_is(&["binary_expression"]),
            Fn(binary_operand),
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["?", ":"]), parent_is(&["ternary_expression"])]),
            Fn(ternary_branch),
            Lvl(0),
        ),
        // A blank line after a case is for the case's statements.
        rule(
            and(&[NoNode, parent_is(&["switch_body"]), Pred(after_case)]),
            Fn(parent_inner),
            Lvl(1),
        ),
        // A statement's block, or a `switch`'s, whose `{` starts a line.
        // No formatter leaves it there, so it goes where the modes put
        // it: js-ts-mode at the statement's column, and
        // typescript-ts-mode has no rule for it, which leaves it to the
        // one below.
        rule(
            and(&[node_is(&["statement_block"]), Pred(of_a_statement)]),
            Fn(parent_line),
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["switch_body"]), Pred(javascript)]),
            Fn(parent_line),
            Lvl(0),
        ),
        // Everything else continues its parent.
        rule(Always, Fn(parent_inner), Lvl(0)),
    ],
};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if let Some(i) = rules::keep(cx, &TABLE) {
        return i;
    }
    let site = Site::new(cx, TABLE.transparent);
    if site.parent.kind() == "ERROR" && site.parent.parent().is_some_and(|g| g.kind() == "program")
    {
        return Indentation::Keep;
    }
    // A `catch` or a `finally` that starts a line. No formatter leaves
    // one there, and neither mode has a rule for it: it stays where it
    // is, which is at its `try`'s column when it is typed there.
    if site
        .node
        .is_some_and(|n| matches!(n.kind(), "catch_clause" | "finally_clause"))
    {
        return Indentation::Keep;
    }
    rules::indent(cx, &TABLE)
}

/// [`indent`] for a line of a `<script>` in `mhtml-ts-mode`, whose top
/// level is at `top_col`, in from the tag. Everything else goes by the
/// lines around it, wherever they are.
pub(crate) fn indent_in_mhtml(cx: &Cx, top_col: usize) -> Indentation {
    if rules::keep(cx, &TABLE).is_none()
        && Site::new(cx, TABLE.transparent).parent.kind() == "program"
    {
        return Indentation::Column(top_col);
    }
    indent(cx)
}

/// The column `delta` in from the line containing `pos`. If that line
/// starts with a conditional's `? ` or `: `, Prettier counts them as part
/// of the indentation and dprint doesn't.
fn from_line(cx: &Cx, pos: usize, delta: usize) -> usize {
    let first = cx.first_nonblank(cx.text.line_of(pos));
    let col = cx.column(first) + delta;
    let branch = matches!(cx.text.byte_at(first), Some(b'?' | b':'))
        && cx.text.byte_at(first + 1) == Some(b' ')
        && cx
            .smallest_at(first)
            .parent()
            .is_some_and(|p| p.kind() == "ternary_expression");
    if branch {
        prettier_or(cx, col, col + 2)
    } else {
        col
    }
}

/// dprint's column, or Prettier's if the line has it already.
fn prettier_or(cx: &Cx, dprint: usize, prettier: usize) -> usize {
    if !cx.blank && cx.current() == prettier {
        prettier
    } else {
        dprint
    }
}

fn parent_line(s: &Site, cx: &Cx) -> Option<usize> {
    Some(from_line(cx, s.parent.start_byte(), 0))
}

fn parent_inner(s: &Site, cx: &Cx) -> Option<usize> {
    Some(from_line(cx, s.parent.start_byte(), cx.opts.offset))
}

fn grandparent_inner(s: &Site, cx: &Cx) -> Option<usize> {
    Some(from_line(cx, s.grandparent()?.start_byte(), cx.opts.offset))
}

/// A conditional's `?` and `:` lines: one level in from its first line.
/// A conditional in another's `: ` branch is one level in from the `:` for
/// Prettier, and lined up with it for dprint.
fn ternary_branch(s: &Site, cx: &Cx) -> Option<usize> {
    let t = s.parent;
    let base = cx.bol_column(t.start_byte());
    let nested = !cx.standalone(t)
        && t.parent().is_some_and(|p| {
            p.kind() == "ternary_expression"
                && p.child_by_field_name("alternative")
                    .is_some_and(|a| a.id() == t.id())
        });
    Some(if nested {
        prettier_or(cx, base, base + cx.opts.offset)
    } else {
        base + cx.opts.offset
    })
}

/// Whether a block in JavaScript is a function's or a statement's own,
/// an `if`'s or a loop's, and not a statement among others. An arrow
/// function's is part of an expression, and continues it.
fn of_a_statement(s: &Site, cx: &Cx) -> bool {
    cx.lang == Lang::JavaScript
        && !matches!(
            s.parent.kind(),
            "program" | "statement_block" | "switch_case" | "switch_default" | "arrow_function"
        )
}

fn javascript(_: &Site, cx: &Cx) -> bool {
    cx.lang == Lang::JavaScript
}

/// What the block around the line is a function's or a statement's
/// block of, if its `{` comes after something else on its line and the
/// function or statement starts on a line before that one.
fn head<'a>(s: &Site<'a>, cx: &Cx) -> Option<Node<'a>> {
    let block = s.parent;
    let of = block.parent()?;
    let own = !matches!(
        of.kind(),
        "program" | "statement_block" | "switch_case" | "switch_default"
    );
    let later = cx.text.line_of(of.start_byte()) < cx.text.line_of(block.start_byte());
    (own && later && !cx.standalone(block)).then_some(of)
}

fn after_a_head(s: &Site, cx: &Cx) -> bool {
    head(s, cx).is_some()
}

fn statement_line(s: &Site, cx: &Cx) -> Option<usize> {
    Some(from_line(cx, head(s, cx)?.start_byte(), 0))
}

fn after_case(s: &Site, _: &Cx) -> bool {
    let mut prev = s.prev_child();
    while let Some(p) = prev
        && p.is_extra()
    {
        prev = p.prev_sibling();
    }
    prev.is_some_and(|c| matches!(c.kind(), "switch_case" | "switch_default"))
}

fn after_decorator(s: &Site, _: &Cx) -> bool {
    s.node
        .and_then(|n| n.prev_sibling())
        .is_some_and(|p| p.kind() == "decorator" && p.start_byte() == s.parent.start_byte())
}

fn union_line(s: &Site, cx: &Cx) -> Option<usize> {
    let mut u = s.parent;
    while let Some(p) = u.parent()
        && matches!(p.kind(), "union_type" | "intersection_type")
    {
        u = p;
    }
    Some(if cx.standalone(u) {
        cx.column(u.start_byte())
    } else {
        from_line(cx, u.start_byte(), cx.opts.offset)
    })
}

/// How tightly a binary operator binds; operators that bind the same are
/// formatted as one list.
fn precedence(op: &str) -> u8 {
    match op {
        "??" | "||" => 1,
        "&&" => 2,
        "|" => 3,
        "^" => 4,
        "&" => 5,
        "==" | "!=" | "===" | "!==" => 6,
        "<" | ">" | "<=" | ">=" | "instanceof" | "in" => 7,
        "<<" | ">>" | ">>>" => 8,
        "+" | "-" => 9,
        "*" | "/" | "%" => 10,
        _ => 11,
    }
}

fn operator(n: Node<'_>) -> Option<&str> {
    Some(n.child_by_field_name("operator")?.kind())
}

/// A line inside a binary expression. The operands of a list of operators
/// that bind the same, which starts a line of its own (after `=`,
/// `return (`, `if (`), line up with it; otherwise, as in arguments and
/// in an operand of an operator that binds differently, they are one
/// level in from where it starts.
fn binary_operand(s: &Site, cx: &Cx) -> Option<usize> {
    let mut b = s.parent;
    let prec = precedence(operator(b)?);
    while let Some(p) = b.parent()
        && p.kind() == "binary_expression"
        && operator(p).is_some_and(|op| precedence(op) == prec)
    {
        b = p;
    }
    let nested = b.parent().is_some_and(|p| {
        matches!(
            p.kind(),
            "binary_expression" | "arguments" | "array" | "jsx_expression"
        )
    });
    // In parentheses, or as a conditional's test, the operands line up with
    // the line the expression starts on, unless the parentheses are an
    // operand themselves.
    let aligned = b.parent().is_some_and(|p| match p.kind() {
        "parenthesized_expression" => p.parent().is_none_or(|pp| pp.kind() != "binary_expression"),
        "ternary_expression" => p
            .child_by_field_name("condition")
            .is_some_and(|c| c.id() == b.id()),
        _ => false,
    });
    Some(if cx.standalone(b) && !nested {
        cx.column(b.start_byte())
    } else if aligned {
        from_line(cx, b.start_byte(), 0)
    } else {
        from_line(cx, b.start_byte(), cx.opts.offset)
    })
}
