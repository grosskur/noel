//! Java, as the oracle Emacs's java-ts-mode indents it: its rules in its
//! order, then c-ts-common's baseline rule. A class's, an interface's and
//! an enum's members are indented by how many braces are around them,
//! whatever the lines with the braces look like; statements one level in
//! from the line their block starts on; a continued method call two.
//!
//! java-ts-mode matches node kinds with unanchored regexps, so
//! `"switch_block"` is also `switch_block_statement_group` and
//! `"for_statement"` is also `enhanced_for_statement`: the kinds below are
//! the ones each regexp matches in tree-sitter-java's grammar. Its rules
//! for `text_block`, `record_declaration_body` and C's kinds match none.

use tree_sitter::Node;

use super::c_common::{self, Lists, standalone_from};
use super::rules::{
    Anchor::*, Comments, Matcher, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, children, rules};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    // In a partially edited class the Java rules still see the
    // parser's recovered declarations. A stray brace in an error
    // node need not have a class or block around it.
    if !cx.opts.major_mode {
        return rules::indent(cx, &TABLE);
    }
    let site = Site::new(cx, TABLE.transparent);
    // With no previous line prefix a text block retains point
    // inside the margin. Reapplying the same column would move it.
    if site.parent.kind() == "multiline_string_fragment"
        && cx.line > 0
        && cx.is_blank_line(cx.line - 1)
    {
        return Indentation::Keep;
    }
    if missing_sibling(cx, &site) {
        return Indentation::Error("Wrong type argument: integer-or-marker-p, nil".into());
    }
    rules::column(cx, &TABLE, &site).map_or(Indentation::Keep, Indentation::Column)
}

/// When the preceding line belongs to a different parent, the
/// baseline rule for lists falls back to a previous sibling. Blank
/// lines have no node to look back from, and a leading comment has
/// no previous named sibling. Java's own argument and expression
/// rules take precedence over the baseline.
fn missing_sibling(cx: &Cx, site: &Site) -> bool {
    let parent = site.parent;
    (cx.blank
        || site
            .node
            .is_some_and(|n| is(n, COMMENTS) && n.prev_named_sibling().is_none()))
        && parent
            .child(0)
            .is_some_and(|n| matches!(n.kind(), "(" | "["))
        && !matches!(
            parent.kind(),
            "argument_list" | "annotation_argument_list" | "parenthesized_expression"
        )
        && c_common::prev_line_node(cx).and_then(|n| n.parent()) != Some(parent)
}

const COMMENTS: &[&str] = &["block_comment", "line_comment"];

/// c-ts-common's `block` kinds, as java-ts-mode's regexp matches them.
const BLOCKS: &[&str] = &[
    "class_body",
    "array_initializer",
    "element_value_array_initializer",
    "constructor_body",
    "annotation_type_body",
    "interface_body",
    "lambda_expression",
    "enum_body",
    "enum_body_declarations",
    "switch_block",
    "switch_block_statement_group",
    "block",
    "block_comment",
];

/// Statements whose body, without braces, is a level in.
const BRACKETLESS: &[&str] = &[
    "if_statement",
    "do_statement",
    "while_statement",
    "for_statement",
    "enhanced_for_statement",
];

/// A level in from the line the parent starts on.
const PARENT_BOL_ONE: &[&str] = &["local_variable_declaration", "expression_statement"];

static TABLE: Table = Table {
    transparent: &[],
    keep: &[],
    // Unused: with nothing kept, the rules indent comments.
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["program"]), Column0, Lvl(0)),
        rule(
            and(&[
                node_is(&["}"]),
                parent_is(&["element_value_array_initializer"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            node_is(&[
                "constructor_body",
                "class_body",
                "interface_body",
                "block",
                "switch_block",
                "array_initializer",
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(node_is(&["}"]), Fn(standalone_parent), Lvl(0)),
        rule(node_is(&[")"]), ParentBol, Lvl(0)),
        rule(node_is(&["else"]), ParentBol, Lvl(0)),
        rule(node_is(&["]"]), ParentBol, Lvl(0)),
        rule(
            and(&[parent_is(COMMENTS), Pred(looking_at_star)]),
            Fn(after_first_star),
            Cols(-1),
        ),
        rule(parent_is(COMMENTS), Fn(prev_adaptive_prefix), Lvl(0)),
        rule(Pred(first_text_block_line), ParentBol, Lvl(1)),
        rule(
            parent_is(&["multiline_string_fragment"]),
            Fn(prev_adaptive_prefix),
            Lvl(0),
        ),
        rule(
            Match {
                node: Some(&["\"\"\""]),
                parent: Some(&["string_literal"]),
                field: None,
                index: Some((1, usize::MAX)),
            },
            Fn(prev_adaptive_prefix),
            Lvl(0),
        ),
        rule(parent_is(&["class_body"]), Fn(statement_offset), Lvl(0)),
        rule(
            parent_is(&["array_initializer", "element_value_array_initializer"]),
            ParentBol,
            Lvl(1),
        ),
        rule(
            parent_is(&["annotation_type_body"]),
            Fn(statement_offset),
            Lvl(0),
        ),
        rule(parent_is(&["interface_body"]), Fn(statement_offset), Lvl(0)),
        rule(
            parent_is(&["constructor_body"]),
            Fn(standalone_parent),
            Lvl(1),
        ),
        rule(parent_is(&["enum_body_declarations"]), ParentBol, Lvl(0)),
        rule(parent_is(&["enum_body"]), Fn(statement_offset), Lvl(0)),
        rule(
            parent_is(&["switch_block", "switch_block_statement_group"]),
            Fn(standalone_parent),
            Lvl(1),
        ),
        rule(
            Query("(method_declaration (block _ @indent))"),
            ParentBol,
            Lvl(1),
        ),
        rule(
            Query("(method_declaration (block (_) @indent))"),
            ParentBol,
            Lvl(1),
        ),
        rule(parent_is(PARENT_BOL_ONE), ParentBol, Lvl(1)),
        rule(
            and(&[
                node_is(&["type_identifier", "scoped_type_identifier"]),
                parent_is(&["field_declaration"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            parent_is(&[
                "field_declaration",
                "return_statement",
                "variable_declarator",
            ]),
            ParentBol,
            Lvl(1),
        ),
        rule(
            and(&[node_is(&[">"]), parent_is(&["type_arguments"])]),
            ParentBol,
            Lvl(0),
        ),
        rule(parent_is(&["type_arguments"]), ParentBol, Lvl(1)),
        // java-ts-method-chaining-indent-offset.
        rule(parent_is(&["method_invocation"]), ParentBol, Cols(8)),
        rule(
            parent_is(&[
                "switch_rule",
                "switch_label",
                "ternary_expression",
                "lambda_expression",
            ]),
            ParentBol,
            Lvl(1),
        ),
        rule(parent_is(&["assignment_expression"]), ParentBol, Cols(2)),
        rule(parent_is(&["binary_expression"]), Parent, Lvl(0)),
        rule(
            parent_is(&["parenthesized_expression"]),
            FirstSibling,
            Cols(1),
        ),
        rule(
            parent_is(&["argument_list", "annotation_argument_list"]),
            ParentBol,
            Lvl(1),
        ),
        rule(parent_is(&["modifiers"]), ParentBol, Lvl(0)),
        rule(
            parent_is(&[
                "if_statement",
                "for_statement",
                "enhanced_for_statement",
                "while_statement",
                "labeled_statement",
                "do_statement",
            ]),
            ParentBol,
            Lvl(1),
        ),
        rule(Matcher::Always, Fn(baseline), Lvl(0)),
    ],
};

fn is(node: Node, kinds: &[&str]) -> bool {
    kinds.contains(&node.kind())
}

/// The line, from its first non-blank character, starts with `*`.
pub(super) fn looking_at_star(_: &Site, cx: &Cx) -> bool {
    !cx.blank && cx.starts_with("*")
}

/// Just after the `/*` that starts the comment around the line.
pub(super) fn after_first_star(s: &Site, cx: &Cx) -> Option<usize> {
    let start = s.parent.start_byte();
    let col = cx.column(start);
    Some(if cx.has_at(start, "/*") { col + 2 } else { col })
}

/// The column where the line's text goes in a comment or a text block:
/// after the previous line's prefix (`*`, `-`, `//`'s slashes aren't
/// one), or where its text starts if this line has a prefix too, as
/// treesit's `prev-adaptive-prefix` has it. The line keeps its column if
/// the previous line is blank or before the parent.
pub(super) fn prev_adaptive_prefix(s: &Site, cx: &Cx) -> Option<usize> {
    const PREFIX: &[char] = &[
        '-', '–', '!', '|', '#', '%', ';', '>', '*', '·', '•', '‣', '⁃', '◦', ' ', '\t',
    ];
    let keep = Some(cx.current());
    let Some(prev) = cx.line.checked_sub(1) else {
        return keep;
    };
    let start = cx.text.line_start(prev);
    if start < cx.text.bol(s.parent.start_byte()) || cx.is_blank_line(prev) {
        return keep;
    }
    // SGML's adaptive fill prefix only includes spaces and tabs.
    if cx.opts.major_mode && cx.lang == crate::Lang::Html {
        return Some(cx.line_indent(prev));
    }
    let has_prefix = !cx.blank
        && cx
            .text
            .char_at(cx.bol)
            .is_some_and(|c| PREFIX.contains(&c) && c != ' ' && c != '\t');
    if has_prefix {
        return Some(cx.column(cx.first_nonblank(prev)));
    }
    let end = cx.text.line_end(prev);
    let mut pos = start;
    for (p, c) in cx.text.chars_from(start) {
        pos = p;
        if p >= end || !PREFIX.contains(&c) {
            break;
        }
        pos = p + c.len_utf8();
    }
    Some(cx.column(pos.min(end)))
}

/// The first line of a text block's contents.
fn first_text_block_line(s: &Site, cx: &Cx) -> bool {
    s.parent.kind() == "multiline_string_fragment"
        && cx
            .text
            .slice_string(s.parent.start_byte()..cx.start)
            .matches('\n')
            .count()
            < 2
}

fn standalone_parent(s: &Site, cx: &Cx) -> Option<usize> {
    standalone_from(cx, s.parent)
}

/// Whether `node` is c-ts-common's `else`: an `if_statement`'s
/// alternative.
fn is_else(node: Node) -> bool {
    let Some(p) = node.parent() else {
        return false;
    };
    p.kind() == "if_statement"
        && children(p)
            .position(|c| c.id() == node.id())
            .and_then(|i| p.field_name_for_child(i as u32))
            == Some("alternative")
}

/// c-ts-common's statement offset, from column 0: a level for each block
/// around the node, and one more for a block whose `{` starts its line
/// below the top level and outside another block; a level for the body
/// of an `if` or a loop without braces, and one less for an `else if`
/// on the `else`'s line.
fn statement_offset(s: &Site, cx: &Cx) -> Option<usize> {
    let mut level: isize = 0;
    if let Some(n) = s.node
        && (is(n, BLOCKS) || n.kind() == "}")
    {
        level -= 1;
    }
    let mut cur = Some(s.node.unwrap_or(s.parent));
    while let Some(n) = cur {
        let parent = n.parent();
        if is(n, BLOCKS) {
            level += 1;
            let start = n.start_byte();
            let bol = cx.text.bol(start);
            if start != bol
                && !parent.is_some_and(|p| is(p, BLOCKS))
                && cx
                    .text
                    .slice_string(bol..start)
                    .chars()
                    .all(|c| c == ' ' || c == '\t')
            {
                level += 1;
            }
        }
        if parent.is_some_and(|p| is(p, BRACKETLESS)) && !is(n, BLOCKS) {
            level += 1;
        }
        if is_else(n) && n.kind() == "if_statement" && !cx.standalone(n) {
            level -= 1;
        }
        cur = parent;
    }
    Some((level.max(0) as usize) * cx.opts.offset)
}

/// c-ts-common's baseline rule, in its `simple` list style.
fn baseline(s: &Site, cx: &Cx) -> Option<usize> {
    c_common::baseline(s, cx, Lists::Simple, |n| is(n, COMMENTS))
}
