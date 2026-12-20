//! Protocol Buffers indentation for protobuf-ts-mode and the 2-space
//! `buf format` / `clang-format` conventions.

use tree_sitter::Node;

use super::rules::{
    self, Anchor, Comments, Matcher, Offset, Rule, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, children};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if cx.opts.major_mode {
        // protobuf-ts-mode indents only direct children of a body and
        // the closing tokens. A split field or a partially typed keyword
        // has no continuation rule. Keep both whitespace and point.
        let site = Site::new(cx, &[]);
        let parent = site.parent;
        if site
            .node
            .is_some_and(|node| matches!(node.kind(), ")" | "}"))
        {
            return Indentation::Column(cx.bol_column(parent.start_byte()));
        }
        return match parent.kind() {
            "message_body" | "enum_body" | "service" | "rpc" | "oneof" => {
                Indentation::Column(cx.bol_column(parent.start_byte()) + cx.opts.offset)
            }
            _ => Indentation::Keep,
        };
    }
    rules::indent_or_keep(cx, &TABLE)
}

static TABLE: Table = Table {
    rules: RULES,
    transparent: &["field_options"],
    keep: &["comment"],
    comments: Comments::Stars,
    align_in_parens: false,
};

const RULES: &[Rule] = &[
    // Text-format option blocks (`block_lit`) flatten `[` ... `]` lists and
    // `key:\n  value` entries as direct children, so compute their nesting
    // directly from the preceding siblings.
    rule(
        parent_is(&["block_lit"]),
        Anchor::Fn(block_lit_anchor),
        Offset::Cols(0),
    ),
    // Multi-line adjacent string literals (`"a"\n"b"`, optionally interleaved
    // with comments) align with a standalone opening string or indent past
    // the enclosing field/option line.
    rule(
        parent_is(&["string"]),
        Anchor::Fn(string_anchor),
        Offset::Cols(0),
    ),
    // Closing delimiters align with their container's opening line.
    rule(
        node_is(&["}", "]", ")", ">"]),
        Anchor::ParentBol,
        Offset::Lvl(0),
    ),
    // Top-level declarations sit at column 0.
    rule(parent_is(&["source_file"]), Anchor::Column0, Offset::Lvl(0)),
    // Braced bodies indent their members one level in.
    rule(
        parent_is(&[
            "message_body",
            "enum_body",
            "service",
            "oneof",
            "extend",
            "rpc",
        ]),
        Anchor::Fn(body_or_continuation_anchor),
        Offset::Cols(0),
    ),
    // Message/enum/service/extend headers whose `{` sits on a later line
    // align the opening brace with the declaration.
    rule(
        and(&[
            node_is(&["message_body", "enum_body", "{"]),
            parent_is(&["message", "enum", "service", "extend", "oneof", "rpc"]),
        ]),
        Anchor::ParentBol,
        Offset::Lvl(0),
    ),
    // Field option lists (`[ ... ]`) inside `field` / `map_field` /
    // `oneof_field` / `enum_field` indent one level past the field's start
    // line; other continuations of a field statement indent two levels
    // (`buf format` / `clang-format`).
    rule(
        parent_is(&["field", "map_field", "oneof_field", "enum_field"]),
        Anchor::Fn(field_anchor),
        Offset::Cols(0),
    ),
    // Multi-line `reserved` / `ranges` lists indent one level in.
    rule(
        parent_is(&["ranges", "reserved_field_names"]),
        Anchor::ParentBol,
        Offset::Lvl(1),
    ),
    // Statement continuations (`option`, `field_option`, `import`, `syntax`,
    // `package`, `reserved`, etc.) indent two levels past the statement's
    // start line (`buf format` / `clang-format`).
    rule(
        parent_is(&[
            "field_option",
            "option",
            "reserved",
            "import",
            "package",
            "syntax",
            "edition",
            "constant",
        ]),
        Anchor::StandaloneParent,
        Offset::Lvl(2),
    ),
    rule(Matcher::Always, Anchor::ParentBol, Offset::Lvl(1)),
];

/// Compute indentation inside a Protobuf text-format option `block_lit` (`{ ... }`).
///
/// In `tree-sitter-proto`, `block_lit` holds `{`, field identifiers, `:`,
/// flat `[` / `]` list brackets, values (`constant`), comments, and `}` as
/// direct children.
fn block_lit_anchor(site: &Site, cx: &Cx) -> Option<usize> {
    let block = site.parent;
    let base = cx.bol_column(block.start_byte());
    let level = cx.opts.offset;
    let pos = if cx.blank { cx.start } else { cx.bol };

    if site.node.is_some_and(|n| n.kind() == "}") {
        return Some(base);
    }

    // Track unmatched `[` brackets and whether the immediately preceding
    // non-comment token before this line is `:`.
    let mut brackets: Vec<usize> = Vec::new();
    let mut last_non_comment: Option<Node> = None;
    for c in children(block) {
        if c.start_byte() >= pos {
            break;
        }
        match c.kind() {
            "[" => brackets.push(c.start_byte()),
            "]" => {
                brackets.pop();
            }
            _ => {}
        }
        if c.kind() != "comment" {
            last_non_comment = Some(c);
        }
    }

    if site.node.is_some_and(|n| n.kind() == "]") {
        let open = brackets.last().copied().unwrap_or(block.start_byte());
        return Some(cx.bol_column(open));
    }
    if let Some(&open) = brackets.last() {
        return Some(cx.bol_column(open) + level);
    }
    if let Some(prev) = last_non_comment
        && prev.kind() == ":"
    {
        return Some(cx.bol_column(prev.start_byte()) + level);
    }
    Some(base + level)
}

/// Indentation for subsequent lines of a multi-part `string` literal
/// (`"part1"\n"part2"`, with optional comments between parts).
fn string_anchor(site: &Site, cx: &Cx) -> Option<usize> {
    let s = site.parent;
    let base = cx.bol_column(s.start_byte());
    if cx.standalone(s) {
        // String started on its own line (e.g. after `expression:\n`):
        // subsequent parts and interstitial comments align with it.
        return Some(base);
    }
    // String started inline after `key: "a"` or `= "a"`: continue one level
    // in inside a `block_lit`, or two levels in for Protobuf statements.
    let in_block_lit = s
        .parent()
        .and_then(|p| p.parent())
        .is_some_and(|gp| gp.kind() == "block_lit");
    let mult = if in_block_lit { 1 } else { 2 };
    Some(base + mult * cx.opts.offset)
}

/// Inside `message_body`, `enum_body`, `service`, `oneof`, `extend`, or `rpc`:
/// lines inside `{ ... }` indent one level past the opening line, whereas
/// lines of a header before `{` (such as `rpc R(A)\n      returns (B);`)
/// continue by two levels.
fn body_or_continuation_anchor(site: &Site, cx: &Cx) -> Option<usize> {
    let parent = site.parent;
    let pos = if cx.blank { cx.start } else { cx.bol };
    let has_open_brace = children(parent).any(|c| c.kind() == "{" && c.end_byte() <= pos);
    let base = cx.bol_column(parent.start_byte());
    if has_open_brace {
        Some(base + cx.opts.offset)
    } else {
        Some(base + 2 * cx.opts.offset)
    }
}

/// Inside `field` / `map_field`: lines inside `[ ... ]` (`field_options`)
/// indent one level past the field's start line; other continuations indent
/// two levels.
fn field_anchor(site: &Site, cx: &Cx) -> Option<usize> {
    let parent = site.parent;
    let pos = if cx.blank { cx.start } else { cx.bol };
    let base = cx.bol_column(parent.start_byte());
    let mut in_brackets = false;
    for c in children(parent) {
        if c.start_byte() >= pos {
            break;
        }
        match c.kind() {
            "[" => in_brackets = true,
            "]" => in_brackets = false,
            _ => {}
        }
    }
    if in_brackets {
        Some(base + cx.opts.offset)
    } else {
        Some(base + 2 * cx.opts.offset)
    }
}
