//! What the oracle Emacs's c-ts-common gives the modes built on it,
//! java-ts-mode and c++-ts-mode: its idea of a node that starts its
//! line, and its baseline rule, which indents whatever a mode's own
//! rules don't reach.

use tree_sitter::Node;

use super::rules::Site;
use super::{Cx, children};

/// How the baseline rule indents what is in parentheses or brackets
/// (`c-ts-common-list-indent-style`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Lists {
    /// Lined up after the opening bracket, which the closing one lines
    /// up with.
    Align,
    /// A level in from the line the list starts on, which the closing
    /// bracket lines up with.
    Simple,
}

/// c-ts-common's idea of a node that starts its line: only blanks, and
/// perhaps a `.`, before it. A node on a line that starts with `.`, as a
/// continued method call does, counts too, from the `.`. The position to
/// line up with, if it does.
pub(super) fn standalone(cx: &Cx, node: Node) -> Option<usize> {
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
pub(super) fn standalone_from(cx: &Cx, node: Node) -> Option<usize> {
    let mut n = Some(node);
    while let Some(a) = n {
        if let Some(pos) = standalone(cx, a) {
            return Some(cx.column(pos));
        }
        n = a.parent();
    }
    None
}

/// The largest node that starts at `pos` and isn't the root, as treesit
/// finds the node a line starts with.
pub(super) fn largest_at<'a>(cx: &Cx<'a>, pos: usize) -> Option<Node<'a>> {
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

/// The largest node that starts at the first non-blank character of the
/// nearest non-blank line before this one.
pub(super) fn prev_line_node<'a>(cx: &Cx<'a>) -> Option<Node<'a>> {
    largest_at(cx, cx.first_nonblank(cx.prev_nonblank_line()?))
}

/// The column of the named sibling before the line that starts its line.
/// On a blank line, where c-ts-common signals an error, from the last
/// named child of the parent before the line.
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

/// c-ts-common's baseline rule. It matches kinds with unanchored
/// regexps, so its brackets are any token with the bracket in it and
/// `comment` says which kinds its regexp for comments matches.
pub(super) fn baseline(
    s: &Site,
    cx: &Cx,
    lists: Lists,
    comment: fn(Node) -> bool,
) -> Option<usize> {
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
        let open = first?;
        let mut sibling = parent.named_child(0);
        while let Some(c) = sibling
            && comment(c)
        {
            sibling = c.next_named_sibling();
        }
        if kind_has(node, &[')', ']']) {
            return match lists {
                Lists::Align => Some(cx.column(open.start_byte())),
                Lists::Simple => standalone_from(cx, parent),
            };
        }
        if let (Some(n), Some(f)) = (node, sibling)
            && n.id() == f.id()
        {
            return match lists {
                Lists::Align => Some(cx.column(open.start_byte()) + 1),
                Lists::Simple => Some(standalone_from(cx, parent)? + offset),
            };
        }
        return prev_standalone_sibling(s, cx)
            .or_else(|| sibling.map(|f| cx.column(f.start_byte())))
            .or(Some(cx.current()));
    }
    // What braces hold lines up with the first thing in them, from the
    // second on.
    if kind_has(first, &['{'])
        && let Some(n) = node
        && n.prev_named_sibling().is_some()
    {
        let named = parent.named_child(0)?;
        return if comment(named) {
            Some(standalone_from(cx, parent)? + offset)
        } else {
            Some(cx.column(named.start_byte()))
        };
    }
    // Nothing at the top level is indented, the preprocessor's
    // conditionals around it aside.
    if let Some(n) = node {
        let mut up = n.parent();
        while let Some(p) = up
            && p.kind().contains("preproc")
        {
            up = p.parent();
        }
        if up.is_some_and(|p| p.id() == cx.root.id()) {
            return Some(0);
        }
    }
    Some(standalone_from(cx, parent)? + offset)
}
