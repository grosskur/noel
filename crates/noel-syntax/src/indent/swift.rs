//! Swift, in 4-space Xcode / Swift.org style:
//!
//! - blocks, type bodies, closures, lists, multi-line parameters and
//!   continuations indent one level from the line where their parent starts;
//! - `switch` `case` and `default` labels align with `switch`, and their
//!   body statements indent one level in;
//! - `#if` / `#elseif` / `#else` / `#endif` directives align with the
//!   enclosing scope, and the code between them is not additionally indented;
//! - multi-line strings and raw strings keep their lines' indentation;
//! - `/* ... */` block comments align `*` lines one column after `/`.

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, children, generic, rules};

const COMMENTS: &[&str] = &["comment", "multiline_comment"];

/// Declaration containers whose leading `@attribute` / modifiers may sit
/// on earlier lines than the declaration keyword itself.
const DECL_PARENTS: &[&str] = &[
    "class_declaration",
    "protocol_declaration",
    "function_declaration",
    "protocol_function_declaration",
    "init_declaration",
    "deinit_declaration",
    "subscript_declaration",
    "property_declaration",
    "typealias_declaration",
    "associatedtype_declaration",
    "macro_declaration",
    "enum_entry",
    "import_declaration",
    "computed_getter",
    "computed_setter",
    "computed_modify",
    "willset_clause",
    "didset_clause",
];

/// Tokens/nodes that begin a declaration's header after attributes or
/// modifiers on preceding lines.
const DECL_HEADS: &[&str] = &[
    "modifiers",
    "class",
    "struct",
    "enum",
    "actor",
    "extension",
    "protocol",
    "func",
    "init",
    "deinit",
    "subscript",
    "typealias",
    "associatedtype",
    "macro",
    "case",
    "import",
    "value_binding_pattern",
    "getter_specifier",
    "setter_specifier",
    "modify_specifier",
    "willSet",
    "didSet",
];

/// Body nodes that start with `{` and may sit on their own line after a
/// multi-line signature, conformance list or `where` clause.
const BODIES: &[&str] = &[
    "class_body",
    "enum_class_body",
    "protocol_body",
    "function_body",
    "computed_property",
    "willset_didset_block",
];

/// Block-like and list-like parents whose children indent one level in.
const INDENTED: &[&str] = &[
    "class_body",
    "enum_class_body",
    "protocol_body",
    "function_body",
    "computed_property",
    "computed_getter",
    "computed_setter",
    "computed_modify",
    "willset_didset_block",
    "willset_clause",
    "didset_clause",
    "lambda_literal",
    "switch_entry",
    "if_statement",
    "guard_statement",
    "for_statement",
    "while_statement",
    "repeat_while_statement",
    "do_statement",
    "catch_block",
    "precedence_group_attributes",
    "deprecated_operator_declaration_body",
    "value_arguments",
    "array_literal",
    "dictionary_literal",
    "tuple_expression",
    "tuple_type",
    "type_parameters",
    "type_arguments",
    "enum_type_parameters",
    "capture_list",
    "lambda_function_type_parameters",
    "attribute",
    "availability_condition",
    "protocol_property_requirements",
    "ternary_expression",
    "property_declaration",
    "assignment",
    "typealias_declaration",
    "associatedtype_declaration",
    "control_transfer_statement",
    "value_argument",
    "enum_entry",
    "call_expression",
    "call_suffix",
    "constructor_expression",
    "constructor_suffix",
    "await_expression",
    "try_expression",
    "unsafe_expression",
    "consume_expression",
    "where_clause",
];

/// Declarations that hold `parameter` nodes directly between `(` and `)`.
const PARAM_PARENTS: &[&str] = &[
    "function_declaration",
    "protocol_function_declaration",
    "init_declaration",
    "subscript_declaration",
    "macro_declaration",
];

/// Binary / infix expression kinds.
const BINARY: &[&str] = &[
    "additive_expression",
    "multiplicative_expression",
    "conjunction_expression",
    "disjunction_expression",
    "equality_expression",
    "comparison_expression",
    "bitwise_operation",
    "infix_expression",
    "nil_coalescing_expression",
    "range_expression",
    "as_expression",
    "check_expression",
];

pub(crate) static TABLE: Table = Table {
    transparent: &["statements"],
    keep: &[
        "multi_line_string_literal",
        "raw_string_literal",
        "multiline_comment",
    ],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        // Closing brackets align with the line where their parent starts.
        rule(node_is(&[")", "]", "}"]), ParentBol, Lvl(0)),
        rule(
            and(&[
                node_is(&[">"]),
                parent_is(&["type_parameters", "type_arguments"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        // Top-level statements, declarations and directives.
        rule(parent_is(&["source_file"]), Column0, Lvl(0)),
        rule(
            NPGp(None, Some(&["ERROR"]), Some(&["source_file"])),
            Column0,
            Lvl(0),
        ),
        // Modifiers and attributes stacked over a declaration align with
        // the first attribute / modifier.
        rule(
            parent_is(&["modifiers", "type_modifiers", "type_parameter_modifiers"]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[node_is(DECL_HEADS), parent_is(DECL_PARENTS)]),
            ParentBol,
            Lvl(0),
        ),
        // A body's `{` on a line of its own aligns with its declaration or
        // control-flow header.
        rule(node_is(BODIES), ParentBol, Lvl(0)),
        rule(node_is(&["{"]), ParentBol, Lvl(0)),
        // Control-flow continuations on lines of their own.
        rule(
            and(&[
                node_is(&["else"]),
                parent_is(&["if_statement", "guard_statement"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["catch_block"]), parent_is(&["do_statement"])]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["while"]), parent_is(&["repeat_while_statement"])]),
            ParentBol,
            Lvl(0),
        ),
        // `switch` aligns its `case` / `default` labels, directives and
        // comments directly with `switch`. A blank line after an existing
        // `switch_entry` continues that entry's body one level in.
        rule(
            and(&[
                NoNode,
                parent_is(&["switch_statement"]),
                Pred(after_switch_entry),
            ]),
            ParentBol,
            Lvl(1),
        ),
        rule(parent_is(&["switch_statement"]), ParentBol, Lvl(0)),
        // Comments after a case's last statement introduce the next case,
        // though the parser ends the first with them.
        rule(
            and(&[node_is(COMMENTS), Pred(before_next_case)]),
            GrandParentBol,
            Lvl(0),
        ),
        // A return type arrow on its own line is a continuation of the
        // signature, as swift-format indents it.
        rule(
            and(&[
                node_is(&["->"]),
                parent_is(&[
                    "function_declaration",
                    "protocol_function_declaration",
                    "subscript_declaration",
                    "macro_declaration",
                    "lambda_function_type",
                ]),
            ]),
            ParentBol,
            Lvl(1),
        ),
        // `where` clauses and aligned subsequent `type_constraint`s.
        rule(node_is(&["type_constraints"]), ParentBol, Lvl(1)),
        rule(
            parent_is(&["type_constraints"]),
            Fn(where_constraint_anchor),
            Lvl(0),
        ),
        // Multi-line parameters and inheritance lists on declarations.
        rule(
            and(&[node_is(&["parameter"]), parent_is(PARAM_PARENTS)]),
            ParentBol,
            Lvl(1),
        ),
        rule(
            and(&[NoNode, parent_is(PARAM_PARENTS), Pred(inside_parens)]),
            ParentBol,
            Lvl(1),
        ),
        rule(
            and(&[
                node_is(&["inheritance_specifier"]),
                parent_is(&["class_declaration", "protocol_declaration"]),
            ]),
            ParentBol,
            Lvl(1),
        ),
        // Chained member accesses: `.filter { ... }\n    .map { ... }`.
        rule(
            and(&[
                node_is(&["navigation_suffix", "."]),
                parent_is(&["navigation_expression"]),
            ]),
            ParentBol,
            Lvl(1),
        ),
        // Binary expressions: if the expression itself started its own line
        // (e.g. right after `=`), keep subsequent operators aligned with it;
        // otherwise indent one level from the line where the expression began.
        rule(parent_is(BINARY), Fn(binary_anchor), Lvl(0)),
        // Block bodies, switch entries, collections, calls, assignments.
        rule(parent_is(INDENTED), ParentBol, Lvl(1)),
        // Comments and blank lines inside other parents continue one level in.
        rule(
            Or(&[node_is(COMMENTS), Pred(after_comment)]),
            ParentBol,
            Lvl(1),
        ),
        rule(NoNode, ParentBol, Lvl(1)),
    ],
};

/// Indent `cx` according to Swift rules, with Swift-aware recovery for
/// unclosed `switch` blocks while typing.
pub(crate) fn indent(cx: &Cx) -> Indentation {
    if let Some(i) = rules::keep(cx, &TABLE) {
        return i;
    }
    if let Some(col) = recover_switch(cx) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

/// While a `switch` block is still open (`switch x {\n`), align `case`,
/// `default`, and a blank line right after `switch x {` with `switch`.
fn recover_switch(cx: &Cx) -> Option<usize> {
    let open = generic::unclosed(cx)?;
    if open.kind() != "{" {
        return None;
    }
    let open_line = cx.text.line_of(open.start_byte());
    let first = cx.first_nonblank(open_line);
    if !starts_keyword(cx, first, "switch") {
        return None;
    }
    let base = cx.bol_column(open.start_byte());
    if !cx.blank {
        if starts_keyword(cx, cx.bol, "case") || starts_keyword(cx, cx.bol, "default") {
            return Some(base);
        }
        return None;
    }
    // On a blank line right after `switch ... {`, stay at `switch`'s column
    // ready for the first `case`.
    let prev = generic::last_token_before(cx, cx.root, cx.start)?;
    if prev.id() == open.id() {
        return Some(base);
    }
    None
}

/// Whether `pos` starts with the standalone keyword `kw`.
fn starts_keyword(cx: &Cx, pos: usize, kw: &str) -> bool {
    if !cx.has_at(pos, kw) {
        return false;
    }
    let after = pos + kw.len();
    cx.text
        .byte_at(after)
        .is_none_or(|b| !b.is_ascii_alphanumeric() && b != b'_')
}

/// For a `type_constraint` inside `type_constraints`: if the first
/// constraint sits on the same line as `where`, align with it; otherwise
/// indent one level from `where`.
fn where_constraint_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let where_line = cx.text.line_of(s.parent.start_byte());
    let first = children(s.parent).find(|c| c.kind() == "type_constraint")?;
    if cx.text.line_of(first.start_byte()) == where_line
        && Some(first.id()) != s.node.map(|n| n.id())
    {
        Some(cx.column(first.start_byte()))
    } else {
        Some(cx.bol_column(s.parent.start_byte()) + cx.opts.offset)
    }
}

/// For a continuation inside a binary expression: if the binary expression
/// starts its own line (as after `=`), align with it; if it starts after
/// something else on its line, or in an argument
/// (`f(\n    "a"\n        + "b"\n)`), indent one level from the line
/// where it begins, as swift-format does.
fn binary_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let base = cx.bol_column(s.parent.start_byte());
    let in_argument = s
        .parent
        .parent()
        .is_some_and(|p| p.kind() == "value_argument");
    if cx.standalone(s.parent) && !in_argument {
        Some(base)
    } else {
        Some(base + cx.opts.offset)
    }
}

/// Whether a comment comes after the last statement of a `switch` case
/// that another case follows.
fn before_next_case(s: &Site, _: &Cx) -> bool {
    let Some(node) = s.node else {
        return false;
    };
    if s.parent.kind() != "switch_entry" {
        return false;
    }
    let only_extras_after = |n: tree_sitter::Node| {
        let mut next = n.next_sibling();
        while let Some(x) = next {
            if !x.is_extra() {
                return false;
            }
            next = x.next_sibling();
        }
        true
    };
    if !only_extras_after(node)
        || (s.raw_parent.id() != s.parent.id() && !only_extras_after(s.raw_parent))
    {
        return false;
    }
    let mut next = s.parent.next_named_sibling();
    while let Some(n) = next
        && n.is_extra()
    {
        next = n.next_named_sibling();
    }
    next.is_some_and(|n| n.kind() == "switch_entry")
}

/// Whether a blank line in a declaration with parameters falls between `(`
/// and `)`.
fn inside_parens(s: &Site, _: &Cx) -> bool {
    let open = children(s.parent).find(|c| !c.is_named() && c.kind() == "(");
    let close = children(s.parent).find(|c| !c.is_named() && c.kind() == ")");
    match (open, close) {
        (Some(o), Some(c)) => s.pos >= o.end_byte() && s.pos <= c.start_byte(),
        (Some(o), None) => s.pos >= o.end_byte(),
        _ => false,
    }
}

fn after_comment(s: &Site, _: &Cx) -> bool {
    s.prev_child().is_some_and(|p| COMMENTS.contains(&p.kind()))
}

/// Whether a blank line inside `switch_statement` follows a `switch_entry`
/// (so typing there continues that case's body).
fn after_switch_entry(s: &Site, _: &Cx) -> bool {
    s.prev_sibling().is_some_and(|p| p.kind() == "switch_entry")
}
