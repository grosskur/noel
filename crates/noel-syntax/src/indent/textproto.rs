//! Protocol Buffers text format indentation (2-space `txtpbfmt` conventions).

use tree_sitter::Node;

use super::rules::{
    self, Anchor, Comments, Matcher, Offset, Rule, Site, Table, node_is, parent_is, rule,
};
use super::{Cx, Indentation, children};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if cx.root.has_error()
        && let Some(col) = recover_delimiters(cx)
    {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

static TABLE: Table = Table {
    rules: RULES,
    transparent: &["message", "field"],
    keep: &[],
    comments: Comments::Stars,
    align_in_parens: false,
};

const RULES: &[Rule] = &[
    // Closing message (`}`, `>`) or list (`]`) delimiters align with their
    // opening line.
    rule(node_is(&["}", ">", "]"]), Anchor::ParentBol, Offset::Lvl(0)),
    // Top-level fields and comments sit at column 0.
    rule(parent_is(&["document"]), Anchor::Column0, Offset::Lvl(0)),
    // Adjacent multi-line string literals (`"a"\n"b"`): align with a
    // standalone opening string, or indent one level past an inline `key: "a"`.
    rule(
        parent_is(&["scalar_value"]),
        Anchor::Fn(scalar_value_anchor),
        Offset::Cols(0),
    ),
    // Message bodies (`{ ... }`, `< ... >`), lists (`[ ... ]`), and values
    // continuing a field on a new line (`field:\n  "value"`) indent one level.
    rule(
        parent_is(&[
            "message_value",
            "message_list",
            "scalar_list",
            "message_field",
            "scalar_field",
        ]),
        Anchor::ParentBol,
        Offset::Lvl(1),
    ),
    rule(Matcher::Always, Anchor::ParentBol, Offset::Lvl(1)),
];

/// Anchor for adjacent string literals inside a `scalar_value`.
fn scalar_value_anchor(site: &Site, cx: &Cx) -> Option<usize> {
    let val = site.parent;
    let base = cx.bol_column(val.start_byte());
    if cx.standalone(val) {
        Some(base)
    } else {
        Some(base + cx.opts.offset)
    }
}

/// Recover indentation in incomplete textproto buffers by matching `{`, `<`,
/// and `[` tokens opened before the current line.
fn recover_delimiters(cx: &Cx) -> Option<usize> {
    let limit = cx.start;
    let mut stack: Vec<(usize, &'static str)> = Vec::new();
    collect_open_delims(cx.root, limit, &mut stack);
    let &(open_byte, _) = stack.last()?;
    // Only take over when an error precedes or surrounds this line.
    if !has_error_before(cx, cx.root, cx.text.line_end(cx.line)) {
        return None;
    }
    let base = cx.bol_column(open_byte);
    let closing = !cx.blank && matches!(cx.smallest_at(cx.bol).kind(), "}" | ">" | "]");
    Some(if closing { base } else { base + cx.opts.offset })
}

fn collect_open_delims(node: Node, limit: usize, stack: &mut Vec<(usize, &'static str)>) {
    let mut cursor = vec![node];
    while let Some(n) = cursor.pop() {
        if n.start_byte() >= limit {
            continue;
        }
        if n.child_count() == 0 {
            if n.end_byte() <= limit {
                match n.kind() {
                    "{" => stack.push((n.start_byte(), "}")),
                    "<" => stack.push((n.start_byte(), ">")),
                    "[" => stack.push((n.start_byte(), "]")),
                    "}" | ">" | "]"
                        if stack.last().is_some_and(|&(_, close)| close == n.kind()) =>
                    {
                        stack.pop();
                    }
                    _ => {}
                }
            }
            continue;
        }
        // Skip complete, error-free subtrees that end before `limit`.
        if !n.has_error() && n.end_byte() <= limit {
            continue;
        }
        let kids: Vec<Node> = children(n).collect();
        for c in kids.into_iter().rev() {
            cursor.push(c);
        }
    }
}

fn has_error_before(cx: &Cx, node: Node, pos: usize) -> bool {
    let mut todo = vec![node];
    while let Some(n) = todo.pop() {
        if !n.has_error() || n.start_byte() >= pos {
            continue;
        }
        if n.is_error() || n.is_missing() {
            return true;
        }
        todo.extend(cx.kids_before(n, pos));
    }
    false
}
