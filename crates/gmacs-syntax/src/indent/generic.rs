//! Generic nesting (design §15.5, strategy 2), the fallback for the other
//! strategies, and recovery from syntax errors.
//!
//! A line inside a bracketed (or keyword-delimited) part of a node is
//! indented one level more than the line where that node starts. A line
//! that starts with the closing bracket lines up with that line. A line
//! that continues a statement started on an earlier line (shell's `\`,
//! an operator at the end of a line) is indented one level more than the
//! statement's first line.

use tree_sitter::Node;

use super::{Bracket, Cx, Indentation, bracket, children};
use crate::Lang;

/// How a language nests, besides brackets.
pub(crate) struct Nesting {
    /// `(node kind, token)`: the token opens a nested body in that kind of
    /// node, as `then` does in shell's `if_statement`.
    pub open: &'static [(&'static str, &'static str)],
    /// `(node kind, token)`: the token closes it, as `fi` does.
    pub close: &'static [(&'static str, &'static str)],
    /// Node kinds that line up with their parent's first line when they
    /// start a line: shell's `else_clause`, or `then` on a line of its own.
    pub align: &'static [&'static str],
    /// Node kinds whose children are separate statements, so a line in one
    /// of them doesn't continue it.
    pub lists: &'static [&'static str],
    /// Node kinds whose lines after the first are left alone.
    pub keep: &'static [&'static str],
    /// Indent the lines that continue a statement.
    pub continuation: bool,
}

/// Brackets only: the fallback for the rule tables.
pub(crate) static BRACKETS: Nesting = Nesting {
    open: &[],
    close: &[],
    align: &[],
    lists: &[],
    keep: &[],
    continuation: false,
};

static BASH: Nesting = Nesting {
    open: &[
        ("if_statement", "then"),
        ("elif_clause", "then"),
        ("else_clause", "else"),
        ("do_group", "do"),
        ("case_statement", "in"),
        ("case_item", ")"),
    ],
    close: &[
        ("if_statement", "fi"),
        ("do_group", "done"),
        ("case_statement", "esac"),
    ],
    align: &[
        "then",
        "do_group",
        "elif_clause",
        "else_clause",
        "compound_statement",
    ],
    lists: &["program"],
    keep: &[
        "heredoc_body",
        "heredoc_redirect",
        "string",
        "raw_string",
        "ansi_c_string",
        "translated_string",
        "comment",
    ],
    continuation: true,
};

static HCL: Nesting = Nesting {
    open: &[],
    close: &[],
    align: &[],
    lists: &["config_file", "body"],
    keep: &["heredoc_template", "comment", "quoted_template"],
    continuation: true,
};

static PROTO: Nesting = Nesting {
    open: &[],
    close: &[],
    align: &[],
    lists: &[
        "source_file",
        "message_body",
        "enum_body",
        "service",
        "oneof",
        "extend",
    ],
    keep: &["comment", "string"],
    continuation: true,
};

static TOML: Nesting = Nesting {
    open: &[],
    close: &[],
    align: &[],
    lists: &["document", "table", "table_array_element"],
    keep: &["string", "comment"],
    continuation: false,
};

static SQL: Nesting = Nesting {
    open: &[],
    close: &[],
    align: &[],
    lists: &["program"],
    keep: &["comment", "marginalia", "literal"],
    continuation: true,
};

static MAKE: Nesting = Nesting {
    open: &[],
    close: &[],
    align: &[],
    lists: &["makefile"],
    keep: &["comment"],
    continuation: true,
};

/// The nesting for a language that uses generic nesting.
pub(crate) fn nesting_for(lang: Lang) -> &'static Nesting {
    match lang {
        Lang::Bash => &BASH,
        Lang::Hcl | Lang::Terraform => &HCL,
        Lang::Proto => &PROTO,
        Lang::Toml => &TOML,
        Lang::Sql => &SQL,
        Lang::Make => &MAKE,
        _ => &BRACKETS,
    }
}

pub(crate) fn indent(cx: &Cx, nest: &Nesting) -> Indentation {
    if inside(cx, nest.keep).is_some() {
        return Indentation::Keep;
    }
    if let Some(col) = recover(cx, false) {
        return Indentation::Column(col);
    }
    Indentation::Column(column(cx, nest))
}

/// The node of one of `kinds` that the line is inside, past its first
/// line.
pub(crate) fn inside<'a>(cx: &Cx<'a>, kinds: &[&str]) -> Option<Node<'a>> {
    let pos = cx.bol;
    let mut n = Some(cx.smallest_at(pos));
    while let Some(node) = n {
        if node.start_byte() < cx.start && node.end_byte() > pos && kinds.contains(&node.kind()) {
            return Some(node);
        }
        n = node.parent();
    }
    None
}

/// The column generic nesting gives the line.
pub(crate) fn column(cx: &Cx, nest: &Nesting) -> usize {
    let level = cx.opts.offset;
    let (node, mut n) = if cx.blank {
        (None, Some(cx.smallest_at(cx.start)))
    } else {
        let mut node = cx.smallest_at(cx.bol);
        if node.start_byte() == cx.bol {
            while let Some(p) = node.parent()
                && p.start_byte() == cx.bol
                && p.id() != cx.root.id()
            {
                node = p;
            }
            (Some(node), node.parent())
        } else {
            (None, Some(node))
        }
    };
    if let Some(node) = node
        && nest.align.contains(&node.kind())
        && let Some(p) = node.parent()
    {
        return cx.bol_column(p.start_byte());
    }
    // The outermost node that started on an earlier line, inside the
    // nesting node: the statement this line continues.
    let mut continued: Option<Node> = None;
    while let Some(a) = n {
        if let Some(closing) = encloses(cx, nest, a) {
            let base = cx.bol_column(a.start_byte());
            return match continued {
                _ if closing => base,
                Some(c) => cx.bol_column(c.start_byte()) + level,
                None => base + level,
            };
        }
        if nest.continuation
            && a.start_byte() < cx.start
            && a.parent().is_some()
            && !nest.lists.contains(&a.kind())
            && !a.is_error()
        {
            continued = Some(a);
        }
        n = a.parent();
    }
    match continued {
        Some(c) => cx.bol_column(c.start_byte()) + level,
        None => 0,
    }
}

/// Whether the line is inside a bracketed or keyword-delimited part of
/// `node` that opens on an earlier line: `Some(true)` when the line starts
/// with its closing token (or with another part of `node` that lines up
/// with it), `Some(false)` otherwise.
fn encloses(cx: &Cx, nest: &Nesting, node: Node) -> Option<bool> {
    let kind = node.kind();
    let mut depth = 0usize;
    let mut open_kw = false;
    for c in children(node) {
        if c.start_byte() >= cx.bol || (cx.blank && c.start_byte() >= cx.start) {
            if depth == 0 && !open_kw {
                return None;
            }
            let at_line = !cx.blank && c.start_byte() == cx.bol;
            let closing = at_line
                && (token_bracket(c) == Some(Bracket::Close)
                    || nest.close.contains(&(kind, c.kind()))
                    || nest.align.contains(&c.kind()));
            return Some(closing);
        }
        match token_bracket(c) {
            Some(Bracket::Open) => depth += 1,
            Some(Bracket::Close) => depth = depth.saturating_sub(1),
            None => {}
        }
        if !c.is_named() || c.child_count() == 0 {
            if nest.open.contains(&(kind, c.kind())) {
                open_kw = true;
            } else if nest.close.contains(&(kind, c.kind())) {
                open_kw = false;
            }
        }
    }
    // The line is past the node's last child: inside it only if a bracket
    // is still open, as when its closing bracket is missing.
    if (depth > 0 || open_kw) && node.end_byte() > cx.start {
        return Some(false);
    }
    None
}

/// A bracket token, or a named node that is just a bracket token (HCL's
/// `block_start`).
fn token_bracket(node: Node) -> Option<Bracket> {
    if let Some(b) = bracket(node) {
        return Some(b);
    }
    if node.is_named() && node.child_count() == 1 {
        return bracket(node.child(0)?);
    }
    None
}

/// When the tree has errors around the line, the column from the brackets
/// alone: the innermost bracket opened before the line and not closed.
/// With `align_in_parens`, a line in parentheses lines up just after the
/// opening one, as in GNU C.
pub(crate) fn recover(cx: &Cx, align_in_parens: bool) -> Option<usize> {
    if !cx.root.has_error() {
        return None;
    }
    // A line after a broken line that ends with an operator continues it.
    if let Some(t) = last_token_before(cx.root, cx.start)
        && continues(t)
        && t.parent().is_some_and(|p| p.has_error())
    {
        let line = cx.text.line_of(t.start_byte());
        let base = cx.line_indent(line);
        let first = line == 0
            || last_token_before(cx.root, cx.text.line_start(line)).is_none_or(|p| !continues(p));
        return Some(if first { base + cx.opts.offset } else { base });
    }
    // A blank line after a method call on a line of its own, in a
    // statement not ended yet, continues the chain.
    if cx.blank
        && let Some(t) = last_token_before(cx.root, cx.start)
        && !matches!(t.kind(), ";" | "," | "{" | "}")
    {
        let line = cx.text.line_of(t.start_byte());
        let first = cx.first_nonblank(line);
        if cx.text.byte_at(first) == Some(b'.') && cx.text.byte_at(first + 1) != Some(b'.') {
            return Some(cx.line_indent(line));
        }
    }
    let mut depth = 0;
    let open = unmatched_open(cx.root, cx.start, &mut depth)?;
    if closed_after(cx, open) && !cx.smallest_at(cx.start).is_error() {
        return None;
    }
    if align_in_parens && open.kind() == "(" {
        return Some(cx.column(open.start_byte()) + 1);
    }
    let base = cx.bol_column(open.start_byte());
    let closing = !cx.blank && cx.smallest_at(cx.bol).start_byte() == cx.bol && {
        let n = cx.smallest_at(cx.bol);
        bracket(n) == Some(Bracket::Close)
    };
    Some(if closing { base } else { base + cx.opts.offset })
}

/// Whether a line ending with `token` continues on the next line.
fn continues(token: Node) -> bool {
    !token.is_named()
        && matches!(
            token.kind(),
            "||" | "&&"
                | "+"
                | "-"
                | "*"
                | "/"
                | "%"
                | "|"
                | "&"
                | "^"
                | "<<"
                | ">>"
                | "=="
                | "!="
                | "<="
                | ">="
                | "="
                | ":="
                | "+="
                | "-="
                | "=>"
                | "->"
                | "."
                | "?"
                | "??"
        )
}

/// The last token that ends at or before `pos`, other than comments.
pub(crate) fn last_token_before(node: Node, pos: usize) -> Option<Node> {
    for c in children(node).rev() {
        // Comments are extras; so are the ERROR nodes around tokens the
        // parser skipped, which count.
        if c.start_byte() >= pos || c.is_missing() || (c.is_extra() && !c.is_error()) {
            continue;
        }
        if c.child_count() == 0 {
            return (c.end_byte() <= pos).then_some(c);
        }
        if let Some(t) = last_token_before(c, pos) {
            return Some(t);
        }
    }
    None
}

/// The innermost opening bracket token before `limit` that isn't closed
/// before it. Subtrees without errors that end before `limit` are
/// balanced, so they are skipped.
fn unmatched_open<'a>(node: Node<'a>, limit: usize, depth: &mut usize) -> Option<Node<'a>> {
    for c in children(node).rev() {
        if c.start_byte() >= limit {
            continue;
        }
        if c.child_count() == 0 {
            match bracket(c) {
                Some(Bracket::Close) => *depth += 1,
                Some(Bracket::Open) if *depth == 0 => return Some(c),
                Some(Bracket::Open) => *depth -= 1,
                None => {}
            }
        } else if (c.has_error() || c.end_byte() > limit)
            && let Some(o) = unmatched_open(c, limit, depth)
        {
            return Some(o);
        }
    }
    None
}

/// Whether the bracket `open` is closed by a real token at or after the
/// line.
fn closed_after(cx: &Cx, open: Node) -> bool {
    let Some(parent) = open.parent() else {
        return false;
    };
    let mut depth = 0;
    for c in children(parent) {
        if c.start_byte() <= open.start_byte() {
            continue;
        }
        match bracket(c) {
            Some(Bracket::Open) => depth += 1,
            Some(Bracket::Close) if depth == 0 => return c.start_byte() >= cx.bol.min(cx.start),
            Some(Bracket::Close) => depth -= 1,
            None => {}
        }
    }
    false
}
