//! Kotlin, indented by the official Kotlin coding conventions (4 spaces,
//! matching `ktlint` and `ktfmt --kotlinlang-style`).

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, children};

const COMMENTS: &[&str] = &["line_comment", "block_comment"];

/// Braced bodies whose members are one level in from the construct that
/// owns the body (rather than the line the `{` itself sits on, which may
/// be a continued parameter list or supertype clause).
const BODIES: &[&str] = &["block", "class_body", "enum_class_body"];

/// Bracketed lists and blocks whose items indent one level from their
/// opening line.
const CONTAINERS: &[&str] = &[
    "lambda_literal",
    "when_expression",
    "when_subject",
    "class_parameters",
    "context_parameters",
    "function_value_parameters",
    "function_type_parameters",
    "value_arguments",
    "type_parameters",
    "type_arguments",
    "collection_literal",
    "multi_variable_declaration",
    "parenthesized_expression",
    "parenthesized_type",
    "index_expression",
];

/// Continuable expressions: a line inside a nested chain of these indents
/// one level from the outermost expression's line, not once per operator.
const EXPR_CHAINS: &[&str] = &[
    "binary_expression",
    "in_expression",
    "is_expression",
    "as_expression",
    "range_expression",
    "infix_expression",
];

/// Declarations and clauses whose body or right-hand side continues one
/// level in on a new line.
const CONTINUATIONS: &[&str] = &[
    "function_declaration",
    "property_declaration",
    "property_delegate",
    "explicit_delegation",
    "type_alias",
    "assignment",
    "return_expression",
    "throw_expression",
    "value_argument",
    "class_parameter",
    "parameter",
    "variable_declaration",
    "secondary_constructor",
    "constructor_invocation",
    "constructor_delegation_call",
    "callable_reference",
    "for_statement",
    "while_statement",
    "do_while_statement",
    "if_expression",
    "catch_block",
    "finally_block",
    "getter",
    "setter",
    "package_header",
    "import",
    "file_annotation",
    "annotation",
];

pub(crate) static TABLE: Table = Table {
    transparent: &[],
    keep: &[
        "string_literal",
        "multiline_string_literal",
        "block_comment",
        "character_literal",
    ],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        // Top-level declarations and script statements.
        rule(parent_is(&["source_file"]), Column0, Lvl(0)),
        rule(
            NPGp(None, Some(&["ERROR"]), Some(&["source_file"])),
            Column0,
            Lvl(0),
        ),
        // Closing braces of owned bodies align with their owner's line.
        rule(
            and(&[node_is(&["}"]), parent_is(BODIES)]),
            Fn(body_anchor),
            Lvl(0),
        ),
        // Other closing delimiters align with their parent's opening line.
        rule(node_is(&[")", "]", "}"]), ParentBol, Lvl(0)),
        rule(
            and(&[
                node_is(&[">"]),
                parent_is(&["type_parameters", "type_arguments"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        // A body's opening `{` on a line of its own aligns with its owner.
        rule(
            and(&[
                node_is(&["block", "class_body", "enum_class_body", "function_body"]),
                Pred(starts_with_brace),
            ]),
            ParentBol,
            Lvl(0),
        ),
        // Clauses that continue a statement at the same level.
        rule(
            and(&[node_is(&["else"]), parent_is(&["if_expression"])]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[
                node_is(&["catch_block", "finally_block"]),
                parent_is(&["try_expression"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["while"]), parent_is(&["do_while_statement"])]),
            ParentBol,
            Lvl(0),
        ),
        // A comment between a clause and the next one (`}\n// c\nelse`, a
        // `when` arm's body and the next arm) belongs to the next one,
        // though the parser puts it at the end of the first.
        rule(
            and(&[node_is(COMMENTS), Pred(before_next_clause)]),
            ParentBol,
            Lvl(0),
        ),
        // The line after a `for (...)` or `while (...)` still to be given
        // its body.
        rule(Pred(after_bodiless_loop), Fn(prev_sibling_bol), Lvl(1)),
        // A declaration header or annotated expression lines up with the
        // modifiers / annotations on the lines above it.
        rule(Pred(after_modifiers), ParentBol, Lvl(0)),
        // Multiple modifiers or annotations on consecutive lines align.
        rule(
            parent_is(&[
                "modifiers",
                "parameter_modifiers",
                "type_modifiers",
                "type_parameter_modifiers",
            ]),
            ParentBol,
            Lvl(0),
        ),
        // A primary constructor on a line of its own, usually for its
        // annotations or `actual`, lines up with the class.
        rule(node_is(&["primary_constructor"]), ParentBol, Lvl(0)),
        // Class / object supertypes (`: Base,\n    Iface`), whether the
        // first supertype is on the `:` line or the next line.
        rule(node_is(&["delegation_specifiers"]), ParentBol, Lvl(1)),
        rule(
            parent_is(&["delegation_specifiers"]),
            GrandParentBol,
            Lvl(1),
        ),
        // `where` type constraints: `where` indents one level from the
        // declaration; subsequent constraints align with the first if it
        // started on the `where` line, otherwise indent one level.
        rule(node_is(&["type_constraints"]), ParentBol, Lvl(1)),
        rule(parent_is(&["type_constraints"]), Fn(where_anchor), Lvl(0)),
        // `when` entries: multiple conditions before `->` align with the
        // entry; a body on a new line after `->` indents one level.
        rule(
            and(&[parent_is(&["when_entry"]), Pred(after_arrow)]),
            ParentBol,
            Lvl(1),
        ),
        rule(parent_is(&["when_entry"]), ParentBol, Lvl(0)),
        // Fluent call chains (`.`, `?.`, `::`) indent one level from the
        // chain's head (non-compounding, because navigation_expression is
        // left-recursive).
        rule(parent_is(&["navigation_expression"]), ParentBol, Lvl(1)),
        // Owned bodies (`block`, `class_body`, `enum_class_body`).
        rule(parent_is(BODIES), Fn(body_anchor), Lvl(1)),
        // Bracketed containers (`lambda_literal`, `when_expression`, lists).
        rule(parent_is(CONTAINERS), ParentBol, Lvl(1)),
        // Multiline binary / elvis / range / infix / type-check chains.
        rule(parent_is(EXPR_CHAINS), Fn(outer_expr_anchor), Lvl(0)),
        // Chained trailing lambdas or calls on a new line.
        rule(
            parent_is(&["call_expression", "annotated_lambda"]),
            ParentBol,
            Lvl(1),
        ),
        // An expression body after `=`, which can follow a `where` clause.
        rule(parent_is(&["function_body"]), GrandParentBol, Lvl(1)),
        // Declarations, property accessors, assignments, control flow.
        rule(parent_is(CONTINUATIONS), ParentBol, Lvl(1)),
        rule(Always, ParentBol, Lvl(1)),
    ],
};

/// Whether a comment ends its parent's clause: it follows a `when` arm's
/// body, or comes before the `else` of an `if` or the `catch` or
/// `finally` of a `try`.
fn before_next_clause(s: &Site, _: &Cx) -> bool {
    let Some(node) = s.node else {
        return false;
    };
    match s.parent.kind() {
        "when_entry" => {
            let Some(arrow) = children(s.parent).find(|c| !c.is_named() && c.kind() == "->") else {
                return false;
            };
            children(s.parent).any(|c| {
                c.is_named()
                    && !c.is_extra()
                    && c.start_byte() >= arrow.end_byte()
                    && c.end_byte() <= node.start_byte()
            })
        }
        "if_expression" | "try_expression" => {
            let mut next = node.next_sibling();
            while let Some(n) = next
                && n.is_extra()
            {
                next = n.next_sibling();
            }
            next.is_some_and(|n| matches!(n.kind(), "else" | "catch_block" | "finally_block"))
        }
        _ => false,
    }
}

/// Whether the line follows a `for (...)` or `while (...)` that ends its
/// line with no body (not `while (busy());`), where the parser puts a
/// missing node.
fn after_bodiless_loop(s: &Site, cx: &Cx) -> bool {
    s.prev_sibling().is_some_and(|p| {
        if !matches!(p.kind(), "for_statement" | "while_statement")
            || children(p)
                .next_back()
                .is_none_or(|last| !last.is_missing())
        {
            return false;
        }
        let end = cx.text.line_end(cx.text.line_of(p.end_byte()));
        let rest = cx.text.slice_string(p.end_byte()..end);
        let rest = rest.trim();
        rest.is_empty() || rest.starts_with("//")
    })
}

fn prev_sibling_bol(s: &Site, cx: &Cx) -> Option<usize> {
    Some(cx.bol_column(s.prev_sibling()?.start_byte()))
}

/// Whether the node at the start of the line begins with `{`.
fn starts_with_brace(s: &Site, cx: &Cx) -> bool {
    s.node
        .is_some_and(|n| cx.text.byte_at(n.start_byte()) == Some(b'{'))
}

/// Whether the previous named sibling is a modifier or annotation list
/// (so a declaration keyword or expression on the next line aligns with it).
fn after_modifiers(s: &Site, _: &Cx) -> bool {
    if matches!(
        s.parent.kind(),
        "function_value_parameters" | "class_parameters" | "when_subject"
    ) {
        return false;
    }
    // Not the variable of `for (@A x in xs)`.
    if s.parent.kind() == "for_statement"
        && s.node.is_none_or(|n| !matches!(n.kind(), "for" | "label"))
    {
        return false;
    }
    s.prev_sibling().is_some_and(|p| {
        matches!(
            p.kind(),
            "modifiers" | "annotation" | "label" | "type_modifiers" | "parameter_modifiers"
        )
    })
}

/// Whether the current site in a `when_entry` comes after its `->` token.
fn after_arrow(s: &Site, _: &Cx) -> bool {
    children(s.parent)
        .find(|c| !c.is_named() && c.kind() == "->")
        .is_some_and(|arrow| arrow.end_byte() <= s.pos)
}

/// The `else` token immediately before `block` inside an `if_expression`,
/// if `block` is the `else` branch.
fn prev_else<'a>(block: Node<'a>) -> Option<Node<'a>> {
    let mut prev = block.prev_sibling();
    while let Some(p) = prev {
        if !p.is_extra() {
            return (!p.is_named() && p.kind() == "else").then_some(p);
        }
        prev = p.prev_sibling();
    }
    None
}

/// The line column of the construct owning a `block`, `class_body`, or
/// `enum_class_body`.
fn body_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let body = s.parent;
    let col = match body.kind() {
        "class_body" | "enum_class_body" => body
            .parent()
            .filter(|p| {
                matches!(
                    p.kind(),
                    "class_declaration"
                        | "object_declaration"
                        | "companion_object"
                        | "object_literal"
                        | "enum_entry"
                )
            })
            .map_or_else(
                || cx.bol_column(body.start_byte()),
                |p| cx.bol_column(p.start_byte()),
            ),
        "block" => match body.parent() {
            Some(p) if p.kind() == "function_body" => p.parent().map_or_else(
                || cx.bol_column(p.start_byte()),
                |gp| cx.bol_column(gp.start_byte()),
            ),
            Some(p) if p.kind() == "if_expression" => match prev_else(body) {
                Some(el) => cx.bol_column(el.start_byte()),
                None => cx.bol_column(p.start_byte()),
            },
            Some(p)
                if matches!(
                    p.kind(),
                    "for_statement"
                        | "while_statement"
                        | "do_while_statement"
                        | "try_expression"
                        | "catch_block"
                        | "finally_block"
                        | "anonymous_initializer"
                        | "secondary_constructor"
                        | "when_entry"
                ) =>
            {
                cx.bol_column(p.start_byte())
            }
            _ => cx.bol_column(body.start_byte()),
        },
        _ => cx.bol_column(body.start_byte()),
    };
    Some(col)
}

/// Anchor for a `type_constraint` inside `where ...`: if the first
/// constraint starts on the same line as `where`, align under it; else
/// indent one level from `where`.
fn where_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let where_line = cx.text.line_of(s.parent.start_byte());
    if let Some(first) = children(s.parent).find(|c| c.kind() == "type_constraint")
        && cx.text.line_of(first.start_byte()) == where_line
        && s.node.is_none_or(|n| n.id() != first.id())
    {
        return Some(cx.column(first.start_byte()));
    }
    Some(cx.bol_column(s.parent.start_byte()) + cx.opts.offset)
}

/// The column for a line continuing a binary / elvis / range / infix /
/// type-check chain. Walks to the outermost contiguous chain node so
/// mixed-precedence continuations (`a ||\n    b &&\n    c`) indent once.
/// A chain that starts its own line inside a condition's or an
/// expression's parentheses (`if (\n    a ||\n    b\n)`) keeps its
/// operands aligned, as `ktlint` does; anywhere else, after `=` or in an
/// argument, the operands after the first indent one level.
fn outer_expr_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let mut top = s.parent;
    while let Some(p) = top.parent() {
        if EXPR_CHAINS.contains(&p.kind()) {
            top = p;
        } else {
            break;
        }
    }
    let in_parens = top.parent().is_some_and(|p| {
        matches!(
            p.kind(),
            "if_expression"
                | "while_statement"
                | "do_while_statement"
                | "when_subject"
                | "parenthesized_expression"
        ) && cx.text.line_of(top.start_byte()) > cx.text.line_of(p.start_byte())
    });
    let base = cx.bol_column(top.start_byte());
    Some(if in_parens {
        base
    } else {
        base + cx.opts.offset
    })
}
