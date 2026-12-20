//! GraphQL indentation (2-space Prettier / GraphQL spec style).

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

const CONTAINERS: &[&str] = &[
    "selection_set",
    "fields_definition",
    "input_fields_definition",
    "enum_values_definition",
    "schema_definition",
    "schema_extension",
    "object_value",
    "list_value",
    "arguments",
    "arguments_definition",
    "variable_definitions",
];

/// Definitions that may start with a `description` (`"""..."""`) on a preceding
/// line; the keyword/name right after the description stays at `ParentBol`.
const DESCRIBED: &[&str] = &[
    "object_type_definition",
    "interface_type_definition",
    "union_type_definition",
    "enum_type_definition",
    "input_object_type_definition",
    "scalar_type_definition",
    "directive_definition",
    "schema_definition",
    "field_definition",
    "input_value_definition",
    "enum_value_definition",
];

/// Top-level type/schema definitions whose stacked directives (`@join__owner`)
/// align at the definition's column, unlike field-level `@deprecated`.
const TYPE_DEFS: &[&str] = &[
    "object_type_definition",
    "interface_type_definition",
    "union_type_definition",
    "enum_type_definition",
    "input_object_type_definition",
    "scalar_type_definition",
    "directive_definition",
    "schema_definition",
    "object_type_extension",
    "interface_type_extension",
    "union_type_extension",
    "enum_type_extension",
    "input_object_type_extension",
    "scalar_type_extension",
    "schema_extension",
];

const CONTINUATIONS: &[&str] = &[
    "union_member_types",
    "union_type_definition",
    "union_type_extension",
    "directive_locations",
    "directive_definition",
    "implements_interfaces",
    "object_type_definition",
    "object_type_extension",
    "interface_type_definition",
    "interface_type_extension",
    "field_definition",
    "field",
    "input_value_definition",
    "enum_value_definition",
    "directive",
    "argument",
    "object_field",
    "operation_definition",
    "fragment_definition",
];

pub(crate) static TABLE: Table = Table {
    transparent: &[
        "definition",
        "type_system_definition",
        "type_system_extension",
        "executable_definition",
        "type_definition",
        "type_extension",
        "selection",
    ],
    keep: &["string_value"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["source_file", "document"]), Column0, Lvl(0)),
        rule(
            NPGp(None, Some(&["ERROR"]), Some(&["source_file", "document"])),
            Column0,
            Lvl(0),
        ),
        rule(node_is(&["}", ")", "]"]), ParentBol, Lvl(0)),
        // The declaration line immediately following a `"""..."""` description
        // aligns with the description (e.g. `"""doc"""\ntype Foo {`, `"""doc"""\nid: ID!`).
        rule(
            and(&[parent_is(DESCRIBED), Pred(right_after_description)]),
            ParentBol,
            Lvl(0),
        ),
        // Stacked directives (`@a\n@b`) align with the first directive.
        rule(parent_is(&["directives"]), ParentBol, Lvl(0)),
        // Opening `{` or a `directives` block on a new line of a top-level type
        // definition aligns with the definition header (Apollo supergraph style).
        rule(
            and(&[
                node_is(&[
                    "directives",
                    "fields_definition",
                    "input_fields_definition",
                    "enum_values_definition",
                ]),
                parent_is(TYPE_DEFS),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(parent_is(CONTAINERS), ParentBol, Lvl(1)),
        rule(parent_is(CONTINUATIONS), ParentBol, Lvl(1)),
        rule(NoNode, ParentBol, Lvl(1)),
    ],
};

/// Whether `s.node` is the immediate next sibling after a `description` child.
fn right_after_description(s: &Site, _: &Cx) -> bool {
    let Some(node) = s.node else {
        return false;
    };
    let mut prev = node.prev_sibling();
    while let Some(p) = prev {
        if p.kind() == "comment" {
            prev = p.prev_sibling();
            continue;
        }
        return p.kind() == "description";
    }
    false
}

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
