//! Interactive shell indentation at a redirect or an unfinished here document.

use super::{Cx, Indentation};
use crate::indent::ROOT_LOOKBACK;

/// A missing terminator can leave the closing brace inside the literal.
/// The shell indenter still tries to pair that brace with a balanced
/// expression in the preceding command, e.g. a quoted parameter or
/// a parameter expansion.
fn virtual_close(cx: &Cx, redirect: usize) -> Option<Indentation> {
    let mut anchor = None;
    for l in (0..redirect).rev().take(ROOT_LOOKBACK) {
        let at = cx.first_nonblank(l);
        if at < cx.text.point_min() {
            break;
        }
        let line = cx.text.slice_string(at..cx.text.line_end(l));
        if line.starts_with('#') {
            continue;
        }
        if line.ends_with('{') {
            return anchor.map(Indentation::Column);
        }
        if line.contains('"') || line.contains("${") && line.contains('}') {
            anchor = Some(cx.column(at));
        }
    }
    None
}

pub(super) fn indent(cx: &Cx) -> Option<Indentation> {
    let t = cx.text;
    let prev = cx.prev_nonblank_line()?;
    let at = cx.first_nonblank(prev);
    let token = cx.smallest_at(at);
    let close = cx.starts_with("}");
    // The marker itself belongs to the literal. After it the anchor
    // is the command with the redirect, not the marker at column zero.
    if token.kind() == "heredoc_end" && !cx.starts_with(")") {
        let redirect = token.parent()?;
        if redirect.kind() == "heredoc_redirect" && redirect.end_byte() == t.line_end(prev) {
            if close {
                if cx.smallest_at(cx.bol).kind() != "word" {
                    return None;
                }
                let pos = t.char_index(cx.bol) + 2;
                return Some(Indentation::Warning(
                    cx.current() + 1,
                    format!("Warning: smie-indent-virtual at pos {pos} got: nil"),
                ));
            }
            let start = redirect.start_position().row;
            let col = if start > 0
                && (0..start)
                    .rev()
                    .take(ROOT_LOOKBACK)
                    .all(|l| cx.is_blank_line(l) || cx.has_at(cx.first_nonblank(l), "#"))
            {
                0
            } else {
                cx.bol_column(redirect.start_byte())
            };
            return Some(Indentation::Column(col));
        }
    }
    let end = t.line_end(prev);
    if t.char_before(end) == Some('<')
        && t.char_before(end.saturating_sub(1)) != Some('<')
        && cx.smallest_at(end - 1).kind() == "<"
    {
        return Some(Indentation::Column(cx.column(at)));
    }
    // The shell syntax table ignores a closing brace after a comment
    // marker, even if the expansion parser paired it.
    if t.char_at(at) == Some('#')
        && !close
        && token.kind() != "comment"
        && let Some(exp) = crate::up::chain(cx.root, token).find(|n| n.kind() == "expansion")
    {
        return Some(Indentation::Column(cx.column(exp.start_byte() + 2)));
    }
    if !cx.root.has_error() {
        return None;
    }
    if close {
        if let Some(start) = crate::structure::shell::damaged_heredoc_start(t, cx.root, cx.start) {
            return virtual_close(cx, t.line_of(start));
        }
        return None;
    }
    // A bare variable is a redirection operand to the syntax table,
    // even when the grammar parsed the following lines as literal text.
    let raw = t.slice_string(at..end);
    if let Some((head, word)) = raw.split_once("<<")
        && word.trim_start().starts_with('$')
        && cx.smallest_at(at + head.len()).kind() == "<<"
    {
        let col = if let Some(l) = (0..prev)
            .rev()
            .take(ROOT_LOOKBACK)
            .find(|&l| !cx.is_blank_line(l))
        {
            if t.char_before(t.line_end(l)) == Some('{') {
                cx.column(t.line_end(l))
            } else if t.char_at(cx.first_nonblank(l)) == Some('#') {
                0
            } else {
                cx.column(at)
            }
        } else {
            cx.column(at)
        };
        return Some(Indentation::Column(col));
    }
    if token.kind() == "heredoc_body"
        && token.prev_sibling().is_some_and(|word| {
            word.kind() == "heredoc_start" && t.char_at(word.start_byte()) == Some('$')
        })
    {
        return Some(Indentation::Column(cx.column(at)));
    }
    None
}
