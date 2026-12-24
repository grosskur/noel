//! Interactive shell indentation while a case clause is being typed.

use super::{Cx, Indentation, ROOT_LOOKBACK, keyword};
use crate::up::chain;

/// When a case header is broken the parser may treat the last
/// closing quote as an opener and take in the following clauses.
/// A quoted word immediately below then starts with an unmatched
/// delimiter. Otherwise the apparent opener supplies the column.
pub(super) fn damaged_header(cx: &Cx) -> Option<Indentation> {
    let prev = cx.prev_nonblank_line()?;
    let t = cx.text;
    let at = cx.first_nonblank(prev);
    let end = t.line_end(prev);
    if cx.has_at(at, "case ") {
        let line = t.slice_string(at..end);
        let q = line.rfind('"')?;
        let start = at + q;
        if line.matches('"').count().is_multiple_of(2)
            && chain(
                cx.root,
                cx.root.descendant_for_byte_range(start, start + 1)?,
            )
            .any(|n| n.kind() == "string" && n.start_byte() == start && n.end_byte() > end)
        {
            if cx.starts_with("\"") {
                let lo = t.char_index(cx.start) + 1;
                let hi = t.char_index(cx.bol) + 2;
                return Some(Indentation::Warning(
                    0,
                    format!("SMIE Error: (scan-error \"No more list to move across\" {lo} {hi})"),
                ));
            }
            let rest = &line[q + 1..];
            let col = if let Some(body) = rest.trim_end().strip_suffix(" in") {
                cx.column(start + 1 + body.len() + 1)
                    + if body.trim_end().ends_with(";;") {
                        0
                    } else {
                        cx.opts.offset
                    }
            } else {
                cx.column(start + 1 + rest.len() - rest.trim_start().len())
            };
            return Some(Indentation::Column(col));
        }
    }
    if cx.starts_with(";;")
        && cx.smallest_at(cx.bol).kind() == "string_content"
        && t.slice_string(at..end).contains("\")")
        && let Some(open) = super::preceding(cx, prev)
        && cx.has_at(cx.first_nonblank(open), "case ")
    {
        return Some(Indentation::Column(
            cx.column(cx.first_nonblank(open) + "case ".len()),
        ));
    }
    if cx.blank && cx.has_at(at, "esac") && cx.smallest_at(at).kind() == "string_content" {
        for l in (0..prev).rev().take(ROOT_LOOKBACK) {
            let first = cx.first_nonblank(l);
            if cx.has_at(first, "case ") {
                let head = t.slice_string(first..t.line_end(l));
                let (_, tail) = head.split_once(')')?;
                let open = first + head.len() - tail.len() + tail.find('"')?;
                if cx.smallest_at(open).parent().is_some_and(|p| p.is_error()) {
                    return Some(Indentation::Column(cx.column(open + 1)));
                }
                break;
            }
        }
    }
    None
}

pub(super) fn continuation(cx: &Cx, prev: usize, line: &str, next: &str) -> Option<Indentation> {
    let at = cx.first_nonblank(prev);
    let base = cx.column(at);
    let offset = cx.opts.offset;
    let column = |n| Some(Indentation::Column(n));
    let leaf = cx.smallest_at(at);
    if line
        .strip_prefix("case")
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| ".,!?:@~".contains(c)))
    {
        return column(base + offset);
    }
    if keyword(next, "esac") || line.is_empty() {
        return None;
    }
    if next.starts_with(')') {
        // The pattern itself may have been split from its closing
        // parenthesis, including after a ;; on the same line.
        if line
            .split_once(";;")
            .is_some_and(|(_, tail)| !tail.trim().is_empty())
            && let Some(item) = chain(cx.root, cx.smallest_at(cx.bol))
                .find(|n| n.kind() == "case_item" && n.start_byte() < cx.start)
        {
            return column(cx.column(item.start_byte()).saturating_sub(1));
        }
        // A stray closing parenthesis after a multiline shell word.
        if leaf.kind() == "string_content"
            && line.contains('"')
            && !line.ends_with('$')
            && cx.root.has_error()
        {
            return column(cx.line_indent(leaf.parent()?.start_position().row) + offset);
        }
    }
    if line.ends_with(";;") || line.ends_with(";&") {
        // A command or its quoted argument can span several lines.
        // The separator returns to the pattern's indentation.
        let end = at + line.len() - 1;
        if let Some(item) = chain(cx.root, cx.smallest_at(end)).find(|n| n.kind() == "case_item")
            && item.start_position().row < prev
        {
            return column(cx.column(item.start_byte()));
        }
    }
    if !cx.root.has_error() && !line.contains(" esac") {
        return None;
    }
    if keyword(line, "case") {
        if leaf.kind() == "string_content" {
            return column(cx.bol_column(leaf.start_byte()));
        }
        if let Some(body) = line.strip_suffix(" in")
            && (body.contains(";;") || body.contains(')'))
            && !body.contains('(')
        {
            return column(cx.column(at + body.len() + 1));
        }
    }
    if let Some((key, body)) = line.split_once(')') {
        if key.is_empty()
            && body.starts_with(char::is_alphanumeric)
            && !line.contains(";;")
            && super::preceding(cx, prev).is_none_or(|l| cx.has_at(cx.first_nonblank(l), "#"))
            && leaf.parent().is_some_and(|n| n.is_error())
        {
            return column(base + 1);
        }
        if !key.is_empty()
            && !key.contains(['(', ' ', '\t'])
            && !line.ends_with(";;")
            && !keyword(body.trim_start(), "esac")
            && (chain(cx.root, leaf).any(|n| n.kind() == "case_item")
                || (0..prev)
                    .rev()
                    .take(ROOT_LOOKBACK)
                    .take_while(|&l| !cx.has_at(cx.first_nonblank(l), "esac"))
                    .any(|l| cx.smallest_at(cx.first_nonblank(l)).kind() == "case"))
        {
            if body.matches('"').count() % 2 == 1 {
                return Some(Indentation::Keep);
            }
            return column(if body.trim().is_empty() {
                base + offset
            } else {
                cx.column(at + line.len() - body.trim_start().len())
            });
        }
    }
    // An incomplete pattern is already an indentation anchor, even
    // when it has no closing parenthesis and no case_item node yet.
    if cx.blank
        && !keyword(line, "case")
        && !line.contains([')', '(', '"', '\''])
        && (leaf.kind() == "extglob_pattern"
            || chain(cx.root, leaf).any(|n| n.kind() == "case_statement" && n.has_error()))
    {
        return column(base);
    }
    None
}
