//! Scala 2 and Scala 3, in 2-space style covering both braced blocks and
//! Scala 3 significant-indentation syntax (`:`, `then`, `do`, `yield`, `match`,
//! `end`).

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, children, generic, rules};

const COMMENTS: &[&str] = &["comment", "block_comment"];

/// Braced and indentation-delimited bodies whose members and closing `}`
/// anchor to their owning construct rather than the `{` or `:` line.
const BODIES: &[&str] = &[
    "template_body",
    "enum_body",
    "with_template_body",
    "block",
    "indented_block",
    "case_block",
    "indented_cases",
];

/// Declarations that may carry leading `@annotation` or modifier lines above
/// their header keyword.
const DECL_PARENTS: &[&str] = &[
    "class_definition",
    "trait_definition",
    "object_definition",
    "enum_definition",
    "package_object",
    "function_definition",
    "function_declaration",
    "val_definition",
    "val_declaration",
    "var_definition",
    "var_declaration",
    "type_definition",
    "given_definition",
    "extension_definition",
    "full_enum_case",
    "simple_enum_case",
    "class_parameter",
    "parameter",
];

/// Bracketed lists and XML elements whose children indent one level.
const CONTAINERS: &[&str] = &[
    "arguments",
    "parameters",
    "class_parameters",
    "type_parameters",
    "type_arguments",
    "tuple_expression",
    "tuple_pattern",
    "tuple_type",
    "parenthesized_expression",
    "enumerators",
    "bindings",
    "namespace_selectors",
    "refinement",
    "structural_type",
    "xml_element",
    "splice_expression",
    "quote_expression",
    "case_class_pattern",
    "named_tuple_pattern",
    "named_tuple_type",
    "parameter_types",
    "early_defs",
];

/// Expressions and definitions whose wrapped continuation or single-expression
/// body indents one level.
const CONTINUATIONS: &[&str] = &[
    "val_definition",
    "val_declaration",
    "var_definition",
    "var_declaration",
    "function_definition",
    "function_declaration",
    "type_definition",
    "given_definition",
    "extension_definition",
    "class_definition",
    "trait_definition",
    "object_definition",
    "enum_definition",
    "assignment_expression",
    "ascription_expression",
    "return_expression",
    "throw_expression",
    "if_expression",
    "for_expression",
    "while_expression",
    "do_while_expression",
    "try_expression",
    "catch_clause",
    "finally_clause",
    "lambda_expression",
    "match_expression",
    "match_type",
    "extends_clause",
    "derives_clause",
    "uses_clause",
    "call_expression",
    "colon_argument",
    "case_clause",
    "type_case_clause",
    "enumerator",
    "import_declaration",
    "export_declaration",
    "instance_expression",
    "full_enum_case",
    "simple_enum_case",
    "enum_case_definitions",
];

/// Infix expressions, types, and patterns.
const INFIX: &[&str] = &["infix_expression", "infix_type", "infix_pattern"];

pub(crate) static TABLE: Table = Table {
    transparent: &["enumerators"],
    keep: &["string", "interpolated_string", "block_comment"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        // Top-level definitions and directives.
        rule(parent_is(&["compilation_unit"]), Column0, Lvl(0)),
        rule(
            NPGp(None, Some(&["ERROR"]), Some(&["compilation_unit"])),
            Column0,
            Lvl(0),
        ),
        // Trailing comments attached to the end of a Scala 3 `indented_block`
        // or `indented_cases` before the scanner emits `_outdent` belong to
        // the enclosing block/template, not the finished inner block.
        rule(
            and(&[node_is(COMMENTS), Pred(trailing_indented_comment)]),
            Fn(enclosing_after_indented),
            Lvl(0),
        ),
        // A comment at the end of a `case_clause`, directly before the next
        // `case_clause`, aligns with `case`.
        rule(
            and(&[node_is(COMMENTS), Pred(before_next_case)]),
            ParentBol,
            Lvl(0),
        ),
        // Scala 3 `end <marker>` aligns with the construct it closes.
        rule(node_is(&["end_marker"]), Fn(end_marker_anchor), Lvl(0)),
        // Closing braces of owned bodies align with their owner.
        rule(
            and(&[node_is(&["}"]), parent_is(BODIES)]),
            Fn(body_anchor),
            Lvl(0),
        ),
        // Closing XML tag `</name>` aligns with its opening `<name>`.
        rule(
            and(&[node_is(&["</"]), parent_is(&["xml_element"])]),
            ParentBol,
            Lvl(0),
        ),
        // Closing `)` / `]` / `}` aligns with its parent's effective base.
        rule(node_is(&[")", "]", "}"]), Fn(close_delim_anchor), Lvl(0)),
        // Opening `{` of a body on its own line aligns with its owner.
        rule(
            and(&[node_is(BODIES), Pred(starts_with_brace)]),
            Fn(owner_bol),
            Lvl(0),
        ),
        // Control-flow continuations on lines of their own.
        rule(
            and(&[node_is(&["else", "then"]), parent_is(&["if_expression"])]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[
                node_is(&["catch_clause", "finally_clause"]),
                parent_is(&["try_expression"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["while"]), parent_is(&["do_while_expression"])]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[
                node_is(&["yield", "do"]),
                parent_is(&["for_expression", "while_expression"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        // `extends` / `derives` / `uses` clauses wrap +4 from their definition,
        // and `with` inside `extends_clause` aligns at +4 when `extends` was
        // inline (`class A extends B\n    with C`).
        rule(
            node_is(&["extends_clause", "derives_clause", "uses_clause"]),
            ParentBol,
            Lvl(2),
        ),
        rule(
            and(&[node_is(&["with"]), parent_is(&["extends_clause"])]),
            Fn(extends_with_col),
            Lvl(0),
        ),
        // `if` guard in a `case_clause` wraps +4 from `case`.
        rule(
            and(&[node_is(&["guard"]), parent_is(&["case_clause"])]),
            ParentBol,
            Lvl(2),
        ),
        // Stacked `@annotation` / modifiers above a declaration align.
        rule(Pred(after_annotation_or_mod), ParentBol, Lvl(0)),
        // First line of an `indented_block` / `indented_cases` inside a
        // `colon_argument` or `template_body` anchors to its owning construct
        // so `x:\n  body` and `class A\n    extends B:\n  def f` indent +2.
        rule(
            node_is(&["template_body", "enum_body", "with_template_body"]),
            Fn(owner_bol),
            Lvl(1),
        ),
        rule(
            and(&[node_is(&["indented_block"]), parent_is(&["colon_argument"])]),
            Fn(colon_arg_anchor),
            Lvl(1),
        ),
        // A misindented `.member` line can cause Scala's scanner to emit an
        // automatic semicolon before `.`, producing an `ERROR` node. Recover
        // by chaining from the preceding non-blank line.
        rule(
            and(&[node_is(&["ERROR"]), Pred(starts_with_dot)]),
            Fn(dot_recovery_col),
            Lvl(0),
        ),
        // Members of owned bodies indent +2 from their owner.
        rule(parent_is(BODIES), Fn(body_anchor), Lvl(1)),
        // Chained `.member` accesses indent +2 from the chain's effective base.
        rule(
            and(&[node_is(&["."]), parent_is(&["field_expression"])]),
            Fn(field_chain_anchor),
            Lvl(1),
        ),
        // Infix expressions: align when standalone, else indent +2 from the
        // outermost infix expression's effective base.
        rule(parent_is(INFIX), Fn(infix_anchor), Lvl(0)),
        // Bracketed lists, arguments, parameters, and XML elements.
        rule(parent_is(CONTAINERS), Fn(container_anchor), Lvl(1)),
        // Wrapped definitions, assignments, control flow, and `case_clause` bodies.
        rule(parent_is(CONTINUATIONS), Fn(continuation_anchor), Lvl(1)),
        // Comments and blank lines inside other parents continue one level in.
        rule(
            Or(&[node_is(COMMENTS), Pred(after_comment)]),
            ParentBol,
            Lvl(1),
        ),
        rule(NoNode, ParentBol, Lvl(1)),
    ],
};

/// Indent `cx` according to Scala rules, handling ScalaDoc `/**` alignment,
/// open Scala 3 indentation tokens, and brackets on blank lines while typing.
pub(crate) fn indent(cx: &Cx) -> Indentation {
    if let Some(i) = scaladoc_indent(cx) {
        return i;
    }
    if let Some(i) = rules::keep(cx, &TABLE) {
        return i;
    }
    if cx.blank
        && let Some(t) = generic::last_token_before(cx, cx.root, cx.start)
        && matches!(
            t.kind(),
            ":" | "=>"
                | "="
                | "then"
                | "else"
                | "match"
                | "do"
                | "yield"
                | "try"
                | "catch"
                | "finally"
                | "for"
                | "{"
                | "["
                | "("
        )
    {
        return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
    }
    if let Some(col) = generic::recover(cx, false) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

fn starts_with_brace(s: &Site, cx: &Cx) -> bool {
    s.node
        .is_some_and(|n| cx.text.byte_at(n.start_byte()) == Some(b'{'))
}

/// Effective base column of a node that may have started inline on the same
/// line as an enclosing `case ... =>`, `try`, or `extends` clause.
///
/// In `case Some(p) => pred(p) match {`, `pred(p) match {` sits after `=>`
/// on `case`'s line, so its logical indentation level is one step past `case`.
/// Similarly, `try foo(\n  a\n)` starts inline after `try`, and
/// `) extends Foo(\n  a\n)` starts inline after `extends` (+4).
fn inline_base(node: Node, cx: &Cx) -> usize {
    let line = cx.text.line_of(node.start_byte());
    let mut base = cx.bol_column(node.start_byte());
    let mut cur = node;
    while let Some(p) = cur.parent() {
        if cx.text.line_of(p.start_byte()) != line {
            // If `cur` started on a later line than `p` (e.g. `) extends Foo(`
            // where `)` is on the `extends` line while `class_definition` began
            // earlier), check if `extends_clause` itself started on `line`.
            if p.kind() == "extends_clause" && cx.text.line_of(p.start_byte()) == line {
                return base + cx.opts.offset * 2;
            }
            break;
        }
        match p.kind() {
            "case_clause" | "try_expression" | "catch_clause" | "finally_clause" => {
                // Only add the inline offset when `cur` is the body after the
                // header keyword/`=>`, not the `case` pattern itself.
                if p.kind() == "case_clause" {
                    let arrow = children(p).find(|c| !c.is_named() && c.kind() == "=>");
                    if arrow.is_some_and(|a| cur.start_byte() >= a.end_byte()) {
                        base += cx.opts.offset;
                    }
                } else if cur.start_byte() > p.start_byte() {
                    base += cx.opts.offset;
                }
            }
            // `class Foo(...) extends Bar(\n  ...\n)` or `) extends Bar(`, and
            // inline `case x if (y match {`.
            "guard" | "extends_clause"
                if cur.start_byte() > p.start_byte() && !cx.standalone(p) =>
            {
                base += cx.opts.offset * 2;
            }
            _ => {}
        }
        cur = p;
    }
    base
}

/// Anchor column for a body (`template_body`, `block`, `indented_block`,
/// `case_block`, `indented_cases`, `enum_body`).
fn body_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    Some(body_owner_bol(s.parent, cx))
}

fn owner_bol(s: &Site, cx: &Cx) -> Option<usize> {
    Some(body_owner_bol(s.node?, cx))
}

fn body_owner_bol(body: Node, cx: &Cx) -> usize {
    if let Some(p) = body.parent() {
        match p.kind() {
            "class_definition"
            | "trait_definition"
            | "object_definition"
            | "enum_definition"
            | "package_object"
            | "given_definition"
            | "extension_definition"
            | "function_definition"
            | "val_definition"
            | "var_definition"
            | "if_expression"
            | "for_expression"
            | "while_expression"
            | "do_while_expression"
            | "try_expression"
            | "catch_clause"
            | "finally_clause"
            | "match_expression"
            | "case_clause"
            | "lambda_expression"
            | "with_template_body"
            | "instance_expression" => {
                return inline_base(p, cx);
            }
            "colon_argument" => {
                if let Some(gp) = p.parent() {
                    return inline_base(gp, cx);
                }
            }
            "call_expression" => {
                // In a chained call (`xs\n  .flatMap {\n    ...\n  }`), the
                // block belongs to the `.flatMap {` line, not `xs`'s line.
                if cx.text.line_of(body.start_byte()) > cx.text.line_of(p.start_byte()) {
                    return inline_base(body, cx);
                }
                // Trailing block argument on the same line: `foo(a) { ... }` or
                // `try retry() { ... }`.
                return inline_base(p, cx);
            }
            _ => {}
        }
    }
    inline_base(body, cx)
}

fn colon_arg_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let target = s.parent.parent().unwrap_or(s.parent);
    Some(inline_base(target, cx))
}

fn close_delim_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    if s.parent.kind() == "arguments"
        && let Some(p) = s.parent.parent()
        && p.kind() == "extends_clause"
        && !cx.standalone(p)
        && cx.text.line_of(s.parent.start_byte()) == cx.text.line_of(p.start_byte())
    {
        return Some(cx.bol_column(p.start_byte()) + cx.opts.offset * 2);
    }
    Some(cx.bol_column(s.parent.start_byte()))
}

fn end_marker_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    // `end_marker` is attached to the construct it closes or to its body.
    if BODIES.contains(&s.parent.kind()) {
        Some(body_owner_bol(s.parent, cx))
    } else {
        Some(cx.bol_column(s.parent.start_byte()))
    }
}

/// Whether `s.node` is a comment sitting at the very end of an `indented_block`
/// or `indented_cases` (with only other comments after it inside that block),
/// where the Scala 3 scanner attached it before emitting `_outdent`.
fn trailing_indented_comment(s: &Site, cx: &Cx) -> bool {
    let Some(node) = s.node else {
        return false;
    };
    if !matches!(s.parent.kind(), "indented_block" | "indented_cases") {
        return false;
    }
    let mut next = node.next_sibling();
    while let Some(n) = next {
        if !COMMENTS.contains(&n.kind()) {
            return false;
        }
        next = n.next_sibling();
    }
    // Check that something follows this indented block's owner in an outer
    // container (so the comment introduces that next item, not the block's end).
    let Some(owner) = s.parent.parent() else {
        return false;
    };
    let owner_col = cx.bol_column(owner.start_byte());
    let mut after = owner.next_named_sibling();
    while let Some(n) = after
        && COMMENTS.contains(&n.kind())
    {
        after = n.next_named_sibling();
    }
    if after.is_some() {
        return true;
    }
    // Also check if an ancestor block/template has a following sibling whose
    // column is <= owner_col (e.g. `val` in `indented_block` inside `def`).
    let mut up = owner;
    while let Some(p) = up.parent() {
        if let Some(sib) = p.next_named_sibling()
            && !COMMENTS.contains(&sib.kind())
            && cx.bol_column(sib.start_byte()) <= owner_col
        {
            return true;
        }
        if matches!(p.kind(), "template_body" | "block" | "compilation_unit") {
            break;
        }
        up = p;
    }
    false
}

/// Column for a trailing comment rescued from the end of an `indented_block`:
/// align with the owner of the finished `indented_block` (which is the member
/// column of the enclosing `template_body` / `block` / `indented_block`).
fn enclosing_after_indented(s: &Site, cx: &Cx) -> Option<usize> {
    let mut cur = s.parent;
    while matches!(cur.kind(), "indented_block" | "indented_cases") {
        let owner = cur.parent()?;
        // If this comment precedes a sibling right after `owner`, align with `owner`.
        let mut after = owner.next_named_sibling();
        while let Some(n) = after
            && COMMENTS.contains(&n.kind())
        {
            after = n.next_named_sibling();
        }
        if after.is_some() {
            return Some(cx.bol_column(owner.start_byte()));
        }
        if let Some(gp) = owner.parent()
            && matches!(gp.kind(), "indented_block" | "indented_cases")
        {
            cur = gp;
        } else {
            return Some(cx.bol_column(owner.start_byte()));
        }
    }
    Some(cx.bol_column(cur.start_byte()))
}

/// Whether `s.node` follows leading `@annotation` or `modifiers` lines inside
/// a declaration.
fn after_annotation_or_mod(s: &Site, _: &Cx) -> bool {
    if !DECL_PARENTS.contains(&s.parent.kind()) {
        return false;
    }
    let Some(node) = s.node else {
        return false;
    };
    if matches!(node.kind(), "annotation" | "modifiers") {
        return true;
    }
    let mut prev = node.prev_sibling();
    while let Some(p) = prev {
        if COMMENTS.contains(&p.kind()) {
            prev = p.prev_sibling();
            continue;
        }
        return matches!(p.kind(), "annotation" | "modifiers");
    }
    false
}

/// Walk up a chained `.member` / call expression to find its effective base.
fn field_chain_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let mut top = s.parent;
    while let Some(p) = top.parent() {
        if matches!(
            p.kind(),
            "field_expression" | "call_expression" | "generic_function" | "postfix_expression"
        ) {
            top = p;
        } else {
            break;
        }
    }
    Some(inline_base(top, cx))
}

/// Continuation of an `infix_expression` / `infix_type` / `infix_pattern`.
/// Like `scalafmt`'s default (`indentOperator.exclude = "^(&&|\\|\\|)$"`),
/// standalone `&&` / `||` chains align their operands, while other infix
/// chains indent one level.
fn infix_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let mut top = s.parent;
    while let Some(p) = top.parent() {
        if INFIX.contains(&p.kind()) {
            top = p;
        } else {
            break;
        }
    }
    let base = cx.bol_column(top.start_byte());
    if cx.standalone(top) && is_logical_infix(s.parent, cx) {
        Some(base)
    } else {
        Some(base + cx.opts.offset)
    }
}

fn is_logical_infix(node: Node, cx: &Cx) -> bool {
    node.child_by_field_name("operator").is_some_and(|op| {
        let txt = cx.text.slice_string(op.byte_range());
        txt == "&&" || txt == "||"
    })
}

fn extends_with_col(s: &Site, cx: &Cx) -> Option<usize> {
    let base = cx.bol_column(s.parent.start_byte());
    if cx.standalone(s.parent) {
        Some(base)
    } else {
        Some(base + cx.opts.offset * 2)
    }
}

/// Whether a comment sits at the end of a `case_clause` right before the next
/// `case_clause`.
fn before_next_case(s: &Site, _: &Cx) -> bool {
    let Some(node) = s.node else {
        return false;
    };
    if s.parent.kind() != "case_clause" {
        return false;
    }
    let mut next = node.next_sibling();
    while let Some(n) = next {
        if !n.is_extra() {
            return false;
        }
        next = n.next_sibling();
    }
    let mut next_case = s.parent.next_named_sibling();
    while let Some(n) = next_case
        && n.is_extra()
    {
        next_case = n.next_named_sibling();
    }
    next_case.is_some_and(|n| n.kind() == "case_clause")
}

/// Scala supports both ScalaDoc (`/** text\n  * more\n  */`, `*` at +2) and
/// JavaDoc (`/**\n * text\n */`, `*` at +1) block comments. Follow the star
/// column established on the comment's second line, or default to +2 when
/// line 1 has text after `/**` and +1 otherwise.
fn scaladoc_indent(cx: &Cx) -> Option<Indentation> {
    let comment = generic::inside(cx, &["block_comment"])?;
    let open_line = cx.text.line_of(comment.start_byte());
    if cx.line <= open_line {
        return None;
    }
    let open_col = cx.column(comment.start_byte());
    if !cx.blank && cx.text.byte_at(cx.bol) != Some(b'*') {
        return Some(Indentation::Keep);
    }
    if cx.line == open_line + 1 {
        let open_end = cx.text.line_end(open_line);
        let head = cx.text.slice_string(comment.start_byte()..open_end);
        if let Some(rest) = head.strip_prefix("/**")
            && !rest.trim().is_empty()
        {
            return Some(Indentation::Column(open_col + 2));
        }
        return Some(Indentation::Column(open_col + 1));
    }
    let second_bol = cx.first_nonblank(open_line + 1);
    if cx.text.byte_at(second_bol) == Some(b'*') {
        let star_col = cx.column(second_bol);
        if star_col == open_col + 2 || star_col == open_col + 1 {
            return Some(Indentation::Column(star_col));
        }
    }
    Some(Indentation::Keep)
}

fn container_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    Some(inline_base(s.parent, cx))
}

fn continuation_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    // `else if` aligns with `if`.
    if s.parent.kind() == "if_expression" && s.node.is_some_and(|n| n.kind() == "if_expression") {
        return Some(
            cx.bol_column(s.parent.start_byte())
                .saturating_sub(cx.opts.offset),
        );
    }
    Some(cx.bol_column(s.parent.start_byte()))
}

fn starts_with_dot(s: &Site, cx: &Cx) -> bool {
    s.node
        .is_some_and(|n| cx.text.byte_at(n.start_byte()) == Some(b'.'))
}

fn dot_recovery_col(_: &Site, cx: &Cx) -> Option<usize> {
    let prev = cx.prev_nonblank_line()?;
    let prev_bol = cx.first_nonblank(prev);
    let col = cx.line_indent(prev);
    if cx.text.byte_at(prev_bol) == Some(b'.') {
        Some(col)
    } else {
        Some(col + cx.opts.offset)
    }
}

fn after_comment(s: &Site, _: &Cx) -> bool {
    s.prev_child().is_some_and(|p| COMMENTS.contains(&p.kind()))
}
