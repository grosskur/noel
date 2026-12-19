//! Dart, in 2-space `dart format` style (2 spaces for blocks and bracketed
//! lists, 4 spaces for wrapped expressions, `=>` bodies, and class clauses).

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, children, generic, rules};

const COMMENTS: &[&str] = &[
    "comment",
    "block_comment",
    "documentation_comment",
    "documentation_block_comment",
];

/// Braced bodies whose members and closing `}` anchor to the owning
/// declaration or control-flow statement rather than the `{` line.
const BODIES: &[&str] = &[
    "block",
    "class_body",
    "enum_body",
    "extension_body",
    "switch_block",
];

/// Declarations that may carry leading `@annotation` lines before their
/// header keywords/signatures.
const DECL_PARENTS: &[&str] = &[
    "class_declaration",
    "mixin_declaration",
    "enum_declaration",
    "extension_declaration",
    "extension_type_declaration",
    "function_declaration",
    "getter_declaration",
    "setter_declaration",
    "method_declaration",
    "member_declaration",
    "declaration",
    "top_level_variable_declaration",
    "local_variable_declaration",
    "local_function_declaration",
    "formal_parameter",
    "field_formal_parameter",
    "super_formal_parameter",
    "enum_entry",
    "type_alias",
    "import_or_export",
    "library_import",
    "library_export",
    "part_directive",
    "part_of_directive",
    "library_name",
];

/// Bracketed lists and containers whose children indent one level (2 spaces).
const CONTAINERS: &[&str] = &[
    "formal_parameter_list",
    "parameter_type_list",
    "arguments",
    "annotation_arguments",
    "type_parameters",
    "type_arguments",
    "list_literal",
    "set_or_map_literal",
    "record_literal",
    "record_type",
    "list_pattern",
    "map_pattern",
    "record_pattern",
    "object_pattern",
    "parenthesized_expression",
    "assertion",
    "switch_expression",
    "switch_statement_default",
    "cascade",
    "record_field",
    "if_element",
    "for_element",
];

/// Binary / infix expressions that wrap by 4 spaces (`Lvl(2)`) when they
/// started mid-line, or align with themselves when standalone.
const BINARY: &[&str] = &[
    "logical_or_expression",
    "logical_and_expression",
    "equality_expression",
    "relational_expression",
    "additive_expression",
    "multiplicative_expression",
    "bitwise_or_expression",
    "bitwise_xor_expression",
    "bitwise_and_expression",
    "shift_expression",
    "if_null_expression",
    "type_test_expression",
    "type_cast_expression",
];

/// Statements and declarations whose wrapped RHS or continuation indents
/// 4 spaces (`Lvl(2)`).
const CONTINUATIONS: &[&str] = &[
    "initialized_variable_declaration",
    "initialized_identifier",
    "static_final_declaration",
    "assignment_expression",
    "pattern_variable_declaration",
    "pattern_assignment",
    "return_statement",
    "yield_statement",
    "yield_each_statement",
    "throw_expression",
    "type_alias",
    "await_expression",
    "conditional_expression",
    "field_initializer",
    "initializer_list_entry",
    "named_argument",
    "map_element",
];

pub(crate) static TABLE: Table = Table {
    transparent: &[
        "optional_formal_parameters",
        "optional_parameter_types",
        "optional_positional_parameter_types",
        "named_parameter_types",
    ],
    keep: &[
        "string_literal",
        "string_literal_single_quotes_multiple",
        "string_literal_double_quotes_multiple",
        "raw_string_literal_single_quotes_multiple",
        "raw_string_literal_double_quotes_multiple",
        "block_comment",
        "documentation_block_comment",
    ],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        // Top-level declarations.
        rule(parent_is(&["source_file"]), Column0, Lvl(0)),
        rule(
            NPGp(None, Some(&["ERROR"]), Some(&["source_file"])),
            Column0,
            Lvl(0),
        ),
        // Closing braces of owned bodies align with their owner.
        rule(
            and(&[node_is(&["}"]), parent_is(BODIES)]),
            Fn(body_anchor),
            Lvl(0),
        ),
        // Other closing delimiters align with their parent's start line.
        rule(node_is(&[")", "]", "}"]), ParentBol, Lvl(0)),
        rule(
            and(&[
                node_is(&[">"]),
                parent_is(&["type_parameters", "type_arguments"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        // Opening `{` of a body on its own line aligns with its owner.
        rule(
            and(&[node_is(BODIES), Pred(starts_with_brace)]),
            Fn(owner_bol),
            Lvl(0),
        ),
        // Control-flow continuations on lines of their own.
        rule(
            and(&[node_is(&["else"]), parent_is(&["if_statement"])]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[
                node_is(&["catch_clause", "finally_clause", "on"]),
                parent_is(&["try_statement"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["while"]), parent_is(&["do_statement"])]),
            ParentBol,
            Lvl(0),
        ),
        // Comments after the last statement of a switch case, right before
        // the next `case` / `default`, align with `case`.
        rule(
            and(&[node_is(COMMENTS), Pred(before_next_case)]),
            ParentBol,
            Lvl(0),
        ),
        // `when` guard in a switch case / expression case wraps +4 from the case.
        rule(
            and(&[
                node_is(&["when"]),
                parent_is(&["switch_statement_case", "switch_expression_case"]),
            ]),
            ParentBol,
            Lvl(2),
        ),
        // `switch_expression_case`: patterns before `=>` (e.g. `A ||\nB =>`)
        // align with the case; the result expression after `=>` indents +2.
        rule(
            parent_is(&["switch_expression_case"]),
            Fn(switch_expr_case_col),
            Lvl(0),
        ),
        // `switch_statement_case`: wrapped patterns before `:` indent +4;
        // body statements after `:` indent +2.
        rule(
            parent_is(&["switch_statement_case"]),
            Fn(switch_stmt_case_col),
            Lvl(0),
        ),
        // Constructor initializer lists: `:` on its own line indents +2 from
        // the constructor; entries after the first align with the first entry.
        rule(node_is(&["initializers"]), Fn(owner_bol), Lvl(1)),
        rule(
            and(&[
                node_is(&["initializer_list_entry"]),
                parent_is(&["initializers"]),
            ]),
            Fn(first_initializer_col),
            Lvl(0),
        ),
        rule(
            parent_is(&["initializers"]),
            Fn(first_initializer_col),
            Lvl(0),
        ),
        // Class / mixin / enum / extension clauses (`extends`, `implements`,
        // `with`, `on`) wrap +4 from their declaration.
        rule(
            node_is(&["superclass", "interfaces", "mixins"]),
            ParentBol,
            Lvl(2),
        ),
        rule(
            and(&[
                node_is(&["on"]),
                parent_is(&["mixin_declaration", "extension_declaration"]),
            ]),
            ParentBol,
            Lvl(2),
        ),
        // `show` / `hide` combinators on imports and exports wrap +4.
        rule(node_is(&["combinator"]), ParentBol, Lvl(2)),
        // Annotations stacked above a declaration align with each other and
        // with the declaration header.
        rule(Pred(after_annotation), ParentBol, Lvl(0)),
        // `=>` arrow function / getter / method bodies wrap +4 from their owner.
        rule(
            parent_is(&["function_body", "function_expression_body"]),
            Fn(arrow_body_anchor),
            Lvl(2),
        ),
        // Members of owned braced bodies indent +2 from their owner.
        rule(parent_is(BODIES), Fn(body_anchor), Lvl(1)),
        // Chained member accesses (`.foo`, `?.foo`) wrap +4 from the chain's
        // base expression.
        rule(
            and(&[
                node_is(&[".", "?."]),
                parent_is(&["member_expression", "null_aware_member_expression"]),
            ]),
            Fn(member_chain_anchor),
            Lvl(2),
        ),
        // Cascade sections (`..foo`, `?..foo`) indent +2 from the cascade base.
        rule(
            and(&[node_is(&["cascade_section"]), parent_is(&["cascade"])]),
            Fn(cascade_anchor),
            Lvl(1),
        ),
        // Single-statement bodies of `if`, `else`, `for`, `while` without `{}`.
        rule(
            parent_is(&["if_statement", "for_statement", "while_statement"]),
            Fn(control_body_anchor),
            Lvl(0),
        ),
        // Binary expressions: +4 from outermost binary expression (or align
        // when the binary expression itself started its line).
        rule(parent_is(BINARY), Fn(binary_anchor), Lvl(0)),
        // Bracketed collections, parameters, arguments, switch cases.
        rule(parent_is(CONTAINERS), ParentBol, Lvl(1)),
        // Wrapped variable initializers, assignments, returns, ternaries (+4).
        rule(parent_is(CONTINUATIONS), ParentBol, Lvl(2)),
        // Comments and blank lines inside other parents continue one level in.
        rule(
            Or(&[node_is(COMMENTS), Pred(after_comment)]),
            ParentBol,
            Lvl(1),
        ),
        rule(NoNode, ParentBol, Lvl(1)),
    ],
};

/// Indent `cx` according to Dart rules, with blank-line opener handling and
/// bracket recovery while typing incomplete code.
pub(crate) fn indent(cx: &Cx) -> Indentation {
    if let Some(i) = rules::keep(cx, &TABLE) {
        return i;
    }
    if cx.blank
        && let Some(t) = generic::last_token_before(cx, cx.root, cx.start)
    {
        match t.kind() {
            "{" | "[" | "(" => {
                return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
            }
            "=>" | "=" => {
                let extra = if t
                    .parent()
                    .is_some_and(|p| p.kind() == "switch_expression_case")
                {
                    cx.opts.offset
                } else {
                    cx.opts.offset * 2
                };
                return Indentation::Column(cx.bol_column(t.start_byte()) + extra);
            }
            ":" if t.parent().is_some_and(|p| {
                matches!(
                    p.kind(),
                    "switch_statement_case" | "switch_statement_default"
                )
            }) =>
            {
                return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
            }
            _ => {}
        }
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

/// Anchor column for a braced body (`block`, `class_body`, `enum_body`,
/// `extension_body`, `switch_block`) by walking to its owning construct.
fn body_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    Some(body_owner_bol(s.parent, cx))
}

/// Anchor column when `s.node` is the body itself (`{` on its own line) or
/// `initializers` on a constructor.
fn owner_bol(s: &Site, cx: &Cx) -> Option<usize> {
    Some(body_owner_bol(s.node?, cx))
}

fn body_owner_bol(body: Node, cx: &Cx) -> usize {
    let mut cur = body;
    while let Some(p) = cur.parent() {
        match p.kind() {
            "function_body" | "function_expression_body" | "method_signature" => {
                cur = p;
            }
            "class_declaration"
            | "mixin_declaration"
            | "enum_declaration"
            | "extension_declaration"
            | "extension_type_declaration"
            | "function_declaration"
            | "getter_declaration"
            | "setter_declaration"
            | "method_declaration"
            | "member_declaration"
            | "declaration"
            | "local_function_declaration"
            | "function_expression"
            | "if_statement"
            | "for_statement"
            | "while_statement"
            | "do_statement"
            | "try_statement"
            | "catch_clause"
            | "finally_clause"
            | "switch_statement" => {
                // `function_expression` inside a `named_argument` or
                // `call_expression` stays anchored to its own start line
                // unless it was pushed onto a new line right after `:` / `=`
                // as a callback argument, where `dart format` anchors the
                // body to the `named_argument` line.
                if p.kind() == "function_expression"
                    && let Some(gp) = p.parent()
                    && gp.kind() == "named_argument"
                    && cx.text.line_of(p.start_byte()) > cx.text.line_of(gp.start_byte())
                {
                    return cx.bol_column(gp.start_byte());
                }
                // `member_declaration` / `declaration` may wrap a method/constructor
                // with annotations on earlier lines.
                if matches!(
                    p.kind(),
                    "method_declaration"
                        | "function_declaration"
                        | "getter_declaration"
                        | "setter_declaration"
                ) && let Some(gp) = p.parent()
                    && matches!(gp.kind(), "member_declaration" | "declaration")
                {
                    return cx.bol_column(gp.start_byte());
                }
                // For an `else { ... }` branch whose `else` is on its own
                // line (or after `}`), `if_statement`'s BOL is the `if` line,
                // which matches `else`'s column.
                return cx.bol_column(p.start_byte());
            }
            _ => break,
        }
    }
    cx.bol_column(body.start_byte())
}

/// Anchor for an arrow body (`=> expr`). If the arrow expression is a
/// `function_expression_body`, anchor to the `function_expression` (or
/// enclosing `named_argument` if standalone on the next line); otherwise
/// walk to the enclosing declaration.
fn arrow_body_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    Some(body_owner_bol(s.parent, cx))
}

/// Align subsequent constructor initializer list entries with the first entry
/// (`: a = 1,\n  b = 2` -> column of `a`).
fn first_initializer_col(s: &Site, cx: &Cx) -> Option<usize> {
    let first = children(s.parent).find(|c| c.kind() == "initializer_list_entry")?;
    if s.node.is_some_and(|n| n.id() == first.id()) {
        // The first entry itself on a line after `:`.
        Some(cx.bol_column(s.parent.start_byte()) + cx.opts.offset)
    } else {
        Some(cx.column(first.start_byte()))
    }
}

/// Whether `s.node` follows one or more `@annotation` siblings under a
/// declaration parent.
fn after_annotation(s: &Site, _: &Cx) -> bool {
    if !DECL_PARENTS.contains(&s.parent.kind()) {
        return false;
    }
    let Some(node) = s.node else {
        return false;
    };
    if node.kind() == "annotation" {
        return true;
    }
    let mut prev = node.prev_sibling();
    while let Some(p) = prev {
        if COMMENTS.contains(&p.kind()) {
            prev = p.prev_sibling();
            continue;
        }
        return p.kind() == "annotation";
    }
    false
}

/// Whether a comment sits at the end of a `switch_statement_case` directly
/// before the next `switch_statement_case` or `switch_statement_default`.
fn before_next_case(s: &Site, _: &Cx) -> bool {
    let Some(node) = s.node else {
        return false;
    };
    if !matches!(
        s.parent.kind(),
        "switch_statement_case" | "switch_statement_default"
    ) {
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
    next_case.is_some_and(|n| {
        matches!(
            n.kind(),
            "switch_statement_case" | "switch_statement_default"
        )
    })
}

/// Walk up a chained member/call expression to find the base expression's BOL.
fn member_chain_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let mut top = s.parent;
    while let Some(p) = top.parent() {
        if matches!(
            p.kind(),
            "member_expression"
                | "null_aware_member_expression"
                | "call_expression"
                | "index_expression"
                | "null_aware_index_expression"
                | "null_assertion_expression"
                | "await_expression"
        ) {
            top = p;
        } else {
            break;
        }
    }
    Some(cx.bol_column(top.start_byte()))
}

/// Base line of a cascade expression (`a\n  ..b\n  ..c`).
fn cascade_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    Some(cx.bol_column(s.parent.start_byte()))
}

/// Single-statement body or condition inside `if`/`for`/`while`.
fn control_body_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let base = cx.bol_column(s.parent.start_byte());
    // `else if` aligns with `if`.
    if s.node.is_some_and(|n| n.kind() == "if_statement") && s.parent.kind() == "if_statement" {
        return Some(base);
    }
    // Inside the header parentheses: `for (\n  var i = 0;\n` indents +2 when
    // the first clause starts on its own line; `if (a &&\n    b)` indents +4.
    let open = children(s.parent).find(|c| !c.is_named() && c.kind() == "(");
    let close = children(s.parent).find(|c| !c.is_named() && c.kind() == ")");
    if let Some(o) = open
        && s.pos > o.start_byte()
        && close.is_none_or(|c| s.pos < c.start_byte())
    {
        let first_inner = children(s.parent).find(|c| {
            c.start_byte() >= o.end_byte() && close.is_none_or(|cl| c.end_byte() <= cl.start_byte())
        });
        let broken_after_open = first_inner
            .is_some_and(|f| cx.text.line_of(f.start_byte()) > cx.text.line_of(o.start_byte()));
        let extra = if broken_after_open {
            cx.opts.offset
        } else {
            cx.opts.offset * 2
        };
        return Some(base + extra);
    }
    // Otherwise a single-statement body without braces: +2 from the header.
    Some(base + cx.opts.offset)
}

/// Column inside `switch_expression_case`: patterns before `=>` align with
/// the case (`A ||\nB =>`), while the body after `=>` indents +2.
fn switch_expr_case_col(s: &Site, cx: &Cx) -> Option<usize> {
    let base = cx.bol_column(s.parent.start_byte());
    let arrow = children(s.parent).find(|c| !c.is_named() && c.kind() == "=>");
    if arrow.is_some_and(|a| s.pos >= a.end_byte()) {
        Some(base + cx.opts.offset)
    } else {
        Some(base)
    }
}

/// Column inside `switch_statement_case`: wrapped patterns before `:` indent
/// +4 (`case A &&\n    B:`), while statements after `:` indent +2.
fn switch_stmt_case_col(s: &Site, cx: &Cx) -> Option<usize> {
    let base = cx.bol_column(s.parent.start_byte());
    let colon = children(s.parent).find(|c| !c.is_named() && c.kind() == ":");
    if colon.is_some_and(|c| s.pos >= c.end_byte()) {
        Some(base + cx.opts.offset)
    } else {
        Some(base + cx.opts.offset * 2)
    }
}

/// Binary expression continuation: walk to the outermost binary expression,
/// align with it if it started its own line, else indent +4 (`Lvl(2)`).
fn binary_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let mut top = s.parent;
    while let Some(p) = top.parent() {
        if BINARY.contains(&p.kind()) {
            top = p;
        } else {
            break;
        }
    }
    let base = cx.bol_column(top.start_byte());
    if cx.standalone(top) {
        Some(base)
    } else {
        Some(base + cx.opts.offset * 2)
    }
}

fn after_comment(s: &Site, _: &Cx) -> bool {
    s.prev_child().is_some_and(|p| COMMENTS.contains(&p.kind()))
}
