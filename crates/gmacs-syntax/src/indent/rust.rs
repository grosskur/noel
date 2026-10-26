//! Rust, as rustfmt indents it (block indentation, 4 columns): anything
//! that spans lines is one level in from the line where it starts, and a
//! closing bracket lines up with that line.

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, field_is, node_is, parent_is,
    rule,
};
use super::{Cx, children};

const BODIES: &[&str] = &[
    "block",
    "declaration_list",
    "field_declaration_list",
    "ordered_field_declaration_list",
    "enum_variant_list",
    "match_block",
];

/// What starts a line that continues the line before in a token tree:
/// method calls, binary operators, and match guards.
const CONTINUING: &[&str] = &[
    ".", "&&", "||", "+", "/", "%", "^", "if", "|", "&", "*", "-",
];

/// Of those, the ones that can also start an expression (`&x`, `|x| x`,
/// `if x {}`): they continue only a line that doesn't end a list item or
/// open a bracket.
const PREFIX: &[&str] = &["if", "|", "&", "*", "-"];

pub(crate) static TABLE: Table = Table {
    transparent: &[],
    keep: &[
        "string_literal",
        "raw_string_literal",
        "block_comment",
        "char_literal",
    ],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(node_is(&[")", "]", "}"]), ParentBol, Lvl(0)),
        rule(
            and(&[
                node_is(&[">"]),
                parent_is(&["type_arguments", "type_parameters"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(parent_is(&["source_file"]), Column0, Lvl(0)),
        // `where` and a body's brace on lines of their own line up with
        // the item: after a `where` clause, or a condition that spans
        // lines.
        rule(node_is(&["where_clause"]), ParentBol, Lvl(0)),
        // A return type too long for the signature's line.
        rule(
            and(&[
                node_is(&["->"]),
                parent_is(&["function_item", "function_signature_item"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        // `let ... else {` after an initializer that spans lines.
        rule(
            and(&[node_is(&["else"]), parent_is(&["let_declaration"])]),
            ParentBol,
            Lvl(0),
        ),
        // A match arm's block after a guard on a line of its own.
        rule(
            and(&[node_is(&["block"]), parent_is(&["match_arm"])]),
            ParentBol,
            Lvl(0),
        ),
        // What follows an attribute lines up with it.
        rule(Pred(after_attribute), Parent, Lvl(0)),
        rule(
            and(&[
                node_is(BODIES),
                field_is(&["body", "consequence", "alternative"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        // The method calls of a chain whose first part ends with a closing
        // bracket on a line of its own line up with that line:
        // `Foo {\n    a,\n}\n.build()`.
        rule(
            and(&[
                node_is(&["."]),
                parent_is(&["field_expression", "await_expression"]),
            ]),
            Fn(chain_after_closing_line),
            Lvl(0),
        ),
        // Macro arguments are token trees, without the structure of
        // expressions: a line starting with `.` or an operator continues
        // the line before.
        rule(
            and(&[node_is(CONTINUING), parent_is(&["token_tree"])]),
            Fn(continue_token_tree),
            Lvl(0),
        ),
        rule(parent_is(&["token_tree"]), Fn(after_open_line), Lvl(0)),
        // `A\n| B => ...`
        rule(
            and(&[node_is(&["|"]), parent_is(&["or_pattern"])]),
            ParentBol,
            Lvl(0),
        ),
        // Everything else continues its parent.
        rule(Always, ParentBol, Lvl(1)),
    ],
};

/// The receiver of a method call or field in a chain.
fn receiver(n: Node) -> Option<Node> {
    match n.kind() {
        "field_expression" => n.child_by_field_name("value"),
        "call_expression" | "generic_function" => n.child_by_field_name("function"),
        "await_expression" | "try_expression" | "index_expression" => n.named_child(0),
        _ => None,
    }
}

/// For a `.` line in a chain: if what comes before the chain's first `.`
/// line is block-like and spans lines, the indentation of the line where
/// it starts.
fn chain_after_closing_line(s: &Site, cx: &Cx) -> Option<usize> {
    let mut head = None;
    let mut n = Some(s.parent);
    while let Some(e) = n {
        if let Some(dot) = children(e).find(|c| c.kind() == ".")
            && cx.standalone(dot)
        {
            head = e.named_child(0);
        }
        n = receiver(e);
    }
    let head = head?;
    let multiline = cx.text.line_of(head.start_byte()) < cx.text.line_of(head.end_byte());
    (multiline && block_like(head)).then(|| cx.bol_column(head.start_byte()))
}

/// Whether `n` ends with a bracketed part, as a call, macro, struct, array
/// or block does: a chain after it doesn't need indenting to be read.
fn block_like(n: Node) -> bool {
    match n.kind() {
        "call_expression" | "macro_invocation" | "struct_expression" | "array_expression"
        | "block" | "async_block" | "const_block" | "unsafe_block" | "if_expression"
        | "match_expression" | "while_expression" | "loop_expression" | "for_expression"
        | "try_block" => true,
        "parenthesized_expression"
        | "unary_expression"
        | "reference_expression"
        | "try_expression" => n.named_child(0).is_some_and(block_like),
        "binary_expression" => n.child_by_field_name("right").is_some_and(block_like),
        "closure_expression" => n.child_by_field_name("body").is_some_and(block_like),
        _ => false,
    }
}

/// Whether the node comes right after an attribute.
fn after_attribute(s: &Site, _: &Cx) -> bool {
    s.node
        .and_then(|n| n.prev_sibling())
        .is_some_and(|p| p.kind() == "attribute_item" && p.start_byte() == s.parent.start_byte())
}

/// The last line before the one being indented with code inside the token
/// tree `tree`: not blank, not just a comment.
fn prev_code_line(cx: &Cx, tree: Node) -> Option<usize> {
    let line = (0..cx.line).rev().find(|&l| {
        let first = cx.first_nonblank(l);
        first != cx.text.line_end(l)
            && cx.text.slice_string(first..(first + 2).min(cx.text.len())) != "//"
    })?;
    (cx.first_nonblank(line) > tree.start_byte()).then_some(line)
}

/// The last character of `line`.
fn last_char(cx: &Cx, line: usize) -> Option<u8> {
    cx.text.byte_at(cx.text.line_end(line).checked_sub(1)?)
}

/// A line in a token tree that starts with `.` or an operator: lined up
/// with the line before if that starts the same way or with a closing
/// bracket, otherwise one level in from it.
fn continue_token_tree(s: &Site, cx: &Cx) -> Option<usize> {
    let node = s.node?;
    let prev = prev_code_line(cx, s.parent)?;
    let first = cx.first_nonblank(prev);
    let indent = cx.line_indent(prev);
    let end = (first + node.kind().len()).min(cx.text.len());
    let same = cx.text.slice_string(first..end) == node.kind();
    if PREFIX.contains(&node.kind())
        && matches!(
            last_char(cx, prev),
            Some(b',' | b';' | b'{' | b'}' | b'(' | b'[' | b']' | b'>')
        )
    {
        return None;
    }
    Some(if same || starts_closing(cx, prev) {
        indent
    } else {
        indent + cx.opts.offset
    })
}

/// A line in a token tree after a line that ends with `=`, `:` or an
/// operator: one level in from it.
fn after_open_line(s: &Site, cx: &Cx) -> Option<usize> {
    let prev = prev_code_line(cx, s.parent)?;
    let end = cx.text.line_end(prev);
    let tail = cx.text.slice_string(end.saturating_sub(2)..end);
    let continues = (tail.ends_with('=') && !tail.ends_with("=="))
        || (tail.ends_with(':') && !tail.ends_with("::"))
        || ["&&", "||", " +", " -", " *", " /"].contains(&tail.as_str());
    continues.then(|| cx.line_indent(prev) + cx.opts.offset)
}

/// Whether `line` starts with a closing bracket.
fn starts_closing(cx: &Cx, line: usize) -> bool {
    matches!(
        cx.text.byte_at(cx.first_nonblank(line)),
        Some(b')' | b']' | b'}')
    )
}
