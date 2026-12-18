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
    /// Nesting nodes whose body is indented from the line where their
    /// parent starts: shell's `do_group`, whose `do` can end a `for` header
    /// that spans lines.
    pub owned: &'static [&'static str],
    /// Node kinds that start a line at the level of the node they are part
    /// of: shell's `else_clause`, or `then` on a line of its own; SQL's
    /// clauses. One that follows another lines up with it.
    pub align: &'static [&'static str],
    /// Nesting nodes whose body may also line up with their first line:
    /// shell's `case_statement`, whose items shfmt doesn't indent and
    /// Emacs's `sh-mode` does. A line that lines up already stays.
    pub either: &'static [&'static str],
    /// Node kinds whose children are separate statements, so a line in one
    /// of them doesn't continue it.
    pub lists: &'static [&'static str],
    /// Node kinds whose lines after the first are left alone.
    pub keep: &'static [&'static str],
    /// How lines that continue a statement are indented.
    pub continuation: Continuation,
    /// Tokens that, ending a line, open a body on the lines after it, even
    /// before the code is complete: shell's `then` and `do`, SQL's clause
    /// keywords.
    pub openers: &'static [&'static str],
    /// A line after one that ends with `\` continues it, one level in.
    /// The tree shows that, except on a blank line, which ends the
    /// statement; with no `continuation`, this is how lines continue.
    pub backslash: bool,
    /// A blank line after one that ends with `,` continues a list there,
    /// lined up with that line: SQL's select lists, which the tree ends at
    /// the comma.
    pub comma: bool,
}

/// How a line that continues a node started on an earlier line is
/// indented: shell's `\`, an operator at the end of a line.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Continuation {
    /// As any other line in the nesting node around it.
    None,
    /// Some levels in from the line where the innermost node it continues
    /// starts, so continuations nest (shell).
    Innermost(usize),
}

/// Brackets only: the fallback for the rule tables.
pub(crate) static BRACKETS: Nesting = Nesting {
    open: &[],
    close: &[],
    owned: &[],
    align: &[],
    either: &[],
    lists: &[],
    keep: &[],
    continuation: Continuation::None,
    backslash: false,
    comma: false,
    openers: &[],
};

// The body after `in` returns to the indentation of `let`. A function
// or a `with` can wrap the whole file without adding another level.
static NIX: Nesting = Nesting {
    open: &[
        ("let_expression", "let"),
        ("if_expression", "then"),
        ("if_expression", "else"),
    ],
    close: &[("let_expression", "in")],
    align: &["else", "then"],
    lists: &[
        "binding_set",
        "let_expression",
        "function_expression",
        "with_expression",
        "assert_expression",
    ],
    keep: &["indented_string_expression", "string_expression", "comment"],
    openers: &["let", "then", "else", "="],
    continuation: Continuation::Innermost(1),
    ..BRACKETS
};

static DART: Nesting = Nesting {
    keep: &["string_literal", "block_comment"],
    openers: &["=>", "=", "case"],
    ..BRACKETS
};

static SCALA: Nesting = Nesting {
    open: &[
        ("template_body", ":"),
        ("enum_body", ":"),
        ("case_clause", "=>"),
    ],
    keep: &["string", "interpolated_string", "block_comment"],
    openers: &[
        ":", "=>", "=", "then", "else", "match", "do", "yield", "try", "catch", "finally", "for",
    ],
    ..BRACKETS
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
    owned: &["do_group"],
    align: &["then", "do_group", "elif_clause", "else_clause"],
    either: &["case_statement"],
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
    continuation: Continuation::Innermost(1),
    backslash: true,
    comma: false,
    openers: &["then", "do", "else", "in"],
};

static HCL: Nesting = Nesting {
    open: &[],
    close: &[],
    owned: &[],
    align: &[],
    either: &[],
    lists: &["config_file", "body", "function_arguments"],
    keep: &["heredoc_template", "comment", "quoted_template"],
    continuation: Continuation::Innermost(1),
    backslash: false,
    comma: false,
    openers: &[],
};

/// Protocol buffers continue a line by two levels, as `buf format` and
/// clang-format do.
static PROTO: Nesting = Nesting {
    open: &[],
    close: &[],
    owned: &[],
    align: &[],
    either: &[],
    lists: &[
        "source_file",
        "message_body",
        "enum_body",
        "service",
        "oneof",
        "extend",
        "field_options",
        "ranges",
        "reserved_field_names",
    ],
    keep: &["comment", "string"],
    continuation: Continuation::Innermost(2),
    backslash: false,
    comma: false,
    openers: &[],
};

static TOML: Nesting = Nesting {
    open: &[],
    close: &[],
    owned: &[],
    align: &[],
    either: &[],
    lists: &["document", "table", "table_array_element"],
    keep: &["string", "comment"],
    continuation: Continuation::None,
    backslash: false,
    comma: false,
    openers: &[],
};

static MAKE: Nesting = Nesting {
    open: &[],
    close: &[],
    owned: &[],
    align: &[],
    either: &[],
    lists: &["makefile"],
    keep: &["comment"],
    continuation: Continuation::None,
    backslash: true,
    comma: false,
    openers: &[],
};

/// The nesting for a language that uses generic nesting.
/// Dockerfiles: a line after one ending with `\` is one level in, and
/// heredocs keep their text.
static DOCKERFILE: Nesting = Nesting {
    open: &[],
    close: &[],
    owned: &[],
    align: &[],
    either: &[],
    lists: &["source_file"],
    keep: &["heredoc_block", "comment"],
    continuation: Continuation::None,
    backslash: true,
    comma: false,
    openers: &[],
};

/// Protocol Buffers' text format: a message may be in angle brackets,
/// and a value on a line after its field's name, or a string that
/// continues one, is a level in, as txtpbfmt has them.
static TEXTPROTO: Nesting = Nesting {
    open: &[("message_value", "<")],
    close: &[("message_value", ">")],
    owned: &[],
    align: &[],
    either: &[],
    // A value's strings among them: each lines up with the first.
    lists: &[
        "document",
        "message",
        "message_list",
        "scalar_list",
        "scalar_value",
    ],
    keep: &[],
    continuation: Continuation::Innermost(1),
    backslash: false,
    comma: false,
    openers: &[],
};

pub(crate) fn nesting_for(lang: Lang) -> &'static Nesting {
    match lang {
        Lang::Nix => &NIX,
        Lang::Dart => &DART,
        Lang::Scala => &SCALA,
        Lang::TextProto => &TEXTPROTO,
        Lang::Dockerfile => &DOCKERFILE,
        Lang::Bash => &BASH,
        Lang::Hcl | Lang::Terraform => &HCL,
        Lang::Proto => &PROTO,
        Lang::Toml => &TOML,
        Lang::Make => &MAKE,
        _ => &BRACKETS,
    }
}

pub(crate) fn indent(cx: &Cx, nest: &Nesting) -> Indentation {
    if inside(cx, nest.keep).is_some() {
        return Indentation::Keep;
    }
    if cx.lang == Lang::Bash
        && let Some(indent) = super::bash::indent(cx)
    {
        return indent;
    }
    // The parser can close an unfinished body with a missing token
    // before the new line. Give its opener precedence over recovery.
    if cx.blank
        && matches!(cx.lang, Lang::Nix | Lang::Scala | Lang::Dart)
        && let Some(t) = last_token_before(cx, cx.root, cx.start)
        && (nest.openers.contains(&t.kind()) || bracket(t) == Some(Bracket::Open))
    {
        return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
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
    if cx.blank
        && let Some(t) = last_token_before(cx, cx.root, cx.start)
        && nest.openers.contains(&t.kind())
    {
        return cx.bol_column(t.start_byte()) + level;
    }
    if nest.comma
        && cx.blank
        && let Some(t) = last_token_before(cx, cx.root, cx.start)
        && t.kind() == ","
    {
        return cx.bol_column(t.start_byte());
    }
    // A blank line after a line ending with `\` continues it: the tree
    // can't tell, since the blank line ends the statement.
    if nest.backslash
        && (cx.blank || nest.continuation == Continuation::None)
        && let Some(prev) = cx.prev_nonblank_line()
        && ends_with_backslash(cx, prev)
    {
        let continuing = prev > 0 && ends_with_backslash(cx, prev - 1);
        let indent = cx.line_indent(prev);
        return if continuing { indent } else { indent + level };
    }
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
        let mut prev = node.prev_named_sibling();
        while let Some(s) = prev
            && s.is_extra()
        {
            prev = s.prev_named_sibling();
        }
        if let Some(s) = prev
            && nest.align.contains(&s.kind())
            && cx.standalone(s)
        {
            return cx.column(s.start_byte());
        }
        if encloses(cx, nest, p) != Some(Enclosed::Body) {
            return cx.bol_column(p.start_byte());
        }
    }
    // The nodes that started on an earlier line inside the nesting node:
    // the statement this line continues.
    let mut inner: Option<Node> = None;
    if cx.lang == Lang::Scala && node.is_some_and(scala_block) {
        n = node;
    }
    while let Some(a) = n {
        // Scala 3's offside blocks begin at their first statement.
        // Anchor these to the introducing expression, including when
        // several ancestors start at the first token on this line.
        if cx.lang == Lang::Scala
            && scala_block(a)
            && let Some(parent) = a.parent()
        {
            return cx.bol_column(parent.start_byte()) + level;
        }
        if let Some(e) = encloses(cx, nest, a) {
            let start = match a.parent() {
                Some(p) if nest.owned.contains(&a.kind()) => p.start_byte(),
                _ => a.start_byte(),
            };
            let base = cx.bol_column(start);
            if e == Enclosed::Closing {
                return base;
            }
            if let Some(col) = continued(cx, nest, inner) {
                return col;
            }
            if nest.either.contains(&a.kind()) && !cx.blank && cx.current() == base {
                return base;
            }
            return base + level;
        }
        if a.start_byte() < cx.start
            && a.parent().is_some()
            && !nest.lists.contains(&a.kind())
            && !a.is_error()
        {
            inner = inner.or(Some(a));
        }
        n = a.parent();
    }
    continued(cx, nest, inner).unwrap_or(0)
}

fn scala_block(node: Node) -> bool {
    matches!(node.kind(), "indented_block" | "indented_cases")
}

fn ends_with_backslash(cx: &Cx, line: usize) -> bool {
    let end = cx.text.line_end(line);
    end > cx.text.line_start(line) && cx.text.byte_at(end - 1) == Some(b'\\')
}

/// The column of a line that continues `inner`, the innermost node it
/// continues.
fn continued(cx: &Cx, nest: &Nesting, inner: Option<Node>) -> Option<usize> {
    let (node, levels) = match nest.continuation {
        Continuation::None => return None,
        Continuation::Innermost(n) => (inner?, n),
    };
    Some(cx.bol_column(node.start_byte()) + levels * cx.opts.offset)
}

/// Where a line is in a nesting node.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Enclosed {
    /// In its body.
    Body,
    /// At its closing token, or at another part of it that lines up with
    /// its first line.
    Closing,
}

/// Whether the line is inside a bracketed or keyword-delimited part of
/// `node` that opens on an earlier line, and where.
fn encloses(cx: &Cx, nest: &Nesting, node: Node) -> Option<Enclosed> {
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
                    || (open_kw && depth == 0 && nest.align.contains(&c.kind())));
            return Some(if closing {
                Enclosed::Closing
            } else {
                Enclosed::Body
            });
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
        return Some(Enclosed::Body);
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
    // Brackets the parser closed with a missing one after the line, as
    // while typing a block, leave the tree right about the line.
    if !error_before(cx, cx.root, cx.text.line_end(cx.line)) {
        return None;
    }
    // A line after a broken line that ends with an operator continues it.
    if let Some(t) = last_token_before(cx, cx.root, cx.start)
        && continues(t)
        && t.parent().is_some_and(|p| p.has_error())
    {
        // Splitting a line comment between its slashes leaves no
        // left operand for a division on the first line.
        if t.kind() == "/" && cx.standalone(t) && cx.starts_with("/") {
            return by_brackets(cx, align_in_parens);
        }
        // A dot after a semicolon or a block, or before the next block, cannot
        // continue a method chain.
        if t.kind() == "."
            && (cx.starts_with("{")
                || last_token_before(cx, cx.root, t.start_byte()).is_some_and(|prev| {
                    prev.kind() == ";"
                        || (prev.kind() == "}"
                            && prev.parent().is_some_and(|p| p.kind() == "block"))
                }))
        {
            return by_brackets(cx, align_in_parens);
        }
        let line = cx.text.line_of(t.start_byte());
        let base = cx.line_indent(line);
        let first = line == 0
            || last_token_before(cx, cx.root, cx.text.line_start(line))
                .is_none_or(|p| !continues(p));
        return Some(if first { base + cx.opts.offset } else { base });
    }
    // A blank line after a method call on a line of its own, in a
    // statement not ended yet, continues the chain.
    if cx.blank
        && let Some(t) = last_token_before(cx, cx.root, cx.start)
        && !matches!(t.kind(), ";" | "," | "{" | "}")
    {
        let line = cx.text.line_of(t.start_byte());
        let first = cx.first_nonblank(line);
        if cx.text.byte_at(first) == Some(b'.') && cx.text.byte_at(first + 1) != Some(b'.') {
            return Some(cx.line_indent(line));
        }
    }
    by_brackets(cx, align_in_parens)
}

/// [`recover`] for a language none of whose lines an operator continues,
/// as in CSS, where a `.` or a `+` that ends a line is a selector's: the
/// brackets alone.
pub(crate) fn recover_by_brackets(cx: &Cx) -> Option<usize> {
    by_brackets(cx, false)
}

fn by_brackets(cx: &Cx, align_in_parens: bool) -> Option<usize> {
    let open = unclosed(cx)?;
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

/// The bracket that decides a line in code that doesn't parse: the
/// innermost one opened before the line and not closed. None where the
/// tree is right about the line: its errors come after it, or the parser
/// closed the bracket with a missing one.
pub(crate) fn unclosed<'a>(cx: &Cx<'a>) -> Option<Node<'a>> {
    if !error_before(cx, cx.root, cx.text.line_end(cx.line)) {
        return None;
    }
    // A line that starts with a closing bracket goes by the bracket of
    // its kind, whatever else is open inside that one.
    let closer = (!cx.blank)
        .then(|| cx.smallest_at(cx.bol))
        .filter(|n| n.start_byte() == cx.bol && bracket(*n) == Some(Bracket::Close));
    let own = closer.and_then(|n| {
        let mut closers = vec![closer_kind(n.kind())];
        unmatched_open(cx, cx.root, cx.start, &mut closers, true)
    });
    let open = match own {
        Some(open) => open,
        None => unmatched_open(cx, cx.root, cx.start, &mut Vec::new(), false)?,
    };
    if closed_after(cx, open) && !cx.smallest_at(cx.start).is_error() {
        return None;
    }
    Some(open)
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

/// Whether `node` has an error, or a missing node, that starts before
/// `pos`.
fn error_before<'a>(cx: &Cx<'a>, node: Node<'a>, pos: usize) -> bool {
    // With a list of its own, not the stack, which a tree as deep as
    // random keys can make it would run out of.
    let mut todo = vec![node];
    while let Some(n) = todo.pop() {
        if !n.has_error() || n.start_byte() >= pos {
            continue;
        }
        if n.is_error() || n.is_missing() {
            return true;
        }
        todo.extend(cx.kids_before(n, pos));
    }
    false
}

/// The last token that ends at or before `pos`, other than comments.
pub(crate) fn last_token_before<'a>(cx: &Cx<'a>, node: Node<'a>, pos: usize) -> Option<Node<'a>> {
    // Each level's children still to look at, the innermost level last:
    // a list of its own, as a deep tree would run the stack out.
    let mut levels = vec![cx.kids_before(node, pos)];
    while let Some(kids) = levels.last_mut() {
        let Some(c) = kids.pop() else {
            levels.pop();
            continue;
        };
        // Comments are extras; so are the ERROR nodes around tokens the
        // parser skipped, which count.
        // Empty nodes (Python's block after a `:` at the end) aren't
        // tokens.
        if c.is_missing() || (c.is_extra() && !c.is_error()) || c.start_byte() == c.end_byte() {
            continue;
        }
        if c.child_count() == 0 {
            if c.end_byte() <= pos {
                return Some(c);
            }
            // A token that reaches past `pos`: none at this level.
            levels.pop();
            continue;
        }
        levels.push(cx.kids_before(c, pos));
    }
    None
}

/// The innermost opening bracket token before `limit` that isn't closed
/// before it. Subtrees without errors that end before `limit` are
/// balanced, so they are skipped. `closers` are the closing brackets
/// met so far, going back, that nothing has opened yet: a bracket opens
/// the last of them if it is of its kind, and otherwise something else
/// was closed around it and it counts for nothing. With `own`, the
/// bracket that opens the first of `closers`, a line's own.
fn unmatched_open<'a>(
    cx: &Cx<'a>,
    node: Node<'a>,
    limit: usize,
    closers: &mut Vec<&'static str>,
    own: bool,
) -> Option<Node<'a>> {
    for &c in cx.kids_before(node, limit).iter().rev() {
        if c.child_count() == 0 {
            match bracket(c) {
                Some(Bracket::Close) => closers.push(closer_kind(c.kind())),
                Some(Bracket::Open) => match closers.last() {
                    None => return Some(c),
                    Some(&k) if k == closer_of(c.kind()) => {
                        closers.pop();
                        if own && closers.is_empty() {
                            return Some(c);
                        }
                    }
                    Some(_) => {}
                },
                None => {}
            }
        } else if (c.has_error() || c.end_byte() > limit)
            && let Some(o) = unmatched_open(cx, c, limit, closers, own)
        {
            return Some(o);
        }
    }
    None
}

/// The closing bracket for an opening one.
fn closer_of(open: &str) -> &'static str {
    match open {
        "(" | "$(" => ")",
        "((" | "$((" => "))",
        "[" | "#[" | "#![" => "]",
        "${{" => "}}",
        _ => "}",
    }
}

/// A closing bracket's kind, as [`closer_of`] names it.
fn closer_kind(close: &str) -> &'static str {
    match close {
        ")" => ")",
        "))" => "))",
        "]" => "]",
        "}}" => "}}",
        _ => "}",
    }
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
