//! C#, as the oracle Emacs's csharp-ts-mode indents it: its rules in its
//! order, each from the line its parent starts on, the same column or a
//! level in. What a namespace's, a class's or a method's braces hold is
//! a level in, and so are the arguments of a call on lines of their
//! own, what follows `=`, and a member access continued on a new line;
//! what an object's or a collection's initializer holds, too, though its
//! braces line up with the `new`.
//!
//! The mode has no rule for everything, and a line none of them reaches
//! is left as it is, point too: a parameter after the first on a line
//! of its own, the braces of a `foreach`'s block, of a `catch`'s and of
//! a `finally`'s (what they hold is a level in from wherever the brace
//! is), a line in a `foreach`'s or a `catch`'s parentheses, and the
//! lines of a verbatim or a raw string. The preprocessor's lines are
//! indented as the code around them is.
//!
//! csharp-ts-mode matches node kinds with unanchored regexps, so
//! `"argument_list"` is a type's too and `"array"` every kind with those
//! letters in its name: the rules below look for the same text. The
//! mode has more, for kinds this grammar doesn't have, which reach
//! nothing and aren't here.

use tree_sitter::Node;

use super::java::{after_first_star, looking_at_star, prev_adaptive_prefix};
use super::rules::Site;
use super::{Cx, Indentation, generic};

/// When a rule applies: by the text in the parent's kind, in the node's,
/// or in both.
#[derive(Clone, Copy)]
enum When {
    Parent(&'static str),
    Node(&'static str),
    Both(&'static str, &'static str),
}

use When::*;

/// The rules, each with the levels it adds to the indentation of the
/// line its parent starts on. The comment rules and the one for a
/// binary expression, which lines up with it, come in between
/// ([`column`]).
const BEFORE_COMMENTS: &[(When, usize)] = &[
    (Parent("compilation_unit"), 0),
    (Node("}"), 0),
    (Node(")"), 0),
    (Node("]"), 0),
];

const AFTER_COMMENTS: &[(When, usize)] = &[
    (Parent("namespace_declaration"), 0),
    (Parent("class_declaration"), 0),
    (Parent("constructor_declaration"), 0),
    (Parent("array_creation_expression"), 0),
    (Both("{", "initializer_expression"), 0),
    (Parent("initializer_expression"), 1),
    (Both("{", "anonymous_object_creation_expression"), 0),
    (Parent("anonymous_object_creation_expression"), 1),
    (Both("{", "object_creation_expression"), 0),
    (Parent("object_creation_expression"), 0),
    (Parent("member_access_expression"), 1),
    (Parent("method_declaration"), 0),
    (Parent("enum_declaration"), 0),
    (Parent("operator_declaration"), 0),
    (Parent("field_declaration"), 0),
    (Parent("struct_declaration"), 0),
    (Parent("declaration_list"), 1),
    (Parent("argument_list"), 1),
    (Parent("interpolation"), 1),
];

const AFTER_BINARY: &[(When, usize)] = &[
    (Parent("block"), 1),
    (Parent("local_function_statement"), 0),
    (Both("block", "if_statement"), 0),
    (Both("else", "if_statement"), 0),
    (Parent("if_statement"), 1),
    (Parent("for_statement"), 0),
    (Parent("while_statement"), 0),
    (Both("{", "switch_expression"), 0),
    (Parent("switch_statement"), 0),
    (Parent("switch_body"), 1),
    (Parent("switch_section"), 1),
    (Parent("switch_expression"), 1),
    (Parent("do_statement"), 0),
    (Parent("conditional_expression"), 1),
    (Parent("variable_declarator"), 1),
    (Parent("array"), 1),
    (Parent("parenthesized_expression"), 1),
    (Parent("using_statement"), 0),
    (Parent("lambda_expression"), 0),
    (Parent("try_statement"), 0),
    (Parent("catch_filter_clause"), 0),
    (Parent("preproc_if"), 0),
    (Parent("preproc_region"), 0),
];

pub(crate) fn indent(cx: &Cx) -> Indentation {
    // If the parser has left a malformed declaration for a top-level
    // comment, its unclosed braces don't indent the line after it.
    if cx.blank
        && cx.root.has_error()
        && cx
            .root
            .named_child(cx.root.named_child_count().saturating_sub(1) as u32)
            .is_some_and(|last| last.kind() == "comment" && last.end_byte() <= cx.start)
    {
        return Indentation::Keep;
    }
    if let Some(col) = generic::recover(cx, false) {
        return Indentation::Column(col);
    }
    let site = Site::new(cx, &[]);
    // With no rule, the line stays as it is, and so does point.
    match column(&site, cx) {
        Some(col) => Indentation::Column(col),
        None => Indentation::Keep,
    }
}

/// Whether `node`'s kind has `text` in its name.
fn has(node: Node, text: &str) -> bool {
    node.kind().contains(text)
}

fn applies(when: When, s: &Site) -> bool {
    let node = |text: &str| s.node.is_some_and(|n| has(n, text));
    match when {
        Parent(p) => has(s.parent, p),
        Node(n) => node(n),
        Both(n, p) => node(n) && has(s.parent, p),
    }
}

/// The column the first rule that applies in `rules` gives.
fn first(rules: &[(When, usize)], s: &Site, cx: &Cx) -> Option<usize> {
    let &(_, levels) = rules.iter().find(|(when, _)| applies(*when, s))?;
    Some(cx.bol_column(s.parent.start_byte()) + levels * cx.opts.offset)
}

fn column(s: &Site, cx: &Cx) -> Option<usize> {
    if let Some(col) = first(BEFORE_COMMENTS, s, cx) {
        return Some(col);
    }
    // A comment's later lines: a `*` under the first star, and any other
    // after the prefix of the line before.
    if has(s.parent, "comment") {
        if looking_at_star(s, cx) {
            return after_first_star(s, cx).map(|col| col.saturating_sub(1));
        }
        return prev_adaptive_prefix(s, cx);
    }
    if let Some(col) = first(AFTER_COMMENTS, s, cx) {
        return Some(col);
    }
    // What continues an operator's expression lines up with it.
    if has(s.parent, "binary_expression") {
        return Some(cx.column(s.parent.start_byte()));
    }
    first(AFTER_BINARY, s, cx)
}
