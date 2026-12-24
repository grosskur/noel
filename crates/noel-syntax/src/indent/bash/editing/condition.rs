//! Conditional and command anchors retained while editing a shell function.

use super::{Cx, ROOT_LOOKBACK, children, code, generic, keyword, preceding, previous_command};

/// A keyword can still close a clause when punctuation follows it.
fn clause(s: &str, name: &str) -> bool {
    s.strip_prefix(name)
        .is_some_and(|tail| !tail.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

pub(super) fn column(cx: &Cx, prev: usize, line: &str, next: &str) -> Option<usize> {
    let t = cx.text;
    let at = cx.first_nonblank(prev);
    let base = cx.column(at);
    let level = cx.opts.offset;
    let damaged = cx.root.has_error();
    let closer = next.starts_with(['}', ')', ']']);
    let end = clause(next, "then") || clause(next, "fi");
    let body = !closer && !end;
    let detached_then = line
        .rsplit_once(';')
        .is_some_and(|(_, branch)| branch.trim_start() == "then")
        && !keyword(line, "if");
    if let Some(col) = test_column(cx, prev, line, next, end, body) {
        return Some(col);
    }

    // A compound body with the first command on the opening line
    // uses the brace itself as the virtual column for a stray keyword.
    let block = generic::inside(cx, &["compound_statement"]);
    let cond = generic::inside(cx, &["if_statement"]);
    if let Some(block) = block
        && cond.is_none_or(|n| n.start_byte() < block.start_byte())
    {
        let brace = block.start_byte();
        let first = children(block).find(|n| n.is_named() && !n.is_extra());
        let inline = first.is_some_and(|n| n.start_position().row == block.start_position().row);
        let parent = if inline {
            cx.column(brace)
        } else {
            cx.bol_column(brace)
        };
        if end
            && !cx.smallest_at(cx.bol).is_error()
            && (!damaged || inline || !clause(next, "then"))
        {
            return Some(parent);
        }
        if body && detached_then {
            return Some(parent + level);
        }
        if body && line.ends_with(')') && !line.contains(['(', ' ', '\t', ';']) {
            return Some(base + level);
        }
        if body
            && line == "fi"
            && cx.smallest_at(at).kind() == "word"
            && let Some(stmt) = preceding(cx, prev)
        {
            return Some(cx.line_indent(stmt));
        }
    }
    if body && line.ends_with('$') && next.starts_with('#') && cx.smallest_at(at).kind() == "local"
    {
        return Some(base);
    }
    if !damaged && block.is_none() && cond.is_none() {
        if body && detached_then {
            // A bracketed argument of an ordinary command counts as
            // a paired expression if it contains a quoted operand.
            let anchor = if let Some((before, after)) = line.split_once(" [ ")
                && after.contains('"')
            {
                cx.column(at + before.len() + 2)
            } else {
                0
            };
            return Some(anchor + level);
        }
        if end && !line.is_empty() && cx.smallest_at(cx.bol).kind() == "word" {
            return Some(base.saturating_sub(level));
        }
        if next.starts_with('}')
            && line == "fi"
            && cx.smallest_at(at).kind() == "word"
            && let Some(stmt) = preceding(cx, prev)
        {
            return Some(cx.line_indent(stmt) + level);
        }
    }
    if !damaged || !body {
        return None;
    }
    // With no compound node an inner test following a detached
    // then is two levels in from the outer command.
    if keyword(next, "if")
        && detached_then
        && (!line.contains(']') || line.contains('"'))
        && !line.starts_with(')')
        && block.is_none()
        && cond.is_none()
    {
        return Some(level * 2);
    }
    if next.starts_with("()") && !line.contains([' ', '\t', '(', ')']) {
        return Some(base);
    }
    if next.starts_with('#')
        && cx.smallest_at(at).kind() == "word"
        && at == t.point_min()
        && !line.contains(['(', ')', '{'])
    {
        return Some(base);
    }
    if line.contains('#') && !line.starts_with('#') && cond.is_some_and(|n| n.has_error()) {
        return Some(base);
    }
    // A transposed pair in the signature leaves an unmatched
    // opener. Leading comments do not supply another anchor.
    if let Some(header) = previous_command(cx, prev)
        && t.char_before(t.line_end(header)) == Some('(')
    {
        let pos = cx.first_nonblank(header);
        let head = t.slice_string(pos..t.line_end(header));
        if head.ends_with(")(") && !head.contains("()") {
            return Some(0);
        }
    }
    if !line.is_empty()
        && let Some(header) = preceding(cx, prev)
    {
        let pos = cx.first_nonblank(header);
        let raw = t.slice_string(pos..t.line_end(header));
        let head = code(cx, pos, &raw);
        if keyword(head, "if")
            && head.contains("];")
            && !head.contains("then")
            && !line.contains([';', '[', '(', '{'])
            && !line.starts_with('#')
        {
            return Some(base);
        }
        // The parser may have lost the entire function node. When
        // two commands follow the signature, the first character
        // inside the brace anchors the continuation.
        if block.is_none()
            && cond.is_none()
            && head
                .strip_suffix('{')
                .is_some_and(|sig| sig.trim_end().ends_with("()"))
            && !line.contains([';', '(', '[', '{', '}', '"'])
            && !keyword(line, "if")
            && !clause(line, "then")
            && !line.starts_with('#')
        {
            return Some(cx.column(pos + head.len()));
        }
    }
    // A separate closer after the signature anchors the indentation
    // just after that delimiter. Adjacent closing parens do not.
    if let Some((_, tail)) = line.split_once("()")
        && tail.starts_with([' ', '\t'])
        && let Some(rest) = tail.trim_start().strip_prefix(')')
        && !rest.is_empty()
    {
        return Some(cx.column(at + line.len() - rest.len()));
    }
    // A damaged function with a command alongside the opening
    // brace uses the character just after the brace as an anchor.
    if block.is_none()
        && cond.is_none()
        && let Some((sig, tail)) = line.split_once('{')
        && sig.trim_end().ends_with("()")
        && !tail.trim().is_empty()
        && !tail.contains([';', '}'])
        && !keyword(tail.trim_start(), "if")
    {
        return Some(cx.column(at + sig.len() + 1));
    }
    if cx.blank && line.ends_with('}') && line != "}" {
        return inline_close(cx, prev);
    }
    None
}

/// With no matching ']' the shell scanner can still find a unary
/// operator through a commented-out test terminator.
fn unclosed_test(cx: &Cx, prev: usize) -> Option<usize> {
    let t = cx.text;
    for l in (0..=prev).rev().take(ROOT_LOOKBACK) {
        let start = cx.first_nonblank(l);
        let raw = t.slice_string(start..t.line_end(l));
        let text = code(cx, start, &raw);
        if keyword(text, "if") {
            let rest = text[2..].trim_start().strip_prefix('[')?.trim_start();
            if rest.starts_with('-') && !rest.contains([']', ' ', '\t']) {
                return Some(cx.column(start + text.len() - rest.len()));
            }
            return None;
        }
        if text.contains(['{', '}', ']', ';']) {
            break;
        }
    }
    None
}

/// A missing command separator can leave closing keywords among
/// the shell words of the last command, across a multiline string.
fn inline_close(cx: &Cx, prev: usize) -> Option<usize> {
    let last = cx.smallest_at(cx.text.line_end(prev).checked_sub(1)?);
    let command = last.parent().filter(|n| n.kind() == "command")?;
    let error = command.parent().filter(|n| n.is_error())?;
    let open = children(error).rev().find(|n| n.kind() == "if")?;
    let test = open.next_sibling()?;
    let pos = if test.is_error() {
        cx.text.bol(open.start_byte())
    } else if children(command).any(|n| n.kind() == "string") {
        command.start_byte()
    } else if test.kind() == "test_command" {
        test.start_byte()
    } else {
        cx.text.bol(open.start_byte())
    };
    Some(cx.column(pos))
}

/// Shell tests can span several commands. Brackets and operators
/// still anchor their arguments while a closing token is missing.
fn test_column(
    cx: &Cx,
    prev: usize,
    line: &str,
    next: &str,
    end: bool,
    body: bool,
) -> Option<usize> {
    let t = cx.text;
    let at = cx.first_nonblank(prev);
    let base = cx.column(at);
    let level = cx.opts.offset;
    let damaged = cx.root.has_error();
    let col = |tail: &str| cx.column(at + line.len() - tail.len());

    // A test continues at its operand. If the opening bracket is
    // alone at the break, indent the first word by a full level.
    if damaged && (end || cx.blank || next.starts_with('"')) && !line.contains(']') {
        if let Some((head, args)) = line.rsplit_once(" [ ")
            && !args.trim().is_empty()
            && !keyword(head, "if")
            && next.starts_with('"')
            && next.contains(']')
        {
            return Some(col(args.trim_start()));
        }
        // An unmatched test in a damaged parse may turn the next
        // commands into a string. A closing keyword still aligns
        // under the test operator, a new command under its sibling.
        if (end || cx.blank && !keyword(line, "if"))
            && let Some(op) = unclosed_test(cx, prev)
        {
            return Some(if end { op } else { base });
        }
    }
    if line.starts_with('[')
        && !line.contains(']')
        && next.contains(']')
        && !line[1..].trim().is_empty()
        && !next.starts_with(']')
        && generic::inside(cx, &["test_command"]).is_some()
    {
        return Some(col(line[1..].trim_start()));
    }
    if keyword(line, "if") {
        let test = line[2..].trim_start();
        if end
            && !test.is_empty()
            && !test.contains("then")
            && !test.ends_with('(')
            && (!test.starts_with('[') || test.contains(']'))
        {
            return Some(base);
        }
        if body
            && !test.is_empty()
            && !test.starts_with(['[', '('])
            && !test.contains(';')
            && next.contains("];")
        {
            return Some(col(test));
        }
        if test == "[" && !next.starts_with(']') {
            return Some(base + level);
        }
        if let Some(rest) = test.strip_prefix('[')
            && !rest.trim().is_empty()
            && !rest.contains(']')
            && (next.starts_with(")]")
                || cx.blank
                    && line.len() < t.line_end(prev) - at
                    && generic::inside(cx, &["test_command"]).is_some())
        {
            return Some(col(rest.trim_start()));
        }
    }
    if next.starts_with(';')
        && line.contains(']')
        && let Some(open) = preceding(cx, prev)
        && t.char_before(t.line_end(open)) == Some('[')
    {
        return Some(cx.column(t.line_end(open) - 1));
    }
    if next.starts_with('}')
        && line.is_empty()
        && let Some(last) = previous_command(cx, prev)
    {
        let pos = cx.first_nonblank(last);
        let text = t.slice_string(pos..t.line_end(last));
        if keyword(&text, "if") && text.ends_with("then") {
            return text.find('[').map(|i| cx.column(pos + i));
        }
    }

    None
}
