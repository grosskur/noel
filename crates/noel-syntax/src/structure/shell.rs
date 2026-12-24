//! Shell syntax that can survive the loss of its tree-sitter node.

use noel_text::Text;
use std::borrow::Cow;
use tree_sitter::Node;

/// A bare redirect can be parsed as two '<' tokens. A missing
/// terminator can likewise leave the later lines outside the heredoc
/// node, in particular if the start of a line matches the delimiter.
/// Shell mode keeps such lines literal through the exact closing word.
pub(crate) fn damaged_heredoc(t: &Text, root: Node, start: usize) -> bool {
    damaged_heredoc_start(t, root, start).is_some()
}

/// The opening newline, even if the parser omitted the body.
pub(crate) fn damaged_heredoc_start(t: &Text, root: Node, start: usize) -> Option<usize> {
    damaged_heredoc_fences(t, root, start, false).map(|(lo, _)| lo)
}

/// A scan from the opener also needs the newline after the exact
/// terminator. Indentation only needs to know what encloses point.
pub(super) fn damaged_heredoc_fences(
    t: &Text,
    root: Node,
    start: usize,
    find_end: bool,
) -> Option<(usize, Option<usize>)> {
    if !root.has_error() || start <= t.point_min() {
        return None;
    }
    let line = t.line_of(start);
    for l in (0..line).rev().take(crate::indent::ROOT_LOOKBACK) {
        let bol = t.line_start(l);
        if bol < t.point_min() {
            break;
        }
        let text: Cow<'_, str> = t.slice(bol..t.line_end(l)).into();
        let Some((before, after)) = text.split_once("<<") else {
            continue;
        };
        if after.starts_with('<') {
            continue;
        }
        let at = bol + before.len();
        let Some(node) = root.descendant_for_byte_range(at, at) else {
            continue;
        };
        if !(node.kind() == "<<" || (before.trim().is_empty() && node.kind() == "<")) {
            continue;
        }
        let strip = after.starts_with('-');
        let word = after.strip_prefix('-').unwrap_or(after).trim_start();
        // An unquoted variable reference does not establish a
        // syntax-table fence, unlike a quoted dollar sign.
        if word.starts_with('$') {
            return None;
        }
        let delimiter = word
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_matches(['\'', '"']);
        if delimiter.is_empty() {
            continue;
        }
        let lo = t.line_end(l);
        let limit = if find_end {
            t.line_of(t.point_max()) + 1
        } else {
            line
        };
        for body in l + 1..limit {
            let content: Cow<'_, str> = t.slice(t.line_start(body)..t.line_end(body)).into();
            let content = if strip {
                content.trim_start_matches('\t')
            } else {
                &content
            };
            if content == delimiter {
                let end = t.line_end(body);
                if body < line && !(find_end && end + 1 == start) {
                    return None;
                }
                return Some((lo, (end < t.point_max()).then_some(end + 1)));
            }
        }
        return Some((lo, None));
    }
    None
}
