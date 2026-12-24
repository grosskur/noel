//! Rust editing follows rust-ts-mode's rules on the current parse,
//! including incomplete expressions. The standalone formatter follows
//! rustfmt (block indentation, 4 columns): anything that spans lines is
//! one level in from the line where it starts, and a closing bracket
//! lines up with that line.
//!
//! rustfmt breaks a line only in some places. A line it never starts has
//! no shape of rustfmt's, so rust-ts-mode's stands (design §15.5): a
//! level in where the mode has a rule for the line's parent, and where it
//! has none, wherever the line is.

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, field_is, node_is, parent_is,
    rule,
};
use super::{Cx, Indentation, children, rules};

const BODIES: &[&str] = &[
    "block",
    "declaration_list",
    "field_declaration_list",
    "ordered_field_declaration_list",
    "enum_variant_list",
    "match_block",
];

/// The parents rust-ts-mode has a rule for: whatever starts a line in one
/// is a level in. The mode's patterns are regexps, so its `block` is for
/// a `match`'s too, its `arguments` and `parameters` for a type's and a
/// closure's, and its `struct_pattern` for a tuple struct's.
const MODE: &[&str] = &[
    "arguments",
    "array_expression",
    "async_block",
    "await_expression",
    "binary_expression",
    "block",
    "closure_parameters",
    "const_block",
    "declaration_list",
    "enum_variant_list",
    "field_declaration_list",
    "field_expression",
    "field_initializer_list",
    "gen_block",
    "let_declaration",
    "macro_definition",
    "match_block",
    "ordered_field_declaration_list",
    "parameters",
    "scoped_use_list",
    "struct_pattern",
    "token_tree",
    "token_tree_pattern",
    "try_block",
    "tuple_struct_pattern",
    "type_arguments",
    "type_parameters",
    "unsafe_block",
    "use_list",
];

/// A newline while typing at the end of an unfinished block still
/// follows the opening bracket. When splitting an existing line, the
/// mode leaves indentation and point alone where no rule applies.
pub(crate) fn indent(cx: &Cx) -> Indentation {
    if !cx.opts.major_mode || cx.opts.typing_newline {
        return rules::indent_or_keep(cx, &TABLE);
    }
    if let Some(ind) = rules::keep(cx, &TABLE) {
        return ind;
    }
    let site = Site::new(cx, &[]);
    let parent = site.parent;
    if site
        .node
        .is_some_and(|n| matches!(n.kind(), ")" | "]" | "}"))
    {
        Indentation::Column(cx.bol_column(parent.start_byte()))
    } else if parent.kind() == "source_file" {
        Indentation::Column(0)
    } else if MODE.contains(&parent.kind()) {
        Indentation::Column(cx.bol_column(parent.start_byte()) + cx.opts.offset)
    } else {
        Indentation::Keep
    }
}

/// Lists the mode has no rule for, whose items rustfmt gives lines.
const LISTS: &[&str] = &[
    "tuple_expression",
    "tuple_type",
    "tuple_pattern",
    "slice_pattern",
    "where_clause",
    "or_pattern",
    "trait_bounds",
];

/// A macro's repetitions, which hold anything.
const REPETITIONS: &[&str] = &["token_repetition", "token_repetition_pattern"];

/// What starts a line that continues the line before in a token tree:
/// method calls, binary operators, and match guards.
const CONTINUING: &[&str] = &[
    ".", "&&", "||", "+", "/", "%", "^", "if", "|", "&", "*", "-",
];

/// Of those, the ones that can also start an expression (`&x`, `|x| x`,
/// `if x {}`): they continue only a line that doesn't end a list item or
/// open a bracket.
const PREFIX: &[&str] = &["if", "|", "&", "*", "-"];

static TABLE: Table = Table {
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
        rule(
            NPGp(None, Some(&["ERROR"]), Some(&["source_file"])),
            Column0,
            Lvl(0),
        ),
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
        rule(parent_is(MODE), ParentBol, Lvl(1)),
        // The lines rustfmt starts where the mode has no rule: an item
        // of a list,
        rule(and(&[parent_is(LISTS), Pred(item)]), ParentBol, Lvl(1)),
        rule(parent_is(REPETITIONS), ParentBol, Lvl(1)),
        // what follows a `=`, a `:`, an `in` or a `=>` where it is too
        // long for that line, an array type's length and the trait of
        // an `impl` after its type parameters,
        rule(
            Match {
                node: None,
                parent: Some(&[
                    "assignment_expression",
                    "compound_assignment_expr",
                    "macro_rule",
                ]),
                field: Some(&["right"]),
                index: None,
            },
            ParentBol,
            Lvl(1),
        ),
        rule(
            Match {
                node: None,
                parent: Some(&[
                    "const_item",
                    "static_item",
                    "let_condition",
                    "field_initializer",
                    "for_expression",
                    "match_arm",
                ]),
                field: Some(&["value"]),
                index: None,
            },
            ParentBol,
            Lvl(1),
        ),
        rule(
            Match {
                node: None,
                parent: Some(&["type_item", "field_declaration"]),
                field: Some(&["type"]),
                index: None,
            },
            ParentBol,
            Lvl(1),
        ),
        rule(
            Match {
                node: None,
                parent: Some(&["field_pattern", "array_type", "impl_item"]),
                field: Some(&["pattern", "length", "trait"]),
                index: None,
            },
            ParentBol,
            Lvl(1),
        ),
        // and an operator or a keyword that continues the line before.
        rule(
            Or(&[
                NPGp(Some(&["&&"]), Some(&["let_chain"]), None),
                NPGp(Some(&["if"]), Some(&["match_pattern"]), None),
                NPGp(Some(&["for"]), Some(&["impl_item"]), None),
                NPGp(Some(&["as"]), Some(&["type_cast_expression"]), None),
                NPGp(Some(&["+"]), Some(&["trait_bounds", "bounded_type"]), None),
                NPGp(Some(&["..", "..="]), Some(&["range_expression"]), None),
                NPGp(Some(&["@"]), Some(&["captured_pattern"]), None),
                NPGp(Some(&["->"]), Some(&["closure_expression"]), None),
                NPGp(Some(&["["]), Some(&["index_expression"]), None),
            ]),
            ParentBol,
            Lvl(1),
        ),
        // A comment has a line wherever it is, and so has what follows
        // one. A blank line continues what it is in.
        rule(
            Or(&[node_is(COMMENTS), Pred(after_comment)]),
            ParentBol,
            Lvl(1),
        ),
        // A malformed assignment can span a blank line before
        // its equals sign. The value's continuation has not begun.
        rule(and(&[NoNode, Pred(continues_parent)]), ParentBol, Lvl(1)),
    ],
};

fn continues_parent(s: &Site, cx: &Cx) -> bool {
    let p = s.parent;
    p.kind() != "assignment_expression"
        || !p.has_error()
        || children(p).any(|c| c.kind() == "=" && c.start_byte() < cx.start)
}

const COMMENTS: &[&str] = &["line_comment", "block_comment"];

/// Whether the line starts with an item of its list, not the punctuation
/// between two.
fn item(s: &Site, _: &Cx) -> bool {
    s.node.is_some_and(|n| n.is_named() || n.kind() == "_")
}

fn after_comment(s: &Site, _: &Cx) -> bool {
    s.prev_child().is_some_and(|p| COMMENTS.contains(&p.kind()))
}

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
        first != cx.text.line_end(l) && !cx.has_at(first, "//")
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
    let same = cx.has_at(first, node.kind());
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
    let ends = |s: &str| end >= s.len() && cx.has_at(end - s.len(), s);
    let continues = (ends("=") && !ends("=="))
        || (ends(":") && !ends("::"))
        || ["&&", "||", " +", " -", " *", " /"].into_iter().any(ends);
    continues.then(|| cx.line_indent(prev) + cx.opts.offset)
}

/// Whether `line` starts with a closing bracket.
fn starts_closing(cx: &Cx, line: usize) -> bool {
    matches!(
        cx.text.byte_at(cx.first_nonblank(line)),
        Some(b')' | b']' | b'}')
    )
}
