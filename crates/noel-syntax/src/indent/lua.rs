//! Lua, as the oracle Emacs's lua-ts-mode indents it: its rules in its
//! order, then c-ts-common's baseline rule in its `simple` list style.
//! What a function, a loop or an `if` holds is a level in from the first
//! thing around it that starts its line, and what closes it lines up
//! with that; a statement lines up with its block's first; a table's
//! first field and a call's first argument on lines of their own are a
//! level in, and the rest line up with them; a line that continues an
//! expression is a level in from where its statement starts.
//!
//! The mode's quirks are kept:
//!
//! - What a function passed as an argument, or in parentheses, holds is
//!   a level in from the `function` keyword, wherever on its line that
//!   is, and its `end` lines up with the keyword.
//! - A comment outside every statement stays where it is, as do the
//!   first line of a `--[[` comment and the lines of a long string or
//!   comment.
//! - A line that starts with `end` and has those three letters on it
//!   again, in whatever case, in a name or a comment too, goes a level
//!   out for each time: the mode counts them to line up `end end`. Where
//!   that is left of column 0, Emacs signals an error, and so does noel.
//!
//! lua-ts-mode matches node kinds with unanchored regexps, so `"do"` is
//! `do_statement` and `dot_index_expression` too, and a line that starts
//! with `a.b` among a call's arguments lines up with the call: the
//! matchers below look for the same text in a kind's name. A rule of
//! its that finds nothing to line up with leaves the line as it is,
//! and point too.
//!
//! While a block is being typed, with no `end` yet, the grammar gives no
//! block but an error with the block's tokens in it, where the mode
//! indents nothing. The standalone formatter and an electric newline
//! while typing at the end of the buffer go by the keyword or bracket
//! still open there ([`unfinished`]). Where the parser adds an `end`
//! itself the line can still belong to the block ([`closed_by_parser`]).
//! Editing existing code follows the mode's rules on the recovered tree.

use tree_sitter::Node;

use super::c_common::{self, Lists};
use super::rules::Site;
use super::{Cx, Indentation, children, generic};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    let mut site = Site::new(cx, &[]);
    if in_literal(&site) {
        return Indentation::Column(cx.current());
    }
    // Use the recovered tree when editing existing code. The standalone
    // formatter and RET while writing a new block use open delimiters.
    if !cx.opts.major_mode || cx.opts.typing_newline {
        if let Some(col) = unfinished(&site, cx) {
            return Indentation::Column(col);
        }
        // A blank or comment after an implicit closing token still
        // belongs to the block being typed.
        if site.node.is_none_or(|n| n.is_extra())
            && let Some(open) = closed_by_parser(cx)
        {
            site = site.with_parent(open);
        } else if let Some(col) = generic::recover(cx, false) {
            return Indentation::Column(col);
        }
    } else if cx.blank
        && !site.parent.is_error()
        && site
            .parent
            .child(0)
            .is_some_and(|n| matches!(n.kind(), "(" | "["))
        && c_common::prev_line_node(cx).and_then(|n| n.parent()) != Some(site.parent)
    {
        // Without a sibling starting the preceding line the list rule
        // asks for the previous sibling of a missing node.
        return Indentation::Error("Wrong type argument: integer-or-marker-p, nil".into());
    }
    if let Some(i) = end_again(&site, cx) {
        return i;
    }
    match column(&site, cx) {
        Some(col) => Indentation::Column(col),
        None => Indentation::Keep,
    }
}

/// `end end`: a line that starts with `end` goes a level out from the
/// first thing around it that starts its line, for each `end` on the
/// line after the first. Further out than column 0 is an error in
/// Emacs, whose `indent-line-to` takes no negative column.
fn end_again(s: &Site, cx: &Cx) -> Option<Indentation> {
    if !s.node.is_some_and(|n| has(n, "end")) {
        return None;
    }
    let count = ends(cx);
    if count < 2 {
        return None;
    }
    let Some(col) = standalone(cx, s.parent) else {
        return Some(Indentation::Keep);
    };
    let out = (count - 1) * cx.opts.offset;
    Some(match col.checked_sub(out) {
        Some(col) => Indentation::Column(col),
        None => Indentation::Error(format!("Wrong type argument: wholenump, -{}", out - col)),
    })
}

/// Whether `node`'s kind has `text` in its name.
fn has(node: Node, text: &str) -> bool {
    node.kind().contains(text)
}

/// The lines of a long string or comment after its first, and the
/// brackets that close it.
fn in_literal(s: &Site) -> bool {
    has(s.parent, "comment_content")
        || has(s.parent, "string_content")
        || s.node.is_some_and(|n| has(n, "]]"))
}

/// The column of the first node from `node` up that starts its line, as
/// treesit's `standalone-parent` finds it.
fn standalone(cx: &Cx, node: Node) -> Option<usize> {
    crate::up::chain(cx.root, node)
        .find(|a| cx.standalone(*a))
        .map(|a| cx.column(a.start_byte()))
}

/// How many times the line has `end` on it, in any case and anywhere, as
/// the mode counts them.
fn ends(cx: &Cx) -> usize {
    let line = cx
        .text
        .slice_string(cx.start..cx.text.line_end(cx.line))
        .to_ascii_lowercase();
    line.matches("end").count()
}

/// The declaration, `local x = ...`, that `node` is part of.
fn declaration<'a>(cx: &Cx<'a>, node: Option<Node<'a>>) -> Option<Node<'a>> {
    crate::up::ancestors(cx.root, node?).find(|a| a.kind() == "variable_declaration")
}

/// The column lua-ts-mode's rules give the line, or none where they
/// leave it alone.
fn column(s: &Site, cx: &Cx) -> Option<usize> {
    let offset = cx.opts.offset;
    let parent = s.parent;
    let grand = parent.parent();
    let node_is = |text: &str| s.node.is_some_and(|n| has(n, text));
    let parent_is = |text: &str| has(parent, text);
    let grand_is = |text: &str| grand.is_some_and(|g| has(g, text));
    let keep = Some(cx.current());

    // Comments outside every statement, and a long comment's first line.
    let long_comment = s
        .node
        .is_some_and(|n| n.kind() == "comment" && cx.has_at(n.start_byte() + 2, "[["));
    if (node_is("comment") && parent_is("chunk")) || long_comment || in_literal(s) {
        return keep;
    }

    // A table among a call's arguments, when there are several.
    let several = grand.is_some_and(|g| g.child_count() > 3);
    let last = grand.is_some_and(|g| {
        g.named_child_count()
            .checked_sub(1)
            .and_then(|i| g.named_child(i as u32))
            .is_some_and(|l| l.id() == parent.id())
    });
    let in_table = parent_is("table_constructor");
    let argument = in_table && grand_is("arguments");
    let first_field = node_is("field") && in_table && s.index() == Some(1);
    if node_is("field") && argument && several && last {
        return Some(standalone(cx, parent)? + offset);
    }
    if node_is("}") && argument && several && last {
        return standalone(cx, parent);
    }
    if first_field && several {
        return Some(cx.column(parent.start_byte()) + offset);
    }
    if node_is("}") && argument && several {
        return Some(cx.column(parent.start_byte()));
    }

    // What continues a declaration's value is a level in from the
    // declaration, if that starts its line.
    if (node_is("expression_list")
        && parent_is("assignment_statement")
        && grand_is("variable_declaration"))
        || (parent_is("binary_expression") && declaration(cx, s.node).is_some())
    {
        let d = declaration(cx, s.node)?;
        return cx.standalone(d).then(|| cx.column(d.start_byte()) + offset);
    }
    if parent_is("binary_expression") {
        let col = standalone(cx, parent)?;
        return Some(if cx.opts.continuation_lines {
            col + offset
        } else {
            col
        });
    }

    // A function that is an argument, or in parentheses.
    if parent_is("function_definition")
        && (grand_is("parenthesized_expression") || grand_is("arguments"))
    {
        if node_is("block") {
            return Some(cx.column(parent.start_byte()) + offset);
        }
        if node_is("end") {
            return Some(cx.column(parent.start_byte()));
        }
    }

    if [
        "do",
        "then",
        "elseif_statement",
        "else_statement",
        "until",
        "end",
        ")",
    ]
    .iter()
    .any(|t| node_is(t))
    {
        return standalone(cx, parent);
    }
    let first = s.node.is_some() && s.index() == Some(1);
    if [
        "function_declaration",
        "function_definition",
        "do_statement",
        "for_statement",
        "repeat_statement",
        "while_statement",
        "if_statement",
        "else_statement",
        "elseif_statement",
    ]
    .iter()
    .any(|t| parent_is(t))
        || (first && (parent_is("arguments") || parent_is("parameters")))
        || first_field
    {
        return Some(standalone(cx, parent)? + offset);
    }
    if parent_is("block") {
        return Some(cx.column(parent.start_byte()));
    }
    if parent_is("chunk") {
        return Some(0);
    }
    if parent_is("ERROR") {
        return keep;
    }
    c_common::baseline(s, cx, Lists::Simple, |n| has(n, "comment"))
}

/// The leaf after `node` in the tree, one with no text too, which
/// tree-sitter's own step to a sibling can pass over.
fn next_leaf<'a>(cx: &Cx<'a>, node: Node<'a>) -> Option<Node<'a>> {
    let up: Vec<Node> = crate::up::chain(cx.root, node).collect();
    for pair in up.windows(2) {
        let (n, parent) = (pair[0], pair[1]);
        let mut after = children(parent).skip_while(|c| c.id() != n.id()).skip(1);
        if let Some(mut next) = after.next() {
            while let Some(c) = next.child(0) {
                next = c;
            }
            return Some(next);
        }
    }
    None
}

/// The innermost function, loop, `if` or bracketed list that the parser
/// closed itself straight after the last token before the line, with an
/// `end` or a bracket the text doesn't have: a block being typed whose
/// tree is whole but for that.
fn closed_by_parser<'a>(cx: &Cx<'a>) -> Option<Node<'a>> {
    let mut last = generic::last_token_before(cx, cx.root, cx.start)?;
    loop {
        let next = next_leaf(cx, last)?;
        if next.is_missing() {
            let open = next.parent()?;
            // A syntax error inside the body can also leave the
            // parser needing an end. Keep the mode's margin there.
            if cx.opts.major_mode
                && open
                    .child_by_field_name("body")
                    .is_some_and(|body| body.has_error())
            {
                return None;
            }
            return Some(open);
        }
        // Past a comment between the token and the line.
        let comment = crate::up::chain(cx.root, next).find(|n| n.is_extra())?;
        if comment.is_error() || comment.end_byte() > cx.start {
            return None;
        }
        last = comment;
    }
}

/// What is open in an unfinished block's error.
#[derive(Clone, Copy)]
struct Open {
    /// Where its line is taken from: the keyword that heads it (`if` for
    /// a `then`), or the bracket.
    head: usize,
    /// Whether what it holds lines up from `head`'s own column, not its
    /// line's: a function's, straight after an opening parenthesis.
    exact: bool,
    /// For a bracket, the first thing after it on its line, which the
    /// rest lines up with.
    first: Option<usize>,
}

/// The column for a line in, or straight after, an error that holds an
/// unfinished block's tokens: a level in from the line of the keyword or
/// bracket still open before it, or lined up with that line for what
/// closes it. None when nothing is open there.
fn unfinished(s: &Site, cx: &Cx) -> Option<usize> {
    let error = if s.parent.is_error() {
        s.parent
    } else {
        children(s.parent)
            .rev()
            .find(|c| c.end_byte() <= cx.start && !(c.is_extra() && !c.is_error()))
            .filter(|c| c.is_error())?
    };
    let mut stack: Vec<Open> = Vec::new();
    let mut head: Option<usize> = None;
    let mut after_bracket: Option<usize> = None;
    for c in children(error) {
        if c.start_byte() >= cx.start {
            break;
        }
        let pos = c.start_byte();
        // The first thing after a bracket on its line.
        if let Some(open) = after_bracket.take()
            && cx.text.line_of(open) == cx.text.line_of(pos)
            && let Some(top) = stack.last_mut()
            && top.head == open
        {
            top.first = Some(pos);
        }
        if c.is_named() || c.is_missing() {
            continue;
        }
        let block = |head: usize| Open {
            head,
            exact: false,
            first: None,
        };
        match c.kind() {
            "if" | "while" | "for" => head = Some(pos),
            "elseif" => {
                stack.pop();
                head = Some(pos);
            }
            "then" | "do" => stack.push(block(head.take().unwrap_or(pos))),
            "else" => {
                stack.pop();
                stack.push(block(pos));
            }
            "repeat" => stack.push(block(pos)),
            "function" => {
                let exact = c.prev_sibling().is_some_and(|p| p.kind() == "(");
                stack.push(Open {
                    head: pos,
                    exact,
                    first: None,
                });
            }
            "(" | "{" | "[" => {
                stack.push(block(pos));
                after_bracket = Some(pos);
            }
            "end" | "until" | ")" | "}" | "]" => {
                stack.pop();
            }
            _ => {}
        }
    }
    let open = stack.last()?;
    let base = if open.exact {
        cx.column(open.head)
    } else {
        cx.bol_column(open.head)
    };
    let leaf = cx.smallest_at(cx.bol);
    let closes = !cx.blank
        && leaf.start_byte() == cx.bol
        && !leaf.is_named()
        && matches!(
            leaf.kind(),
            "end" | "until" | "else" | "elseif" | ")" | "}" | "]"
        );
    if closes {
        return Some(base);
    }
    Some(open.first.map_or(base + cx.opts.offset, |f| cx.column(f)))
}
