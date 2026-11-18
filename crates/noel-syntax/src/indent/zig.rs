//! Zig, as `zig fmt` indents it.
//!
//! `zig fmt` doesn't indent a line from the line its parent starts on. It
//! keeps a stack of scopes, one for each construct that may indent what
//! is inside it, and a line break indents only the innermost scope open
//! where it falls, once: a line is as many levels in as scopes around it
//! have had a line break of their own. So the list here is one level in,
//! not two, as the operator's scope has ended where the list starts:
//!
//! ```text
//! log.info("{s}: " ++
//!     "{d}", .{
//!     name,
//!     count,
//! });
//! ```
//!
//! The scopes and their rules are those of `zig fmt`'s renderer, read
//! from tree-sitter-zig's nodes. A line's column is counted from the
//! statement, container member or switch case around it, whose own line
//! is taken as it is.

use std::collections::HashMap;

use tree_sitter::Node;

use super::{Cx, Indentation, children, generic};

/// What kind of scope: `zig fmt` treats the last three specially.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Normal,
    /// After `=`.
    AfterEquals,
    /// After a binary operator.
    Binop,
    /// A field access, from its object on.
    FieldAccess,
}

/// Where a scope ends.
#[derive(Clone, Copy, Debug)]
enum End {
    /// Before the token that starts here: a closing bracket, or `else`.
    Before(usize),
    /// After the token that ends here, and the line break after it.
    After(usize),
}

#[derive(Clone, Copy, Debug)]
struct Scope {
    /// The node that opens it, and which of the node's scopes it is.
    id: (usize, u8),
    kind: Kind,
    /// The start of the token the scope opens before.
    push: usize,
    end: End,
}

impl Scope {
    /// Whether the scope is open at the line break before `gap`, the
    /// last token before which is `prev`.
    fn around_gap(&self, prev: &Node, gap: usize) -> bool {
        self.push <= prev.start_byte()
            && match self.end {
                End::Before(close) => close >= gap,
                End::After(end) => end >= prev.end_byte(),
            }
    }

    /// Whether the scope is open where the token at `pos` is written.
    fn around_token(&self, pos: usize) -> bool {
        self.push <= pos
            && match self.end {
                End::Before(close) => close > pos,
                End::After(end) => end > pos,
            }
    }
}

const CONTAINERS: &[&str] = &[
    "struct_declaration",
    "enum_declaration",
    "union_declaration",
    "opaque_declaration",
];

const MEMBERS: &[&str] = &[
    "container_field",
    "function_declaration",
    "variable_declaration",
    "test_declaration",
    "comptime_declaration",
    "using_namespace_declaration",
];

const LOOPS: &[&str] = &[
    "if_statement",
    "if_expression",
    "if_type_expression",
    "while_statement",
    "while_expression",
    "for_statement",
    "for_expression",
];

pub(crate) fn indent(cx: &Cx) -> Indentation {
    // The lines of a multiline string, and the comments between them,
    // line up with its first.
    if let Some(s) = string_around(cx, cx.bol)
        && s.start_byte() < cx.start
    {
        return Indentation::Column(cx.column(s.start_byte()));
    }
    // Code that doesn't parse goes by the brackets around the line, but
    // only where the error is in the declaration or statement the line
    // is counted from: one further up the file doesn't matter.
    let target = Target::new(cx);
    if target.anchor.is_none_or(|a| a.has_error())
        && let Some(col) = generic::recover(cx, false)
    {
        return Indentation::Column(col);
    }
    // With nothing to count from, inside an error, the brackets decide
    // again: only the file's own members start in the first column.
    if target.anchor.is_none() && target.path.iter().any(|n| n.is_error()) {
        return generic::indent(cx, &generic::BRACKETS);
    }
    Indentation::Column(column(cx, &target))
}

/// The line being indented: where it starts, and what it is counted
/// from.
struct Target<'a> {
    /// A blank line or a comment is indented as the line break before it
    /// leaves things; a token, as the scopes around it stand.
    gap: bool,
    pos: usize,
    /// The token at `pos`, or for a gap the smallest node around it.
    at: Node<'a>,
    /// The nodes from `at` out to the anchor.
    path: Vec<Node<'a>>,
    /// The nearest statement, member or case around the line that starts
    /// before it. The file's own members have none.
    anchor: Option<Node<'a>>,
}

impl<'a> Target<'a> {
    fn new(cx: &Cx<'a>) -> Target<'a> {
        let gap = cx.blank || is_comment(token_at(cx, cx.bol));
        let pos = if cx.blank { cx.start } else { cx.bol };
        let at = if gap {
            cx.smallest_at(pos)
        } else {
            token_at(cx, pos)
        };
        let mut n = Some(at);
        let mut anchor = None;
        let mut path = Vec::new();
        while let Some(node) = n {
            path.push(node);
            if is_anchor(node) && node.start_byte() < pos {
                anchor = Some(node);
                break;
            }
            n = node.parent();
        }
        Target {
            gap,
            pos,
            at,
            path,
            anchor,
        }
    }
}

/// The multiline string `pos` is in, or in a comment of.
fn string_around<'a>(cx: &Cx<'a>, pos: usize) -> Option<Node<'a>> {
    // A string's only children are its comments.
    let n = cx.smallest_at(pos);
    [Some(n), n.parent()]
        .into_iter()
        .flatten()
        .find(|n| n.kind() == "multiline_string")
}

fn is_comment(n: Node) -> bool {
    n.kind() == "comment"
}

/// Whether `n` starts in a state `zig fmt` indents from: a statement of
/// a block, a member of a container or of the file, or a switch case.
fn is_anchor(n: Node) -> bool {
    if !n.is_named() || is_comment(n) {
        return false;
    }
    if n.kind() == "switch_case" {
        return true;
    }
    match n.parent().map(|p| p.kind()) {
        // In code that doesn't parse, what an error holds: a statement
        // of a block whose closing brace the block being typed inside
        // it has taken.
        Some("block" | "ERROR") => true,
        Some(k) if k == "source_file" || CONTAINERS.contains(&k) => MEMBERS.contains(&n.kind()),
        _ => false,
    }
}

/// The token at `pos`: the leaf there, a multiline string being one.
fn token_at<'a>(cx: &Cx<'a>, pos: usize) -> Node<'a> {
    let n = cx
        .root
        .descendant_for_byte_range(pos, pos + 1)
        .unwrap_or(cx.root);
    match n.parent() {
        Some(p) if p.kind() == "multiline_string" => p,
        _ => n,
    }
}

/// The last token that ends at or before `pos`, comments aside.
fn token_before<'a>(cx: &Cx<'a>, mut pos: usize) -> Option<Node<'a>> {
    loop {
        while pos > 0 && matches!(cx.text.byte_at(pos - 1), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            pos -= 1;
        }
        if pos == 0 {
            return None;
        }
        let n = token_at(cx, pos - 1);
        if n.id() == cx.root.id() {
            return None;
        }
        if is_comment(n) && n.start_byte() < pos {
            pos = n.start_byte();
            continue;
        }
        return Some(n);
    }
}

/// The first token at or after `pos`, comments aside.
fn token_after<'a>(cx: &Cx<'a>, mut pos: usize) -> Option<Node<'a>> {
    let len = cx.text.len();
    loop {
        while pos < len && matches!(cx.text.byte_at(pos), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            pos += 1;
        }
        if pos >= len {
            return None;
        }
        let n = token_at(cx, pos);
        if n.id() == cx.root.id() {
            return None;
        }
        if is_comment(n) && n.end_byte() > pos {
            pos = n.end_byte();
            continue;
        }
        return Some(n);
    }
}

/// Whether a line break, or a multiline string, which starts a line of
/// its own, follows the token `t`.
fn breaks_after(cx: &Cx, t: Node) -> bool {
    token_after(cx, t.end_byte()).is_some_and(|next| {
        next.kind() == "multiline_string"
            || cx.text.line_of(next.start_byte()) > cx.text.line_of(t.start_byte())
    })
}

/// Where the last character of `n` starts: of a `)` or a `|`, or in code
/// that doesn't parse, of anything.
fn last_char(cx: &Cx, n: Node) -> usize {
    let mut pos = n.end_byte().saturating_sub(1);
    while pos > n.start_byte() && cx.text.byte_at(pos).is_some_and(|b| b & 0xC0 == 0x80) {
        pos -= 1;
    }
    pos
}

/// The end of `n` without the `;` that ends it as a statement.
fn end_without_semicolon(n: Node) -> usize {
    let count = n.child_count();
    if count >= 2
        && let Some(last) = n.child(count - 1)
        && last.kind() == ";"
        && let Some(prev) = n.child(count - 2)
    {
        return end_without_semicolon(prev);
    }
    n.end_byte()
}

/// `n` without the statements that only wrap it.
fn unwrapped(n: Node) -> Node {
    match n.kind() {
        "expression_statement" | "labeled_statement" => {
            let inner =
                children(n).find(|c| c.is_named() && !is_comment(*c) && c.kind() != "block_label");
            inner.map_or(n, unwrapped)
        }
        _ => n,
    }
}

fn is_block(n: Node) -> bool {
    matches!(
        unwrapped(n).kind(),
        "block" | "block_expression" | "labeled_type_expression"
    )
}

/// The scope of a bracketed node: from its opening bracket to before its
/// closing one.
fn bracket_scope(n: Node, slot: u8, open: &str) -> Option<Scope> {
    // A block may hold thousands of statements: its brackets are looked
    // for from its ends, not among all its children.
    let mut cursor = n.walk();
    let first = n
        .children(&mut cursor)
        .find(|c| !c.is_named() && c.kind() == open)?;
    let close = match open {
        "(" => ")",
        "[" => "]",
        _ => "}",
    };
    let is_close = |c: &Node| !c.is_named() && c.kind() == close && !c.is_missing();
    let last = n
        .child(n.child_count().checked_sub(1)?)
        .filter(is_close)
        // An array type's element type follows its `]`, and a `for`'s
        // captures and body its `)`.
        .or_else(|| match n.kind() {
            "array_type" | "for_statement" | "for_expression" => children(n).rev().find(is_close),
            _ => None,
        });
    Some(Scope {
        id: (n.id(), slot),
        kind: Kind::Normal,
        push: first.start_byte(),
        end: End::Before(last.map_or(n.end_byte(), |c| c.start_byte())),
    })
}

/// The scopes `n` opens, in order.
fn scopes_of(cx: &Cx, n: Node, out: &mut Vec<Scope>) {
    let id = n.id();
    let after = |kind, push: usize, end: usize| Scope {
        id: (id, 0),
        kind,
        push,
        end: End::After(end),
    };
    match n.kind() {
        "block" | "initializer_list" | "switch_expression" | "error_set_declaration" => {
            out.extend(bracket_scope(n, 0, "{"));
        }
        k if CONTAINERS.contains(&k) => out.extend(bracket_scope(n, 0, "{")),
        "call_expression" | "arguments" | "parameters" | "parenthesized_expression" => {
            out.extend(bracket_scope(n, 0, "("));
        }
        "array_type" => out.extend(bracket_scope(n, 0, "[")),
        // An index, but not a slice.
        "index_expression" => {
            if n.child_by_field_name("index")
                .is_some_and(|i| i.kind() != "range_expression")
            {
                out.extend(bracket_scope(n, 0, "["));
            }
        }
        "field_expression" => {
            if n.child_by_field_name("object").is_some() {
                out.push(after(Kind::FieldAccess, n.start_byte(), n.end_byte()));
            }
        }
        "binary_expression" => {
            if let Some(op) = n.child_by_field_name("operator") {
                out.push(after(Kind::Binop, op.start_byte(), n.end_byte()));
            }
        }
        // A field's value in an initializer has no scope of its own.
        "assignment_expression" => {
            if n.parent().is_none_or(|p| p.kind() != "initializer_list")
                && let Some(op) = n.child_by_field_name("operator")
            {
                out.push(after(Kind::AfterEquals, op.start_byte(), n.end_byte()));
            }
        }
        // A declaration, and an assignment, which the grammar takes for
        // one.
        "variable_declaration" => {
            if let Some(op) = children(n).find(|c| !c.is_named() && c.kind().ends_with('=')) {
                out.push(after(
                    Kind::AfterEquals,
                    op.start_byte(),
                    end_without_semicolon(n),
                ));
            }
        }
        // A field's default value, when it is on a line of its own.
        "container_field" => {
            if let Some(eq) = children(n).find(|c| !c.is_named() && c.kind() == "=")
                && breaks_after(cx, eq)
            {
                out.push(after(Kind::AfterEquals, eq.start_byte(), n.end_byte()));
            }
        }
        "catch_expression" => {
            if let Some(kw) = children(n).find(|c| !c.is_named() && c.kind() == "catch") {
                out.push(after(Kind::Normal, kw.start_byte(), n.end_byte()));
            }
        }
        k if LOOPS.contains(&k) => {
            // A `for`'s inputs are a list, and so are its captures when
            // they end in a comma.
            if k.starts_with("for") {
                out.extend(bracket_scope(n, 2, "("));
                out.extend(captures(n));
            }
            branches(cx, n, out);
        }
        _ => {}
    }
}

/// The scope of a `for`'s captures that end in a comma, from the first
/// `|` to before the second.
fn captures(n: Node) -> Option<Scope> {
    let payload = children(n).find(|c| c.kind() == "payload")?;
    let count = payload.child_count();
    let close = payload.child(count.checked_sub(1)?)?;
    let comma = payload.child(count.checked_sub(2)?)?;
    (comma.kind() == "," && close.kind() == "|").then(|| Scope {
        id: (n.id(), 3),
        kind: Kind::Normal,
        push: payload.start_byte(),
        end: End::Before(close.start_byte()),
    })
}

/// The scopes of an `if`, `while` or `for`: one for a body that isn't a
/// block and is on a line of its own, and then one for such an `else`.
fn branches(cx: &Cx, n: Node, out: &mut Vec<Scope>) {
    let kids: Vec<Node> = children(n).filter(|c| !is_comment(*c)).collect();
    // The `else` and what follows it, in an `else_clause` or not.
    let else_at = kids
        .iter()
        .position(|c| c.kind() == "else_clause" || (!c.is_named() && c.kind() == "else"));
    let head = &kids[..else_at.unwrap_or(kids.len())];
    // The last token before the body: `)`, or a payload's second `|`.
    let Some(prefix_at) = head
        .iter()
        .rposition(|c| c.kind() == "payload" || (!c.is_named() && c.kind() == ")"))
    else {
        return;
    };
    let prefix = head[prefix_at];
    // The body may be a keyword: `null`, `unreachable`.
    let Some(body) = head.get(prefix_at + 1) else {
        return;
    };
    let last_token = |n: Node| last_char(cx, n);
    let starts_string = |n: Node| token_at(cx, n.start_byte()).kind() == "multiline_string";
    let line = |pos: usize| cx.text.line_of(pos);
    let indent_then = !is_block(*body)
        && (line(prefix.start_byte().max(last_token(prefix))) != line(body.start_byte())
            || starts_string(*body));
    let tail: Vec<Node> = match else_at.map(|i| kids[i]) {
        Some(c) if c.kind() == "else_clause" => children(c).filter(|c| !is_comment(*c)).collect(),
        Some(_) => kids[else_at.unwrap_or(0)..].to_vec(),
        None => Vec::new(),
    };
    if indent_then {
        out.push(Scope {
            id: (n.id(), 0),
            kind: Kind::Normal,
            push: last_token(prefix),
            end: match tail.first() {
                Some(e) => End::Before(e.start_byte()),
                None => End::After(end_without_semicolon(n)),
            },
        });
    }
    let Some(else_token) = tail.first() else {
        return;
    };
    let Some(alt) = tail[1..].iter().find(|c| c.kind() != "payload") else {
        return;
    };
    let nested =
        LOOPS.contains(&unwrapped(*alt).kind()) || unwrapped(*alt).kind() == "switch_expression";
    if (indent_then && !is_block(*alt) && !nested) || starts_string(*alt) {
        let last_else = tail[1..]
            .iter()
            .find(|c| c.kind() == "payload")
            .map_or(else_token.start_byte(), |p| last_token(*p));
        out.push(Scope {
            id: (n.id(), 1),
            kind: Kind::Normal,
            push: last_else,
            end: End::After(end_without_semicolon(n)),
        });
    }
}

/// The scopes of `from` and the nodes around it up to `anchor` that
/// `keep` holds for, outermost first.
fn stack(cx: &Cx, from: Node, anchor: Node, keep: impl Fn(&Scope) -> bool) -> Vec<Scope> {
    let mut out = Vec::new();
    let mut found = Vec::new();
    let mut n = Some(from);
    while let Some(node) = n {
        found.clear();
        scopes_of(cx, node, &mut found);
        out.extend(found.iter().rev().filter(|s| keep(s)).copied());
        if node.id() == anchor.id() {
            break;
        }
        n = node.parent();
    }
    out.reverse();
    // Outer nodes open their scopes first, but for a field access,
    // which opens its own before its object.
    out.sort_by_key(|s| s.push);
    out
}

/// The scopes that have had their line break.
type Realized = HashMap<(usize, u8), bool>;

fn realized(map: &Realized, s: &Scope) -> bool {
    map.get(&s.id).copied().unwrap_or(false)
}

/// A line break with `stack` open: the innermost scope is indented, if
/// it isn't yet.
fn line_break(stack: &[Scope], map: &mut Realized) {
    let Some(mut top) = stack.len().checked_sub(1) else {
        return;
    };
    // An operator after a `=` that has had its line break doesn't
    // indent again.
    if top >= 1
        && stack[top].kind == Kind::Binop
        && stack[top - 1].kind == Kind::AfterEquals
        && realized(map, &stack[top - 1])
    {
        return;
    }
    // A chain of field accesses indents once, at its outermost.
    if stack[top].kind == Kind::FieldAccess {
        while top > 0 && stack[top - 1].kind == Kind::FieldAccess {
            top -= 1;
        }
    }
    map.insert(stack[top].id, true);
}

/// Where the innermost thing that `zig fmt` renders comments and
/// separators at the level of starts, looking from `from` out to
/// `anchor`: a statement, a member, a field's value in an initializer,
/// the last argument of a call that ends in a comma, a parameter.
fn space_start(from: Node, anchor: Node) -> usize {
    let mut n = from;
    loop {
        if n.id() == anchor.id() {
            return n.start_byte();
        }
        let Some(p) = n.parent() else {
            return n.start_byte();
        };
        match p.kind() {
            "block" | "parameters" => return n.start_byte(),
            "initializer_list" => {
                return match n.kind() {
                    "assignment_expression" => n
                        .child_by_field_name("right")
                        .map_or(n.start_byte(), |r| r.start_byte()),
                    _ => p.start_byte() + 1,
                };
            }
            "switch_expression" if n.kind() == "switch_case" => return n.start_byte(),
            "call_expression" | "arguments" => {
                let count = p.child_count();
                let comma = count >= 2 && p.child(count - 2).is_some_and(|c| c.kind() == ",");
                let last = count >= 3 && p.child(count - 3).is_some_and(|c| c.id() == n.id());
                if comma && last {
                    return n.start_byte();
                }
            }
            k if CONTAINERS.contains(&k) || k == "source_file" => {
                if matches!(n.kind(), "container_field" | "variable_declaration") {
                    return n.start_byte();
                }
            }
            _ => {}
        }
        n = p;
    }
}

/// After a multiline string, what follows is a level out: its scope
/// loses its indentation until the next line break, unless the string
/// is at the level separators are written at, or a `:` follows.
fn after_string(cx: &Cx, string: Node, anchor: Node, map: &mut Realized) {
    let open = stack(cx, string, anchor, |s| s.around_token(string.start_byte()));
    let Some(top) = open.last() else {
        return;
    };
    let colon = token_after(cx, string.end_byte()).is_some_and(|t| t.kind() == ":");
    if !colon && realized(map, top) && top.push >= space_start(string, anchor) {
        map.insert(top.id, false);
    }
}

/// Whether the token `t` opens the block that is the body of an `if`,
/// `while` or `for`: a line break before it, after a condition that
/// spans lines, indents nothing.
fn opens_body(t: Node) -> bool {
    if t.is_named() || t.kind() != "{" {
        return false;
    }
    let Some(block) = t.parent().filter(|p| p.kind() == "block") else {
        return false;
    };
    let mut n = block;
    while let Some(p) = n.parent() {
        match p.kind() {
            "block_expression" | "labeled_statement" | "labeled_type_expression"
                if p.start_byte() == block.start_byte() =>
            {
                n = p;
            }
            k if LOOPS.contains(&k) => {
                // The body, not what follows `else`.
                return p.child_by_field_name("body").map_or_else(
                    || {
                        children(p)
                            .take_while(|c| c.kind() != "else")
                            .any(|c| c.id() == n.id())
                    },
                    |b| b.id() == n.id(),
                );
            }
            _ => return false,
        }
    }
    false
}

fn column(cx: &Cx, t: &Target) -> usize {
    let (gap, target, at, path) = (t.gap, t.pos, t.at, &t.path);
    // The file's own members start in the first column.
    let Some(anchor) = t.anchor else {
        return 0;
    };
    let base = cx.bol_column(anchor.start_byte());
    let mut map = Realized::new();
    let mut line = cx.text.line_of(anchor.start_byte()) + 1;
    while line <= cx.line {
        let pos = cx.first_nonblank(line);
        let last = line == cx.line;
        if pos == cx.text.line_end(line) && !last {
            line += 1;
            continue;
        }
        // Inside a multiline string, nothing changes.
        if string_around(cx, pos).is_some_and(|s| s.start_byte() < pos) {
            line += 1;
            continue;
        }
        let here = if last { target } else { pos };
        let Some(prev) = token_before(cx, here) else {
            line += 1;
            continue;
        };
        if prev.start_byte() < anchor.start_byte() {
            line += 1;
            continue;
        }
        let token = token_at(cx, pos);
        let comment = pos == cx.text.line_end(line) || is_comment(token);
        if prev.kind() == "multiline_string" && prev.end_byte() <= here {
            // The string's last line break has been and gone.
            if !comment {
                after_string(cx, prev, anchor, &mut map);
            }
        } else if comment || !opens_body(token) {
            let open = stack(cx, prev, anchor, |s| s.around_gap(&prev, here));
            line_break(&open, &mut map);
        }
        if last {
            break;
        }
        // The lines of a statement that ends before the target change
        // nothing outside it, nor do the statements after it up to the
        // one the target is in.
        let on_path = |n: Node| path.iter().position(|p| p.id() == n.id());
        let mut next = line + 1;
        let mut n = Some(token);
        while let Some(node) = n {
            if on_path(node).is_some() {
                break;
            }
            if is_anchor(node) && node.start_byte() == pos && node.end_byte() <= target {
                next = match node.parent().and_then(on_path) {
                    Some(0) => cx.line,
                    Some(i) => cx.text.line_of(path[i - 1].start_byte()),
                    None => cx.text.line_of(last_char(cx, node)) + 1,
                };
            }
            n = node.parent();
        }
        line = next.max(line + 1);
    }
    let open = if gap {
        match token_before(cx, target) {
            Some(prev) if prev.start_byte() >= anchor.start_byte() => {
                // After a multiline string, the string's own level.
                if prev.kind() == "multiline_string" {
                    stack(cx, prev, anchor, |s| s.around_token(prev.start_byte()))
                } else {
                    stack(cx, prev, anchor, |s| s.around_gap(&prev, target))
                }
            }
            _ => Vec::new(),
        }
    } else {
        stack(cx, at, anchor, |s| s.around_token(target))
    };
    let levels = open.iter().filter(|s| realized(&map, s)).count();
    base + levels * cx.opts.offset
}
