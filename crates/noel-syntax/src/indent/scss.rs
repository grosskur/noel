//! SCSS indentation (2-space Stylelint / Prettier / Sass style), both
//! standalone and inside `<style lang="scss">` blocks.

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

const BLOCKS: &[&str] = &[
    "block",
    "keyframe_block_list",
    "arguments",
    "parameters",
    "parenthesized_value",
    "parenthesized_query",
    "feature_query",
    "selector_query",
    "grid_value",
    "map_value",
    "list_value",
    "with_clause",
    "interpolation",
];

const CONTINUATIONS: &[&str] = &[
    "declaration",
    "nested_declaration",
    "map_pair",
    "argument",
    "parameter",
    "binary_expression",
    "binary_query",
    "use_statement",
    "forward_statement",
    "import_statement",
    "include_statement",
    "extend_statement",
    "return_statement",
    "if_statement",
    "else_if_clause",
    "each_statement",
    "for_statement",
    "while_statement",
    "media_statement",
    "supports_statement",
    "container_statement",
    "scope_statement",
    "at_root_statement",
    "at_rule",
];

pub(crate) static TABLE: Table = Table {
    transparent: &[],
    keep: &["comment", "string_value"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["stylesheet"]), Column0, Lvl(0)),
        rule(
            NPGp(None, Some(&["ERROR"]), Some(&["stylesheet"])),
            Column0,
            Lvl(0),
        ),
        // Closing delimiters align with their opener's line.
        rule(node_is(&["}", ")", "]"]), ParentBol, Lvl(0)),
        // `@else` and `@else if` align with their `@if`.
        rule(
            and(&[
                node_is(&["else_clause", "else_if_clause", "@else", "@elseif"]),
                parent_is(&["if_statement"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        // Multi-line selectors in a `rule_set` or `keyframe_block` align with the first selector.
        rule(
            parent_is(&["selectors", "rule_set", "keyframe_block"]),
            ParentBol,
            Lvl(0),
        ),
        // Blocks, maps, lists, argument/parameter lists indent one level.
        rule(parent_is(BLOCKS), ParentBol, Lvl(1)),
        // Wrapped declarations, values, and directives indent one level.
        rule(parent_is(CONTINUATIONS), ParentBol, Lvl(1)),
        rule(NoNode, ParentBol, Lvl(1)),
    ],
};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    indent_with_top(cx, None)
}

pub(crate) fn indent_in_mhtml(cx: &Cx, top_col: usize) -> Indentation {
    indent_with_top(cx, Some(top_col))
}

fn indent_with_top(cx: &Cx, top_col: Option<usize>) -> Indentation {
    if let Some(i) = rules::keep(cx, &TABLE) {
        return i;
    }
    if let Some(top) = top_col {
        let site = Site::new(cx, TABLE.transparent);
        if site.parent.kind() == "stylesheet" {
            return Indentation::Column(top);
        }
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
