//! Shell editing uses SMIE-style command and operator alignment. In
//! particular the ends of commands matter even when splitting one has
//! left the rest of a compound statement outside its syntax node.

use std::borrow::Cow;

use super::{Cx, Indentation, children, generic};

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
        if !close {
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
    if let Some(then) = find("then")
        && last.start_byte() > then.start_byte()
        && matches!(last.kind(), "command" | "pipeline" | "list")
    {
        if close {
            // With no fi, a quoted shell word or a test is the last
            // paired expression that can anchor the mismatched brace.
            for cmd in prev.iter().filter(|n| n.start_byte() > then.start_byte()) {
                if cmd.kind() == "command"
                    && let Some(arg) = children(*cmd).rev().find(|n| n.kind() == "string")
                {
                    return Some(Indentation::Column(
                        cx.column(arg.start_byte()).saturating_sub(1),
                    ));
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
        return Some(Indentation::Column(cx.column(brace.end_byte())));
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
        if stray && line.ends_with('{') {
            // SMIE would try to indent the unmatched closer relative
            // to itself. Report its diagnostic without recursing.
            return Some(Indentation::Warning(
                0,
                "SMIE Error: (error \"Lisp nesting exceeds ‘max-lisp-eval-depth’\")".into(),
            ));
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
