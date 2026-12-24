//! Bash and POSIX shell indentation (4-space `sh-mode` / `shfmt -i 4 -ci` conventions).

use tree_sitter::Node;

use super::rules::{
    self, Anchor, Comments, Matcher, Offset, Rule, Site, Table, node_is, parent_is, rule,
};
use super::{Cx, Indentation, children, generic, skip_blanks};

mod editing;
mod redirect;

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if cx.opts.major_mode
        && let Some(ind) = redirect::indent(cx)
    {
        return ind;
    }
    // When splitting "<<word" before the delimiter the new line is
    // still a command continuation, not yet here-document data.
    if cx.opts.major_mode
        && cx.smallest_at(cx.bol).kind() == "heredoc_start"
        && let Some(redirect) = generic::inside(cx, &["heredoc_redirect"])
    {
        return Indentation::Column(cx.bol_column(redirect.start_byte()));
    }
    if cx.opts.major_mode
        && !cx.starts_with("}")
        && crate::structure::shell::damaged_heredoc(cx.text, cx.root, cx.start)
    {
        return Indentation::Keep;
    }
    if cx.opts.major_mode
        && let Some(ind) = editing::continuation(cx)
    {
        return ind;
    }
    if cx.opts.major_mode
        && cx.root.has_error()
        && let Some(ind) = editing::recover(cx)
    {
        return ind;
    }
    if generic::inside(cx, TABLE.keep).is_some() {
        return Indentation::Keep;
    }
    if cx.opts.major_mode
        && let Some(ind) = editing::indent(cx)
    {
        return ind;
    }
    if let Some(ind) = pre_check(cx) {
        return ind;
    }
    if let Some(col) = generic::recover(cx, false) {
        return Indentation::Column(col);
    }
    if cx.root.has_error()
        && let Some(col) = recover_keyword_block(cx)
    {
        return Indentation::Column(col);
    }
    if cx.blank
        && let Some(col) = blank_line_continuation(cx)
    {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

static TABLE: Table = Table {
    rules: RULES,
    transparent: &[],
    keep: &[
        "heredoc_body",
        "heredoc_redirect",
        "string",
        "raw_string",
        "ansi_c_string",
        "translated_string",
        "comment",
    ],
    comments: Comments::Stars,
    align_in_parens: false,
};

const ALIGN_KEYWORDS: &[&str] = &[
    "then",
    "do",
    "do_group",
    "elif_clause",
    "else_clause",
    "elif",
    "else",
];

const RULES: &[Rule] = &[
    // `done` aligns with the `for`/`while`/`until` header that owns `do_group`.
    rule(node_is(&["done"]), Anchor::Fn(do_owner_bol), Offset::Lvl(0)),
    // Closing keywords and delimiters align with their opener's line.
    rule(
        node_is(&["fi", "esac", "}", ")", "]", "]]", "))"]),
        Anchor::ParentBol,
        Offset::Lvl(0),
    ),
    // Clause keywords (`then`, `do`, `elif`, `else`) align with a prior
    // standalone sibling clause or their parent statement.
    rule(
        node_is(ALIGN_KEYWORDS),
        Anchor::Fn(align_keyword_anchor),
        Offset::Cols(0),
    ),
    // Top-level statements sit at column 0.
    rule(parent_is(&["program"]), Anchor::Column0, Offset::Lvl(0)),
    // `do_group` bodies indent from the owning `for`/`while`/`until` line so
    // multi-line loop headers don't double-indent the body.
    rule(
        parent_is(&["do_group"]),
        Anchor::Fn(do_owner_bol),
        Offset::Lvl(1),
    ),
    // `case` items may align with `case` (`shfmt`) or indent one level
    // (`sh-mode` / `shfmt -ci`): preserve column-aligned items already at
    // `case`'s column, and indent blank lines or other columns one level in.
    rule(
        parent_is(&["case_statement"]),
        Anchor::Fn(case_item_anchor),
        Offset::Cols(0),
    ),
    // `case_item` bodies (and `;;` / `;&` / `;;&` terminators) indent one
    // level past the pattern line.
    rule(parent_is(&["case_item"]), Anchor::ParentBol, Offset::Lvl(1)),
    // Arrays align under their first element when that element shares the
    // opening `(` line (`arr=(a b\n     c)`), or indent one level past `(`
    // when `(` ends its line (`arr=(\n    a\n)`).
    rule(
        parent_is(&["array"]),
        Anchor::Fn(array_anchor),
        Offset::Cols(0),
    ),
    // Keyword and bracketed compound bodies indent one level past their
    // opening line.
    rule(
        parent_is(&[
            "if_statement",
            "elif_clause",
            "else_clause",
            "for_statement",
            "c_style_for_statement",
            "while_statement",
            "until_statement",
            "compound_statement",
            "subshell",
            "command_substitution",
            "process_substitution",
            "test_command",
            "arithmetic_expansion",
        ]),
        Anchor::ParentBol,
        Offset::Lvl(1),
    ),
    // Pipelines, boolean lists, and multi-line commands/assignments indent
    // continuations one level past the innermost continued construct so
    // nested continuations (`a ||\n    b \\\n        -c`) stack cleanly.
    rule(
        parent_is(&[
            "pipeline",
            "list",
            "command",
            "redirected_statement",
            "variable_assignment",
            "declaration_command",
            "negated_command",
            "binary_expression",
            "unary_expression",
            "parenthesized_expression",
        ]),
        Anchor::ParentBol,
        Offset::Lvl(1),
    ),
    rule(Matcher::Always, Anchor::ParentBol, Offset::Lvl(1)),
];

/// Shell lines whose indentation follows an earlier command, test operator,
/// or broken syntax before the rule table runs.
fn pre_check(cx: &Cx) -> Option<Indentation> {
    // A missing quote can swallow the rest of a conditional,
    // including the enclosing brace. An apparent closer there
    // continues under the test. Other string contents stay put.
    let leaf = cx.smallest_at(cx.bol);
    // A leading comment can be part of a top-level ERROR that
    // consumes the entire file. Neither it nor the blank line
    // before the first command is inside the broken command.
    if cx.root.is_error() && (matches!(leaf.kind(), "comment" | "for" | "if" | "case") || cx.blank)
    {
        let mut cursor = cx.root.walk();
        if cx
            .root
            .children(&mut cursor)
            .take_while(|n| n.start_byte() < cx.bol)
            .all(|n| n.kind() == "comment")
        {
            return Some(Indentation::Column(0));
        }
    }
    // After a broken quoted expansion the parser can carry a
    // variable name across a newline. TAB there uses indent-relative.
    if cx.blank
        && leaf.kind() == "simple_expansion"
        && leaf.start_byte() < cx.start
        && leaf.parent().is_some_and(|n| n.is_error())
    {
        return Some(Indentation::Relative);
    }
    // A multiline command at the root of a recovery tree still
    // starts at column zero, even when it contains an open brace.
    if cx.root.is_error() && leaf.parent() == Some(cx.root) && leaf.kind() == "word" && !cx.blank {
        return Some(Indentation::Column(0));
    }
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

fn column(cx: &Cx, leaf: Node) -> Option<usize> {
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
        && let Some(first) = children(parent).find(|n| n.is_named() && !n.is_extra())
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
            // A file starting with a comment has no command column
            // to inherit. Its indentation belongs to the comment.
            return Some(
                if cx.opts.major_mode
                    && parent.named_child(0).is_some_and(|n| n.kind() == "comment")
                {
                    0
                } else {
                    cx.column(parent.start_byte())
                },
            );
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
    let in_body = cx.blank
        || !matches!(
            leaf.kind(),
            "}" | "fi" | "then" | "elif" | "else" | "done" | "esac"
        );
    // A bracket among the arguments of an ordinary command can
    // look like a test to sh-mode. A double-quoted operand keeps
    // the next line aligned under the first argument inside it.
    if in_body
        && let Some(cmd) = super::c_common::largest_at(cx, first)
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
    ) && in_body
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

/// Blank-line indentation after a line ending with a block opener (`then`,
/// `do`, `else`, `in`) or a line-continuation backslash `\`.
fn blank_line_continuation(cx: &Cx) -> Option<usize> {
    if let Some(t) = generic::last_token_before(cx, cx.root, cx.start)
        && matches!(t.kind(), "then" | "do" | "else" | "in")
    {
        return Some(cx.bol_column(t.start_byte()) + cx.opts.offset);
    }
    let prev = cx.prev_nonblank_line()?;
    if ends_with_backslash(cx, prev) {
        let continuing = prev > 0 && ends_with_backslash(cx, prev - 1);
        let indent = cx.line_indent(prev);
        return Some(if continuing {
            indent
        } else {
            indent + cx.opts.offset
        });
    }
    None
}

fn ends_with_backslash(cx: &Cx, line: usize) -> bool {
    let end = cx.text.line_end(line);
    end > cx.text.line_start(line) && cx.text.byte_at(end - 1) == Some(b'\\')
}

/// BOL of `do_group`'s owning loop (`for`/`while`/`until`), or `parent`'s
/// own BOL when `parent` is not a `do_group`.
fn do_owner_bol(site: &Site, cx: &Cx) -> Option<usize> {
    let p = site.parent;
    let anchor = if p.kind() == "do_group" {
        p.parent().unwrap_or(p)
    } else {
        p
    };
    Some(cx.bol_column(anchor.start_byte()))
}

/// Align `then`, `do`, `elif`, `else` with a previous standalone clause
/// sibling if present, otherwise with the parent statement's BOL.
fn align_keyword_anchor(site: &Site, cx: &Cx) -> Option<usize> {
    let node = site.node?;
    let mut prev = node.prev_named_sibling();
    while let Some(s) = prev
        && s.is_extra()
    {
        prev = s.prev_named_sibling();
    }
    if let Some(s) = prev
        && ALIGN_KEYWORDS.contains(&s.kind())
        && cx.standalone(s)
    {
        return Some(cx.column(s.start_byte()));
    }
    Some(cx.bol_column(site.parent.start_byte()))
}

/// `case` items stay at `case`'s column if already aligned there (`shfmt`),
/// otherwise indent one level (`sh-mode` / `shfmt -ci`).
fn case_item_anchor(site: &Site, cx: &Cx) -> Option<usize> {
    let base = cx.bol_column(site.parent.start_byte());
    if !cx.opts.major_mode && !cx.blank && cx.current() == base {
        Some(base)
    } else {
        Some(base + cx.opts.offset)
    }
}

/// Align multi-line Bash array elements with the first element if it shares
/// the opening `(` line, otherwise indent one level past `(`.
fn array_anchor(site: &Site, cx: &Cx) -> Option<usize> {
    let arr = site.parent;
    let open_row = arr.start_position().row;
    if let Some(first) = children(arr).find(|c| c.is_named() && !c.is_extra())
        && first.start_position().row == open_row
        && first.start_byte() < cx.start
    {
        return Some(cx.column(first.start_byte()));
    }
    Some(cx.bol_column(arr.start_byte()) + cx.opts.offset)
}

/// Recover indentation inside a `do`/`then`/`case` block whose header hit a
/// parse error (for example an unsupported extglob pattern before `; do`).
fn recover_keyword_block(cx: &Cx) -> Option<usize> {
    let leaf = cx.smallest_at(cx.bol);
    let mut anc = Some(leaf);
    let mut in_err_or_broken_parent = false;
    while let Some(a) = anc {
        if a.is_error() {
            in_err_or_broken_parent = true;
            break;
        }
        if a.has_error()
            && matches!(
                a.kind(),
                "program" | "compound_statement" | "if_statement" | "else_clause" | "elif_clause"
            )
        {
            in_err_or_broken_parent = true;
            break;
        }
        anc = a.parent();
    }
    if !in_err_or_broken_parent {
        return None;
    }
    // Check if an immediate preceding non-blank line ended with `; do` or
    // `; then` inside an ERROR node, leaving this line at the wrong parent.
    let prev = cx.prev_nonblank_line()?;
    let prev_end = cx.text.line_end(prev);
    let prev_start = cx.first_nonblank(prev);
    let prev_line = cx.text.slice_string(prev_start..prev_end);
    let trimmed = prev_line.trim_end();
    // An unclosed one-line conditional continues under the
    // first command after then, even for a continued comment.
    if let Some((_, rest)) = trimmed.rsplit_once("; then ")
        && !rest.trim_start().is_empty()
        && !rest.contains(';')
    {
        return Some(cx.column(prev_start + trimmed.len() - rest.trim_start().len()));
    }
    if trimmed.ends_with("; do") || trimmed == "do" {
        let in_do_group = {
            let mut cur = Some(leaf);
            let mut found = false;
            while let Some(a) = cur {
                if a.kind() == "do_group" {
                    found = true;
                    break;
                }
                cur = a.parent();
            }
            found
        };
        if !in_do_group {
            let base = cx.line_indent(prev);
            return Some(if !cx.blank && cx.starts_with("done") {
                base
            } else {
                base + cx.opts.offset
            });
        }
    }
    None
}
