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

use super::rules::{
    Anchor::*, Comments, Matcher, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, children};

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

pub(crate) static TABLE: Table = Table {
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
fn looking_at_star(_: &Site, cx: &Cx) -> bool {
    !cx.blank && cx.starts_with("*")
}

/// Just after the `/*` that starts the comment around the line.
fn after_first_star(s: &Site, cx: &Cx) -> Option<usize> {
    let start = s.parent.start_byte();
    let col = cx.column(start);
    Some(if cx.has_at(start, "/*") { col + 2 } else { col })
}

/// The column where the line's text goes in a comment or a text block:
/// after the previous line's prefix (`*`, `-`, `//`'s slashes aren't
/// one), or where its text starts if this line has a prefix too, as
/// treesit's `prev-adaptive-prefix` has it. The line keeps its column if
/// the previous line is blank or before the parent.
fn prev_adaptive_prefix(s: &Site, cx: &Cx) -> Option<usize> {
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

/// java-ts-mode's idea of a node that starts its line: only blanks, and
/// perhaps a `.`, before it. A node on a line that starts with `.`, as a
/// continued method call does, counts too, from the `.`. The position to
/// line up with, if it does.
fn standalone(cx: &Cx, node: Node) -> Option<usize> {
    let start = node.start_byte();
    let bol = cx.text.bol(start);
    let before = cx.text.slice_string(bol..start);
    let before = before.strip_suffix('.').unwrap_or(&before);
    if before.chars().all(|c| c == ' ' || c == '\t') {
        return Some(start);
    }
    let first = super::skip_blanks(cx.text, bol);
    (cx.text.byte_at(first) == Some(b'.')).then_some(first)
}

/// The column of the first node from `node` up that starts its line.
fn standalone_from(cx: &Cx, node: Node) -> Option<usize> {
    let mut n = Some(node);
    while let Some(a) = n {
        if let Some(pos) = standalone(cx, a) {
            return Some(cx.column(pos));
        }
        n = a.parent();
    }
    None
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

/// The largest node that starts at the first non-blank character of the
/// nearest non-blank line before this one.
fn prev_line_node<'a>(cx: &Cx<'a>) -> Option<Node<'a>> {
    let pos = cx.first_nonblank(cx.prev_nonblank_line()?);
    let mut node = cx.smallest_at(pos);
    if node.start_byte() != pos || node.id() == cx.root.id() {
        return None;
    }
    while let Some(p) = node.parent() {
        if p.start_byte() != pos || p.id() == cx.root.id() {
            break;
        }
        node = p;
    }
    Some(node)
}

/// The column of the named sibling before the line that starts its line,
/// as java-ts-mode has it. On a blank line, where c-ts-common signals an
/// error, from the last named child of the parent before the line.
fn prev_standalone_sibling(s: &Site, cx: &Cx) -> Option<usize> {
    let mut n = match s.node {
        Some(node) => node.prev_named_sibling(),
        None => children(s.parent)
            .rev()
            .find(|c| c.is_named() && c.start_byte() < cx.start),
    };
    while let Some(sibling) = n {
        if let Some(pos) = standalone(cx, sibling) {
            return Some(cx.column(pos));
        }
        n = sibling.prev_named_sibling();
    }
    None
}

/// c-ts-common's baseline rule, in its `simple` list style.
fn baseline(s: &Site, cx: &Cx) -> Option<usize> {
    let offset = cx.opts.offset;
    let node = s.node;
    let parent = s.parent;
    let kind_has = |n: Option<Node>, chars: &[char]| n.is_some_and(|n| n.kind().contains(chars));
    let first = parent.child(0);
    // A closing brace lines up with the line its braces start on.
    if kind_has(node, &['}']) && kind_has(first, &['{']) {
        return standalone_from(cx, parent);
    }
    // A line after a sibling's lines up with it.
    if let Some(prev) = prev_line_node(cx)
        && prev.parent().is_some_and(|p| p.id() == parent.id())
        && !kind_has(node, &[')', ']'])
    {
        return Some(cx.column(prev.start_byte()));
    }
    if kind_has(first, &['(', '[']) {
        let mut sibling = parent.named_child(0);
        while let Some(c) = sibling
            && is(c, COMMENTS)
        {
            sibling = c.next_named_sibling();
        }
        if kind_has(node, &[')', ']']) {
            return standalone_from(cx, parent);
        }
        if let (Some(n), Some(f)) = (node, sibling)
            && n.id() == f.id()
        {
            return Some(standalone_from(cx, parent)? + offset);
        }
        return prev_standalone_sibling(s, cx)
            .or_else(|| sibling.map(|f| cx.column(f.start_byte())))
            .or(Some(cx.current()));
    }
    if kind_has(first, &['{'])
        && let Some(n) = node
        && n.prev_named_sibling().is_some()
    {
        let named = parent.named_child(0)?;
        return if is(named, COMMENTS) {
            Some(standalone_from(cx, parent)? + offset)
        } else {
            Some(cx.column(named.start_byte()))
        };
    }
    // Nothing at the top level is indented.
    if node.is_some_and(|n| n.parent().is_some_and(|p| p.id() == cx.root.id())) {
        return Some(0);
    }
    Some(standalone_from(cx, parent)? + offset)
}
