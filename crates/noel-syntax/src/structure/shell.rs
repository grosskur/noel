//! Shell syntax that can survive the loss of its tree-sitter node.

use noel_text::Text;
use std::borrow::Cow;
use tree_sitter::Node;

/// A bare redirect can be parsed as two '<' tokens. A missing
/// terminator can likewise leave the later lines outside the heredoc
/// node, in particular if the start of a line matches the delimiter.
/// Shell mode keeps such lines literal through the exact closing word.
pub(crate) fn damaged_heredoc(t: &Text, root: Node, start: usize) -> bool {
    if !root.has_error() || start <= t.point_min() {
        return false;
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
        let delimiter = word
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_matches(['\'', '"']);
        if delimiter.is_empty() {
            continue;
        }
        for body in l + 1..line {
            let content: Cow<'_, str> = t.slice(t.line_start(body)..t.line_end(body)).into();
            let content = if strip {
                content.trim_start_matches('\t')
            } else {
                &content
            };
            if content == delimiter {
                return false;
            }
        }
        return true;
    }
    false
}
