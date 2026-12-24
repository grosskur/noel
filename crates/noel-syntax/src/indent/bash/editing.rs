//! Shell editing uses SMIE-style command and operator alignment. In
//! particular the ends of commands matter even when splitting one has
//! left the rest of a compound statement outside its syntax node.

use std::borrow::Cow;

use super::{Cx, Indentation, children, generic};
use crate::indent::ROOT_LOOKBACK;

mod case;
mod condition;

/// A missing closer leaves trailing whitespace outside the block in
/// the syntax tree. Look back through comments to the last statement.
fn trailing_body(cx: &Cx) -> Option<Indentation> {
    let line = cx.prev_nonblank_line()?;
    let n = cx.smallest_at(cx.first_nonblank(line));
    for parent in crate::up::chain(cx.root, n) {
        if !parent.has_error() || parent.end_byte() > cx.start {
            continue;
        }
        let body = matches!(parent.kind(), "do_group" | "if_statement");
        if !body && !parent.is_error() && parent.kind() != "case_statement" {
            continue;
        }
        let prev = cx.kids_before(parent, cx.start);
        if let Some(cmd) = prev.iter().rev().find(|n| !n.is_extra() && !n.is_missing())
            && (cmd.kind() == "case_item" || (body && cmd.is_named() && cx.standalone(*cmd)))
            && !cx.has_at(cmd.start_byte(), "}")
        {
            return Some(Indentation::Column(cx.column(cmd.start_byte())));
        }
        if parent.is_error() && prev.iter().any(|n| n.kind() == "\"") {
            return Some(Indentation::Keep);
        }
    }
    None
}

/// When the tree loses the compound statement, it retains the shell
/// tokens and the individual commands as children of an ERROR. Work
/// from those anchors before falling back to the enclosing braces.
pub(super) fn recover(cx: &Cx) -> Option<Indentation> {
    let leaf = cx.smallest_at(cx.bol);
    if leaf.is_error() && leaf.start_byte() < cx.start && cx.has_at(leaf.start_byte(), "'") {
        return Some(Indentation::Keep);
    }
    if cx.blank
        && let Some(ind) = trailing_body(cx)
    {
        return Some(ind);
    }
    let error = crate::up::chain(cx.root, leaf).find(|n| {
        n.is_error()
            || n.kind() == "if_statement"
                && n.has_error()
                && n.child_count() > 0
                && n.child(n.child_count() - 1).is_some_and(|n| n.is_missing())
    })?;
    let prev = cx.kids_before(error, cx.start);
    let last = prev.iter().rev().find(|n| !n.is_extra())?;
    let find = |kind: &str| prev.iter().rev().find(|n| n.kind() == kind);
    let test = find("test_command");
    let close = cx.starts_with("}");
    if let Some(open) = find("then")
        && let Some(test) = test
        && let Some(paren) = find("(")
        && paren.start_byte() > open.start_byte()
        && cx.blank
    {
        return Some(Indentation::Column(cx.column(test.start_byte())));
    }

    // An unfinished quoted argument or here document can absorb the
    // rest of the buffer. Keep literal data, including blank lines.
    // A leading brace still triggers a virtual-indent calculation.
    // A prefix of the delimiter ("END." for "END") is not a shell
    // terminator even when the incremental tree has closed the node.
    let partial_end = last.kind() == "word"
        && last.prev_sibling().is_some_and(|n| {
            n.kind() == "redirected_statement"
                && n.end_byte() == last.start_byte()
                && children(n).any(|c| c.kind() == "heredoc_redirect")
        });
    if find("\"").is_some()
        || last.kind() == "heredoc_body"
        || find("heredoc_start").is_some()
        || partial_end
    {
        if !close && !cx.starts_with(")") {
            return Some(Indentation::Keep);
        }
        if let Some(test) = test {
            return Some(Indentation::Column(cx.column(test.start_byte())));
        }
        let pos = cx.text.char_index(cx.bol) + 2;
        return Some(Indentation::Warning(
            cx.current() + 1,
            format!("Warning: smie-indent-virtual at pos {pos} got: noindent"),
        ));
    }
    if let Some(item) = find("case_item") {
        let next: Cow<'_, str> = cx.text.slice(cx.bol..cx.text.line_end(cx.line)).into();
        if keyword(&next, "esac") {
            return find("case").map(|n| Indentation::Column(cx.column(n.start_byte())));
        }
        let anchor = if last.start_byte() >= item.end_byte() {
            last
        } else {
            item
        };
        return Some(Indentation::Column(cx.column(anchor.start_byte())));
    }
    if test.is_some()
        && find("then").is_none()
        && last.kind() == "command"
        && cx.standalone(*last)
        && cx.blank
    {
        return Some(Indentation::Column(cx.column(last.start_byte())));
    }
    if let Some(then) = find("then")
        && last.start_byte() > then.start_byte()
        && (matches!(last.kind(), "command" | "pipeline" | "list")
            || close && find(")").is_some_and(|n| n.start_byte() > then.start_byte()))
    {
        if close {
            // With no fi, a quoted shell word or a test is the last
            // paired expression that can anchor the mismatched brace.
            for cmd in prev.iter().filter(|n| n.start_byte() > then.start_byte()) {
                if cmd.kind() == "command"
                    && let Some(arg) = children(*cmd).rev().find(|n| n.kind() == "string")
                {
                    // A closing keyword between the command and its
                    // argument is also visible to the shell lexer.
                    let anchor = children(*cmd).find(|n| {
                        n.kind() == "word"
                            && n.start_byte() < arg.start_byte()
                            && cx.text.slice(n.start_byte()..n.end_byte()) == "fi"
                    });
                    return Some(Indentation::Column(anchor.map_or_else(
                        || cx.column(cmd.start_byte()) + cx.opts.offset,
                        |n| cx.column(n.start_byte()),
                    )));
                }
            }
            let anchor = test.or_else(|| find("{")).or_else(|| find("if"))?;
            return Some(Indentation::Column(if anchor.kind() == "{" {
                cx.bol_column(anchor.start_byte())
            } else {
                cx.column(anchor.start_byte())
            }));
        }
        let next: Cow<'_, str> = cx.text.slice(cx.bol..cx.text.line_end(cx.line)).into();
        if !keyword(&next, "fi") && cx.standalone(*last) && !cx.has_at(last.start_byte(), "}") {
            return Some(Indentation::Column(cx.column(last.start_byte())));
        }
    }
    // A missing terminator can hide the function's own closing
    // brace. Past the first command, line up after the open brace.
    if let Some(brace) = find("{")
        && last.start_byte() > brace.start_byte()
        && cx.standalone(*last)
        && matches!(
            last.kind(),
            "declaration_command" | "command" | "variable_assignment" | "if_statement"
        )
        && crate::up::chain(cx.root, leaf).any(|n| {
            n.kind() == "redirected_statement"
                && n.start_byte() == cx.bol
                && children(n).any(|r| r.kind() == "heredoc_redirect")
        })
    {
        return Some(Indentation::Column(if last.kind() == "command" {
            cx.column(last.start_byte())
        } else {
            cx.column(brace.end_byte())
        }));
    }
    if find("do").is_some() && last.kind() == "pipeline" {
        return Some(Indentation::Column(cx.column(last.start_byte())));
    }
    None
}

/// A shell keyword, followed by a word boundary.
fn keyword(line: &str, word: &str) -> bool {
    line.strip_prefix(word).is_some_and(|rest| {
        rest.is_empty() || rest.starts_with([' ', '\t', ';', '(', ')', '|', '&'])
    })
}

/// Remove a trailing comment, keeping hashes in the middle of a word
/// or inside a parameter expansion.
fn code<'a>(cx: &Cx, first: usize, line: &'a str) -> &'a str {
    let end = line.match_indices('#').find(|&(i, _)| {
        (i == 0 || line[..i].ends_with([' ', '\t', ';', '|', '&']))
            && cx.smallest_at(first + i).kind() == "comment"
    });
    line[..end.map_or(line.len(), |(i, _)| i)].trim_end()
}

pub(super) fn indent(cx: &Cx) -> Option<Indentation> {
    let prev = cx.prev_nonblank_line()?;
    let at = cx.first_nonblank(prev);
    let raw: Cow<'_, str> = cx.text.slice(at..cx.text.line_end(prev)).into();
    let line = code(cx, at, &raw);
    let next: Cow<'_, str> = cx.text.slice(cx.bol..cx.text.line_end(cx.line)).into();
    if line.is_empty() {
        if next.starts_with('#') && !raw.starts_with("#!") {
            return Some(Indentation::Column(cx.column(at)));
        }
        if cx.blank && (raw.starts_with("#!") || at == cx.text.point_min()) {
            return Some(Indentation::Column(0));
        }
        return None;
    }
    let base = cx.column(at);
    let level = cx.opts.offset;
    let col = |suffix: &str| cx.column(at + line.len() - suffix.len());
    let column = |n| Some(Indentation::Column(n));
    let close = next.starts_with([')', '}', ']']);
    let case = generic::inside(cx, &["case_statement", "case_item"]).is_some();

    if next.starts_with('|') || next.starts_with("&&") {
        return column(level + cx.current());
    }
    if let Some(sub) = generic::inside(cx, &["subshell"]) {
        let start = sub.start_byte();
        if start > cx.text.point_min()
            && cx
                .text
                .char_before(start)
                .is_some_and(|c| c.is_alphanumeric())
        {
            if next.starts_with(')') {
                return column(cx.column(start));
            }
            if line.ends_with('{') && sub.start_position().row == prev {
                return column(cx.column(start) + level);
            }
        }
    }
    if next.starts_with(')')
        && cx
            .smallest_at(cx.bol)
            .parent()
            .is_some_and(|n| n.is_error())
        && let Some(parent) = generic::inside(cx, &["if_statement"])
        && let Some(test) = children(parent).find(|n| n.kind() == "test_command")
    {
        return column(cx.column(test.start_byte()));
    }
    if line.ends_with("<<") {
        return column(base);
    }
    if keyword(&next, "do")
        && let Some(group) = generic::inside(cx, &["do_group"])
    {
        return column(cx.bol_column(group.start_byte()));
    }

    // In an incomplete function the grammar can lose the definition
    // entirely. The body opener still belongs to the signature.
    if line.ends_with("()") && next.starts_with(['{', '(']) {
        return column(base);
    }
    if !case && cx.root.has_error() {
        let head = line.strip_suffix('{').map(str::trim_end).unwrap_or(line);
        let stray = head.ends_with(')') && head.matches(')').count() > head.matches('(').count();
        if stray && line.ends_with('{') && !unclosed_paren(cx, prev) {
            // SMIE would try to indent the unmatched closer relative
            // to itself. Report its diagnostic without recursing.
            return Some(nesting_error(false));
        }
        if stray
            && !close
            && !head.contains(['"', '\''])
            && !line.contains('{')
            && !line.contains(';')
            && !line.starts_with("fi")
            && !cx.text.chars_before(at).any(|(_, c)| c == '(')
        {
            let end = at + head.len();
            let pos = cx.text.char_index(end) + 1;
            return Some(Indentation::Warning(
                cx.column(end),
                format!("Warning: smie-indent-virtual at pos {pos} got: nil"),
            ));
        }
    }
    // A parameter expansion is delimited by braces but the closing
    // brace aligns to the shell word containing the dollar sign.
    if let Some((start, tail)) = line.rsplit_once("${")
        && !tail.contains('}')
    {
        let word = start.rsplit([' ', '\t', ';']).next().unwrap_or("");
        let open = at + start.len();
        return column(if next.starts_with('}') {
            cx.column(open - word.len())
        } else if tail.is_empty() {
            base + level
        } else {
            col(tail.trim_start())
        });
    }
    if line.ends_with('$') && next.starts_with('{') {
        return column(base);
    }
    if keyword(line, "case") {
        if keyword(&next, "in") || keyword(&next, "esac") {
            return column(base);
        }
        let subject = line[4..].trim_start();
        if subject.is_empty() || line.ends_with(" in") || subject.starts_with('(') {
            return column(base + level);
        }
        if !subject.contains(')') {
            return column(col(subject));
        }
    }
    if case {
        if line.ends_with(";;") || line.ends_with(";&") {
            if !keyword(&next, "esac") {
                return column(base);
            }
        } else if let Some((_, body)) = line.split_once(')') {
            let body = body.trim_start();
            return column(if body.is_empty() {
                base + level
            } else {
                col(body)
            });
        } else if next.contains(')') {
            return column(base);
        }
    }
    if keyword(line, "for") && !line.ends_with("; do") && !line.starts_with("for (") {
        if keyword(&next, "do") || keyword(&next, "in") {
            return column(base);
        }
        let words = line.split_once(" in ").map(|(_, tail)| tail.trim_start());
        if !line.contains("; do ") {
            return column(words.map_or(base + level, col));
        }
    }
    if !close
        && !["fi", "then", "elif", "else", "done", "esac"]
            .iter()
            .any(|word| keyword(&next, word))
    {
        let first = line
            .rsplit_once('{')
            .map_or(line, |(_, body)| body.trim_start());
        if keyword(first, "if") || keyword(first, "elif") {
            let test = first
                .trim_start_matches("elif")
                .trim_start_matches("if")
                .trim_start();
            let anchor = col(first);
            if let Some((_, body)) = test.split_once(';')
                && keyword(body.trim_start(), "then")
            {
                let body = body.trim_start()[4..].trim_start();
                if body.is_empty() {
                    return column(anchor + level);
                }
                if !body.starts_with(['(', '{']) {
                    return column(col(body));
                }
            } else if test.is_empty() {
                return column(anchor + level);
            } else if test.starts_with('[') && !test.contains(']') {
                // Within a well-formed test the expression rules align
                // operands. A missing bracket leaves the test hanging.
                if !next.contains(']') && !next.starts_with('[') {
                    return column(if first == line {
                        anchor + level
                    } else {
                        col(test) + 1
                    });
                }
            } else if cx.root.has_error() && !test.starts_with('(') {
                return column(col(test));
            }
        } else if matches!(line, "then" | "else")
            || (line == "do" && generic::inside(cx, &["do_group"]).is_some())
        {
            return column(base + level);
        } else if line == "do" {
            return column(base);
        }
    }
    None
}

/// A line break can destroy the statement that owns the line. The
/// shell's indentation still sees the introducing keyword or operator
/// across the break. Keep these anchors separate from formatter rules.
pub(super) fn continuation(cx: &Cx) -> Option<Indentation> {
    if cx.root.has_error()
        && let Some(ind) = case::damaged_header(cx)
    {
        return Some(ind);
    }
    if generic::inside(cx, super::TABLE.keep).is_some() {
        return None;
    }
    let prev = cx.prev_nonblank_line()?;
    let at = cx.first_nonblank(prev);
    let t = cx.text;
    let raw: Cow<'_, str> = t.slice(at..t.line_end(prev)).into();
    let line = code(cx, at, &raw);
    let next: Cow<'_, str> = t.slice(cx.bol..t.line_end(cx.line)).into();
    let column = |col| Some(Indentation::Column(col));
    let base = cx.column(at);
    let level = cx.opts.offset;
    let first = |p| super::skip_blanks(t, p).min(t.line_end(prev));
    let damaged = cx.root.has_error();
    // A row of unmatched closers uses the virtual column after the
    // last closer, even if a split left it looking like a case arm.
    if damaged && line.len() > 1 && line.bytes().all(|c| c == b')') && !unclosed_paren(cx, prev) {
        let end = at + line.len();
        let pos = t.char_index(end) + 1;
        return Some(Indentation::Warning(
            cx.column(end),
            format!("Warning: smie-indent-virtual at pos {pos} got: nil"),
        ));
    }
    if damaged
        && next.trim_end() == ")"
        && let Some(ind) = loop_closer(cx, prev)
    {
        return Some(ind);
    }
    if damaged
        && line == ")"
        && let Some(Indentation::Column(_)) = loop_closer(cx, prev.saturating_sub(1))
    {
        let before = previous_command(cx, prev.checked_sub(1)?)?;
        return column(cx.line_indent(before));
    }
    if let Some(ind) = case::continuation(cx, prev, line, &next) {
        return Some(ind);
    }
    if let Some(col) = condition::column(cx, prev, line, &next) {
        return column(col);
    }
    if damaged && cx.smallest_at(at).kind() == "string_content" {
        return None;
    }
    // With a missing fi the parser can read a closing brace as a
    // command. Its continuation anchor still applies across comments
    // and blank lines, even if a comment was flush left.
    if damaged
        && line.is_empty()
        && !next.starts_with('}')
        && !keyword(&next, "fi")
        && let Some(last) = previous_command(cx, prev)
    {
        let pos = cx.first_nonblank(last);
        let token = cx.smallest_at(pos);
        if token.kind() == "word"
            && cx.has_at(pos, "}")
            && code(cx, pos, &t.slice_string(pos..t.line_end(last))) == "}"
            && crate::up::ancestors(cx.root, token)
                .any(|n| n.kind() == "if_statement" && n.has_error())
            && let Some(ind) = after_brace(cx, last)
        {
            return Some(ind);
        }
    }
    if next.starts_with('#') && raw.starts_with('#') && !raw.starts_with("#!") {
        return column(base);
    }
    if line == "in" && generic::inside(cx, &["case_statement"]).is_some() && !keyword(&next, "esac")
    {
        return column(base + level);
    }
    if line.ends_with(";;")
        && keyword(line, "case")
        && let Some(start) = line.find(" in ")
        && !keyword(&next, "esac")
    {
        return column(cx.column(first(at + start + 4)) + 1);
    }
    if let Some((_, body)) = line.split_once(')')
        && !body.trim().is_empty()
        && !line.ends_with(";;")
        && generic::inside(cx, &["case_item"]).is_some()
        && !keyword(&next, "esac")
    {
        return column(cx.column(at + line.len() - body.trim_start().len()));
    }
    // The word following an isolated opening bracket stays aligned
    // with its first argument, even if a command split the operand.
    if let Some((prefix, tail)) = line.rsplit_once('[')
        && keyword(prefix.trim_start(), "if")
        && !tail.trim().is_empty()
        && !tail.contains(']')
        && !next.starts_with(']')
        && !next.starts_with('[')
        && !cx.blank
        && !tail.contains(['(', '"', '\''])
        && generic::inside(cx, &["test_command"]).is_some()
    {
        return column(cx.column(first(at + prefix.len() + 1)));
    }
    if let Some(expansion) = generic::inside(cx, &["expansion"])
        && expansion.start_position().row < prev
        && !next.starts_with('}')
    {
        return column(base);
    }
    if line == "}" && !next.starts_with('}') && (damaged || cx.smallest_at(at).kind() == "word") {
        return after_brace(cx, prev);
    }
    if line.ends_with('{') && keyword(line, "fi") && preceding(cx, prev).is_some() {
        return column(level);
    }
    if line.ends_with('[')
        && !keyword(line, "if")
        && !next.starts_with(']')
        && !line.contains("if [")
    {
        return column(base + level);
    }
    if line.starts_with(')')
        && line[1..].starts_with([' ', '\t'])
        && !line.ends_with('{')
        && !next.starts_with('}')
    {
        return column(base);
    }
    if line.ends_with('{')
        && !line.starts_with('[')
        && let Some((_, test)) = line.split_once('[')
        && let Some((before, _)) = test.split_once('"')
        && test
            .strip_suffix('{')
            .is_some_and(|before| before.trim_end().ends_with(']'))
    {
        return column(cx.column(at + line.len() - test.len() + before.len()) + 1);
    }
    if let Some(cond) = generic::inside(cx, &["if_statement"])
        && cond.start_position().row < cx.line
    {
        // For an inline conditional the first keyword is a column
        // anchor. A break right after "if" backs up to the opening
        // brace instead. A body on the same line anchors later lines.
        let start = cond.start_byte();
        let head = t.slice_string(t.bol(start)..start);
        let header = t.slice_string(start..t.line_end(cond.start_position().row));
        if head.trim_end().ends_with('{') && !next.starts_with('}') {
            let anchor = if header.trim_end() == "if" {
                cx.column(t.bol(start) + head.trim_end().len() - 1)
            } else {
                cx.column(start)
            };
            if keyword(&next, "fi") {
                return column(anchor);
            }
            if !header.contains("then ") && !header.contains("then\t") {
                return column(anchor + level);
            }
        }
    }
    // The shell's translated strings start with a dollar sign. In
    // a test their opening quote acts as a virtual indentation site.
    if keyword(line, "if")
        && line.ends_with("then")
        && let Some(quote) = line.find("$\"")
    {
        return column(cx.column(at + quote));
    }
    if let Some((prefix, branch)) = line.split_once(';')
        && !keyword(prefix, "if")
        && !prefix.contains('{')
        && let Some(body) = branch.trim_start().strip_prefix("then")
        && body.starts_with([' ', '\t'])
        && !next.starts_with('}')
    {
        return column(cx.column(at + line.len() - body.trim_start().len()));
    }
    if damaged {
        damaged_continuation(cx, prev, line, &next)
    } else {
        None
    }
}

fn preceding(cx: &Cx, line: usize) -> Option<usize> {
    (0..line)
        .rev()
        .take(ROOT_LOOKBACK)
        .find(|&l| !cx.is_blank_line(l))
}

/// If a split or misspelled 'do' leaves a 'done' unmatched, the
/// continuation is still in the word list of the original 'for'.
fn unfinished_loop(cx: &Cx, prev: usize) -> Option<usize> {
    for l in (0..=prev).rev().take(ROOT_LOOKBACK) {
        let at = cx.first_nonblank(l);
        if at < cx.text.point_min() {
            break;
        }
        let raw = cx.text.slice_string(at..cx.text.line_end(l));
        let line = code(cx, at, &raw);
        if line == "do" || line.ends_with("; do") || line.contains("; do ") {
            return None;
        }
        if keyword(line, "for") {
            let (_, tail) = line.split_once(" in ")?;
            return Some(cx.column(at + line.len() - tail.trim_start().len()));
        }
        if keyword(line, "while") || keyword(line, "until") {
            let (_, test) = line.split_once(' ')?;
            return Some(cx.column(at + line.len() - test.trim_start().len()));
        }
    }
    None
}

/// With a missing 'done', an unmatched ')' falls back to the most
/// recent paired string in the loop. A quoted argument following
/// other arguments aligns to their first column.
fn loop_closer(cx: &Cx, prev: usize) -> Option<Indentation> {
    let mut arg = None;
    for l in (0..=prev).rev().take(ROOT_LOOKBACK) {
        let at = cx.first_nonblank(l);
        if at < cx.text.point_min() {
            break;
        }
        let raw = cx.text.slice_string(at..cx.text.line_end(l));
        let line = code(cx, at, &raw);
        if line.ends_with("; do") {
            if !keyword(line, "for") && !keyword(line, "while") {
                return None;
            }
            if let Some(col) = arg.or_else(|| line.find('"').map(|i| cx.column(at + i) + 1)) {
                return Some(Indentation::Column(col));
            }
            let pos = cx.text.char_index(cx.bol) + 2;
            return Some(Indentation::Warning(
                cx.current() + 1,
                format!("Warning: smie-indent-virtual at pos {pos} got: nil"),
            ));
        }
        if keyword(line, "done") || line.contains(['(', ')']) {
            return None;
        }
        if arg.is_none()
            && let Some((before, _)) = line.split_once('"')
        {
            let (_, rest) = before.split_once([' ', '\t'])?;
            arg = Some(if rest.trim().is_empty() {
                cx.column(at) + cx.opts.offset
            } else {
                cx.column(at + before.len() - rest.trim_start().len())
            });
        }
    }
    None
}

/// A broken line may contain only a fragment of a function header,
/// test or expansion. Here the missing context comes from earlier
/// physical lines rather than a complete compound statement.
fn damaged_continuation(cx: &Cx, prev: usize, line: &str, next: &str) -> Option<Indentation> {
    let t = cx.text;
    let at = cx.first_nonblank(prev);
    let base = cx.column(at);
    let level = cx.opts.offset;
    let column = |col| Some(Indentation::Column(col));
    if (cx.blank || next.starts_with('#'))
        && (keyword(line, "done") || line.is_empty())
        && let Some(col) = unfinished_loop(cx, prev)
    {
        return column(col);
    }
    if line.ends_with("; do")
        && !keyword(line, "for")
        && !keyword(line, "while")
        && !keyword(line, "until")
        && (cx.blank || next.starts_with('#'))
    {
        return column(level);
    }
    if next
        .strip_prefix(')')
        .is_some_and(|rest| rest.trim_start().starts_with('{'))
        && !unclosed_paren(cx, cx.line)
    {
        return Some(nesting_error(false));
    }
    if cx.blank
        && line.matches('"').count() % 2 == 1
        && line
            .split_once('{')
            .is_some_and(|(_, tail)| keyword(tail.trim_start(), "if"))
    {
        return Some(Indentation::Keep);
    }
    if keyword(line, "if") && line.ends_with("then") && next.starts_with('}') {
        return column(cx.column(at + line.find('[')?));
    }
    if next.starts_with('}')
        && keyword(line, "fi")
        && let Some(open) = preceding(cx, prev)
    {
        let p = cx.first_nonblank(open);
        let raw = t.slice_string(p..t.line_end(open));
        if let Some((prefix, tail)) = raw.rsplit_once('(')
            && !tail.contains(')')
        {
            return column(if tail.trim_start().is_empty() {
                cx.column(p)
            } else {
                cx.column(super::skip_blanks(t, p + prefix.len() + 1))
            });
        }
    }
    if !next.starts_with('}') && line.ends_with("))") && !line.contains('(') {
        return column(base);
    }
    if line.ends_with("$=")
        && next.starts_with('{')
        && let Some(open) = preceding(cx, prev)
    {
        let end = t.line_end(open);
        if t.char_before(end) == Some('{') {
            return column(cx.column(end));
        }
    }
    if line.ends_with('$')
        && next.starts_with('{')
        && preceding(cx, prev).is_some_and(|l| cx.has_at(cx.first_nonblank(l), "#"))
        && generic::inside(cx, &["compound_statement"]).is_none()
    {
        return column(0);
    }
    if (next.starts_with("case ") || next.starts_with("for "))
        && !line.contains(['(', ')', '{', ';'])
        && !line.is_empty()
        && !line.ends_with('\\')
        && generic::inside(cx, &["compound_statement", "do_group"]).is_none()
    {
        return column(base);
    }
    if let Some((prefix, tail)) = line.rsplit_once('(')
        && !tail.contains(')')
        && !next.starts_with(')')
        && !tail.trim().is_empty()
        && !tail.contains('{')
        && !line.contains("$((")
        && !matches!(
            cx.smallest_at(at + prefix.len()).kind(),
            "string_content" | "comment"
        )
        && (!cx.blank || !prefix.starts_with("if "))
    {
        if keyword(next, "fi") {
            if (0..prev)
                .rev()
                .take(ROOT_LOOKBACK)
                .any(|l| cx.has_at(cx.first_nonblank(l), "if "))
            {
                return None;
            }
            return column(cx.column(at + prefix.len()));
        }
        // At the beginning of the buffer, a broken subshell inside
        // the first function still hangs from the test above it.
        if next.starts_with('#')
            && let Some(test) = preceding(cx, prev)
            && cx.has_at(cx.first_nonblank(test), "if ")
            && preceding(cx, test).is_some_and(|l| preceding(cx, l).is_none())
            && let Some(bracket) = t
                .slice_string(t.line_start(test)..t.line_end(test))
                .find('[')
        {
            return column(cx.column(t.line_start(test) + bracket));
        }
        if !cx.blank || !tail.starts_with('"') || cx.line == t.line_count() - 1 {
            return column(cx.column(super::skip_blanks(t, at + prefix.len() + 1)));
        }
    }
    if let Some((prefix, tail)) = line.rsplit_once('{')
        && tail.trim() == "if"
        && !prefix.ends_with('$')
    {
        return column(cx.column(at + prefix.len()) + level);
    }
    if !line.is_empty()
        && !next.starts_with('}')
        && !keyword(next, "fi")
        && !(keyword(next, "esac")
            && (0..=prev)
                .rev()
                .take(ROOT_LOOKBACK)
                .take_while(|&l| !cx.has_at(cx.first_nonblank(l), "esac"))
                .any(|l| cx.has_at(cx.first_nonblank(l), "case ")))
        && !next.starts_with(']')
        && let Some(col) = broken_case(cx, prev)
    {
        return column(col);
    }
    if line
        .strip_prefix('}')
        .is_some_and(|rest| rest.trim_start().starts_with("()"))
    {
        return column(base);
    }
    if line.is_empty() || cx.blank || next.starts_with('#') {
        return after_comments(cx, prev);
    }
    None
}

fn previous_command(cx: &Cx, prev: usize) -> Option<usize> {
    (0..=prev)
        .rev()
        .take(ROOT_LOOKBACK)
        .find(|&l| !cx.is_blank_line(l) && cx.text.byte_at(cx.first_nonblank(l)) != Some(b'#'))
}

/// Leading comments and blank lines can hide the last command.
/// Stop at the previous code line, allowing for a split signature.
fn after_comments(cx: &Cx, prev: usize) -> Option<Indentation> {
    let t = cx.text;
    let level = cx.opts.offset;
    let column = |col| Some(Indentation::Column(col));
    let last = previous_command(cx, prev)?;
    let raw = t.slice_string(cx.first_nonblank(last)..t.line_end(last));
    let text = code(cx, cx.first_nonblank(last), &raw);
    let opener = if text.ends_with('(') {
        preceding(cx, last)
    } else {
        None
    };
    let line = opener.unwrap_or(last);
    let header = t.slice_string(cx.first_nonblank(line)..t.line_end(line));
    let signature = code(cx, cx.first_nonblank(line), &header);
    if let Some(sig) = signature.strip_suffix('{')
        && sig.matches(')').count() > sig.matches('(').count()
    {
        if unclosed_paren(cx, line) {
            return column(if opener.is_some() { 2 * level } else { level });
        }
        return Some(nesting_error(
            opener.is_some() && t.line_end(cx.line) < t.point_max() && t.line_count() > cx.line + 2,
        ));
    }
    if opener.is_some() && signature.ends_with('{') {
        return column(cx.column(cx.first_nonblank(line)) + 2 * level);
    }
    if keyword(text, "if") && text.contains(';') && !text.contains("then") && !text.ends_with(']') {
        return column(cx.column(cx.first_nonblank(last) + text.find('[')?));
    }
    if text == "fi"
        && let Some(open) = (0..last)
            .rev()
            .take(ROOT_LOOKBACK)
            .find(|&l| cx.has_at(cx.first_nonblank(l), "if "))
    {
        let header = t.slice_string(cx.first_nonblank(open)..t.line_end(open));
        if header.contains('"') {
            return column(cx.line_indent(open));
        }
    }
    None
}

fn nesting_error(deep: bool) -> Indentation {
    Indentation::Warning(
        0,
        if deep {
            "SMIE Error: (excessive-lisp-nesting 1601)".into()
        } else {
            "SMIE Error: (error \"Lisp nesting exceeds ‘max-lisp-eval-depth’\")".into()
        },
    )
}

/// A closing parenthesis at the left margin can belong to a function
/// signature split over lines, including intervening blank lines.
fn unclosed_paren(cx: &Cx, line: usize) -> bool {
    preceding(cx, line).is_some_and(|l| {
        let raw = cx
            .text
            .slice_string(cx.first_nonblank(l)..cx.text.line_end(l));
        raw.rsplit_once('(')
            .is_some_and(|(_, rest)| !rest.contains(')'))
    })
}

/// In a partially edited case statement, a stray pattern still
/// provides the virtual indentation for the remaining clauses.
fn broken_case(cx: &Cx, prev: usize) -> Option<usize> {
    let mut pattern = None;
    let mut closed = false;
    for l in (0..=prev).rev().take(ROOT_LOOKBACK) {
        let pos = cx.first_nonblank(l);
        let raw: Cow<'_, str> = cx.text.slice(pos..cx.text.line_end(l)).into();
        let line = code(cx, pos, &raw);
        if keyword(line, "case") {
            return if closed {
                None
            } else {
                pattern.map(|(_, col)| col)
            };
        }
        if l < prev && line.ends_with(" in") && !line.contains(')') && pattern.is_some() {
            // An ordinary command ending in "in" isn't a case
            // header. Its following commands remain at top level.
            return Some(cx.column(pos));
        }
        if keyword(line, "esac") && l < prev
            || line
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("case "))
        {
            return None;
        }
        if line.is_empty() || keyword(line, "esac") {
            closed |= keyword(line, "esac");
            continue;
        }
        if let Some((key, rest)) = line.split_once(')')
            && !key.contains(['(', ' ', '\t', '\'', '"'])
            && (rest.trim_end().ends_with(";;") || rest.trim_end().ends_with(" in"))
        {
            // An early closing keyword ends the case even on the
            // same line as a pattern.
            if keyword(rest.trim_start(), "esac") {
                return None;
            }
            pattern = Some((cx.column(pos + key.len() + 1), cx.column(pos)));
        } else if l != prev || !cx.blank {
            // A ')' following a split parenthesized expression
            // can close that expression instead of a pattern.
            if (closed && !line.ends_with(";;")) || (pattern.is_some() && unclosed_paren(cx, l)) {
                return None;
            }
            break;
        }
    }
    pattern.map(|(end, _)| end)
}

/// Even without a valid tree, a closing brace ends the command on
/// its opener's line. A stray closer instead supplies its own column.
fn after_brace(cx: &Cx, prev: usize) -> Option<Indentation> {
    let mut depth = 1usize;
    let mut conditional = 0usize;
    let mut heredoc = None;
    let mut quoted = None;
    let mut closed = false;
    let mut commands = 0;
    for l in (0..prev).rev().take(ROOT_LOOKBACK) {
        let start = cx.first_nonblank(l);
        let raw: Cow<'_, str> = cx.text.slice(start..cx.text.line_end(l)).into();
        let line = code(cx, start, &raw);
        // A split string or open subshell still owns its lines.
        // Preserve recovery from those nodes, even across a brace.
        if line == "\"" || line.ends_with('(') {
            return None;
        }
        if keyword(line, "fi") {
            conditional += 1;
            closed = true;
        } else if keyword(line, "if") {
            if conditional == 0 && line.contains("then") {
                let col = quoted.or_else(|| line.find('[').map(|i| cx.column(start + i)))?;
                return Some(Indentation::Column(col));
            }
            conditional = conditional.saturating_sub(1);
        } else if !line.is_empty() {
            commands += 1;
            if line.contains('"') {
                quoted.get_or_insert_with(|| cx.column(start));
            }
        }
        if line.contains("<<") && l > 0 && previous_command(cx, l - 1).is_some() {
            heredoc = Some(cx.column(start));
        }
        // A detached braced word before the redirect can still
        // provide the virtual column of the enclosing command.
        if heredoc.is_some() && line.starts_with('{') && line.ends_with('}') {
            return Some(Indentation::Column(cx.column(start)));
        }
        if line == "}" {
            depth += 1;
        }
        if let Some(signature) = line.strip_suffix('{') {
            depth -= 1;
            if depth == 0 {
                let head = signature.trim_end();
                if head == "()" || head.ends_with(']') {
                    return None;
                }
                let col = if head.matches(')').count() > head.matches('(').count() {
                    cx.column(start + head.len())
                } else {
                    cx.column(start)
                };
                return Some(Indentation::Column(col));
            }
        }
    }
    if let Some(col) = heredoc {
        return Some(Indentation::Column(col));
    }
    if closed {
        // A detached fi and brace leave the last quoted command
        // as the anchor. A matched conditional closes at top level.
        return Some(Indentation::Column(if conditional > 0 && commands > 1 {
            quoted.unwrap_or(0)
        } else {
            0
        }));
    }
    let at = cx.first_nonblank(prev);
    let pos = cx.text.char_index(at) + 2;
    Some(Indentation::Warning(
        cx.column(at) + 1,
        format!("Warning: smie-indent-virtual at pos {pos} got: nil"),
    ))
}
