//! Shell lines whose indentation follows an earlier command or a
//! keyword, before the generic nesting rules apply.

use super::{Cx, Indentation, children, generic, skip_blanks};

pub(super) fn indent(cx: &Cx) -> Option<Indentation> {
    // A missing quote can swallow the rest of a conditional,
    // including the enclosing brace. An apparent closer there
    // continues under the test. Other string contents stay put.
    let leaf = cx.smallest_at(cx.bol);
    if leaf.kind() == "string_content"
        && let Some(error) = leaf.parent().filter(|p| p.is_error())
    {
        if cx.starts_with("}")
            && let Some(test) = children(error)
                .rev()
                .find(|n| n.kind() == "test_command" && n.end_byte() <= cx.start)
        {
            return Some(Indentation::Column(cx.column(test.start_byte())));
        }
        return Some(Indentation::Keep);
    }
    column(cx, leaf).map(Indentation::Column)
}

fn column(cx: &Cx, leaf: tree_sitter::Node) -> Option<usize> {
    // A shell test lines up its closing bracket with the opening
    // one, and a unary operator's operand with the operator itself,
    // even if a line break split the operator.
    if let Some(test) = generic::inside(cx, &["test_command"]) {
        if cx.starts_with("]") {
            return Some(cx.column(test.start_byte()));
        }
        if let Some(expr) = generic::inside(cx, &["unary_expression"]).or_else(|| {
            children(test)
                .find(|n| n.is_error() && n.start_byte() == cx.bol)
                .and_then(|n| n.prev_named_sibling())
                .filter(|n| n.kind() == "unary_expression")
        }) {
            return Some(cx.column(expr.start_byte()));
        }
    }
    let mut parent = leaf;
    while parent.start_byte() == cx.bol
        && let Some(up) = parent.parent()
    {
        parent = up;
    }
    // The opening brace can have stray tokens before it while
    // editing a function whose signature is on the preceding line.
    if parent.kind() == "function_definition"
        && parent
            .child_by_field_name("body")
            .is_some_and(|body| body.start_position().row == cx.line)
    {
        return Some(cx.bol_column(parent.start_byte()));
    }
    // In a function with the first command alongside the opener, the
    // following commands align with that one and the braces line up.
    if parent.kind() == "compound_statement"
        && let Some(first) = parent.named_child(0)
        && first.start_position().row == parent.start_position().row
        && first.start_byte() < cx.start
    {
        return Some(cx.column(if leaf.kind() == "}" {
            parent.start_byte()
        } else {
            first.start_byte()
        }));
    }
    // An unmatched closer can parse as a plain command when the
    // opener was just commented out.
    if leaf.kind() == "word" && leaf.start_byte() == cx.bol {
        match cx.text.slice_string(leaf.byte_range()).as_str() {
            "fi" => {
                let opener = children(parent)
                    .rev()
                    .find(|n| n.kind() == "if" && n.start_byte() < cx.start);
                return Some(opener.map_or(0, |n| cx.bol_column(n.start_byte())));
            }
            "}" if parent.is_error() => {
                return generic::unclosed(cx).map(|open| cx.bol_column(open.start_byte()));
            }
            _ => {}
        }
    }
    let line = cx.prev_nonblank_line()?;
    let first = cx.first_nonblank(line);
    let end = cx.text.line_end(line);
    if cx.text.char_before(end) == Some('\\') {
        return None;
    }
    // While an if is being typed the parser may lose the whole
    // conditional. Its condition continues under the first operand.
    // A body after then is one level in from the if.
    if cx.root.has_error()
        && cx.has_at(first, "if")
        && cx.smallest_at(first).kind() == "if"
        && !matches!(leaf.kind(), "then" | "fi" | "else" | "elif")
    {
        let operand = skip_blanks(cx.text, first + 2);
        let last = generic::last_token_before(cx, cx.root, cx.start);
        if operand == end || last.is_some_and(|n| n.kind() == "then") {
            return Some(cx.line_indent(line) + cx.opts.offset);
        }
        if cx.has_at(operand, "(") {
            return Some(cx.column(operand) + cx.opts.offset);
        }
        return Some(cx.column(operand));
    }
    if cx.blank
        && parent.is_error()
        && let Some(last) = generic::last_token_before(cx, cx.root, cx.start)
    {
        if last.kind() == "\"" {
            return Some(cx.current());
        }
        if last.kind() == "word" && last.parent().is_some_and(|p| p.kind() == "command") {
            return Some(cx.line_indent(line));
        }
    }
    if parent.kind() == "program" {
        if !parent.has_error() {
            return Some(cx.column(parent.start_byte()));
        }
        if cx.blank
            && generic::last_token_before(cx, parent, cx.start).is_some_and(|n| {
                n.kind() == "string_content" && n.parent().is_some_and(|p| p.is_error())
            })
        {
            return Some(cx.current());
        }
        // In a subshell whose closing parenthesis is missing,
        // continue under the first command, including a brace group.
        if let Some(sub) = children(parent).rev().find(|n| n.end_byte() <= cx.start)
            && sub.kind() == "subshell"
            && children(sub).next_back().is_some_and(|n| n.is_missing())
            && let Some(cmd) = children(sub).find(|n| n.is_named() && !n.is_error())
        {
            return Some(cx.column(cmd.start_byte()));
        }
    }
    // A bracket among the arguments of an ordinary command can
    // look like a test to sh-mode. A double-quoted operand keeps
    // the next line aligned under the first argument inside it.
    if let Some(cmd) = super::c_common::largest_at(cx, first)
        && cmd.kind() == "command"
        && let Some(open) = children(cmd).find(|n| {
            n.kind() == "word"
                && cx.has_at(n.start_byte(), "[")
                && n.end_byte() == n.start_byte() + 1
        })
        && children(cmd).any(|n| n.kind() == "string" && n.start_byte() > open.end_byte())
        && !cmd.next_named_sibling().is_some_and(|n| {
            n.end_byte() <= end
                && n.end_byte() - n.start_byte() == 4
                && cx.has_at(n.start_byte(), "then")
        })
    {
        return Some(cx.column(skip_blanks(cx.text, open.end_byte())));
    }
    // Commands in a body align with an earlier command that starts
    // its own line, even when its indentation differs from the offset.
    if matches!(
        parent.kind(),
        "compound_statement" | "if_statement" | "do_group"
    ) && (cx.blank || !matches!(leaf.kind(), "}" | "fi" | "then" | "elif" | "else" | "done"))
        && let Some(prev) = children(parent)
            .rev()
            .find(|n| n.end_byte() <= cx.start && n.is_named() && !n.is_extra())
        && cx.standalone(prev)
        && !matches!(prev.kind(), "elif_clause" | "else_clause")
    {
        return Some(cx.column(prev.start_byte()));
    }
    None
}
