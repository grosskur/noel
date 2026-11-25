//! C in the GNU style (2 columns), as Emacs's `c-mode` indents it: the
//! braces of a statement's block are one level in from the statement and
//! its contents one more; a function's or a struct's braces line up with
//! it; a line inside parentheses lines up just after the opening
//! parenthesis; a line that continues a statement is one level in;
//! preprocessor lines are at column 0.

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, not, parent_is, rule,
};
use super::{Cx, children};

/// Statements whose substatement is indented one level.
const SUBSTATEMENTS: &[&str] = &[
    "if_statement",
    "else_clause",
    "for_statement",
    "while_statement",
    "do_statement",
    "switch_statement",
    "case_statement",
];

/// Bodies whose contents are one level in from their braces.
const BRACES: &[&str] = &[
    "compound_statement",
    "field_declaration_list",
    "enumerator_list",
    "initializer_list",
    "declaration_list",
];

pub(crate) static TABLE: Table = Table {
    // The preprocessor's conditionals don't nest the code inside them.
    transparent: &[
        "preproc_if",
        "preproc_ifdef",
        "preproc_else",
        "preproc_elif",
        "preproc_elifdef",
    ],
    keep: &[
        "comment",
        "string_literal",
        "raw_string_literal",
        "char_literal",
        "preproc_arg",
    ],
    comments: Comments::StarsAndText,
    align_in_parens: true,
    rules: &[
        rule(Pred(preprocessor_line), Column0, Lvl(0)),
        rule(Pred(awaits_body), Fn(awaiting_header), Lvl(1)),
        rule(node_is(&["}"]), Fn(brace_base), Lvl(0)),
        rule(parent_is(&["translation_unit"]), Column0, Lvl(0)),
        // A line inside parentheses lines up after the opening one.
        rule(Always, Fn(after_paren), Lvl(0)),
        // The type, declarator and body of a function line up.
        rule(parent_is(&["function_definition"]), ParentBol, Lvl(0)),
        rule(node_is(&["labeled_statement"]), Fn(label), Lvl(0)),
        rule(
            parent_is(&["labeled_statement"]),
            Fn(label_statement),
            Lvl(0),
        ),
        rule(
            and(&[
                node_is(&["case_statement"]),
                parent_is(&["compound_statement"]),
            ]),
            Fn(brace_base),
            Lvl(0),
        ),
        rule(
            node_is(&["else_clause", "while", "field_declaration_list"]),
            ParentBol,
            Lvl(0),
        ),
        // An enum's braces are indented, as a brace list's are.
        rule(node_is(&["enumerator_list"]), ParentBol, Lvl(1)),
        rule(parent_is(SUBSTATEMENTS), ParentBol, Lvl(1)),
        rule(
            and(&[
                parent_is(&["compound_statement"]),
                not(&node_is(&["}", "case_statement", "labeled_statement"])),
            ]),
            Fn(prev_stmt),
            Lvl(0),
        ),
        rule(parent_is(BRACES), Fn(brace_base), Lvl(1)),
        // Everything else continues a statement.
        rule(Always, ParentBol, Lvl(1)),
    ],
};

/// On a blank line, the statement header just before it whose body is
/// still to come: `if (x)` with nothing after it yet, which the parser
/// completes with a missing `;`.
fn awaiting<'a>(cx: &Cx<'a>) -> Option<Node<'a>> {
    if !cx.blank {
        return None;
    }
    let end = cx.text.line_end(cx.prev_nonblank_line()?);
    let mut n = Some(cx.smallest_at(end.checked_sub(1)?));
    while let Some(node) = n {
        if SUBSTATEMENTS.contains(&node.kind()) && node.kind() != "case_statement" {
            let body = node.named_child(node.named_child_count().checked_sub(1)? as u32)?;
            let missing = body.is_missing()
                || body.kind() == "expression_statement"
                    && body.child_count() == 1
                    && body.child(0).is_some_and(|c| c.is_missing());
            return missing.then_some(node);
        }
        n = node.parent();
    }
    None
}

fn awaits_body(_: &Site, cx: &Cx) -> bool {
    awaiting(cx).is_some()
}

fn awaiting_header(_: &Site, cx: &Cx) -> Option<usize> {
    Some(cx.bol_column(awaiting(cx)?.start_byte()))
}

fn preprocessor_line(_: &Site, cx: &Cx) -> bool {
    !cx.blank && cx.text.byte_at(cx.bol) == Some(b'#')
}

/// The previous ordinary statement sibling in a `compound_statement`,
/// skipping labels, cases, comments, and preprocessor directives.
fn prev_stmt(s: &Site, cx: &Cx) -> Option<usize> {
    let mut prev = s.prev_sibling();
    while let Some(p) = prev {
        if !p.is_extra()
            && !matches!(p.kind(), "labeled_statement" | "case_statement")
            && !p.kind().starts_with("preproc_")
            && cx.text.line_of(p.start_byte()) > cx.text.line_of(s.parent.start_byte())
            && cx
                .text
                .byte_at(cx.first_nonblank(cx.text.line_of(p.start_byte())))
                != Some(b'#')
        {
            return Some(cx.bol_column(p.start_byte()));
        }
        prev = p.prev_named_sibling();
    }
    None
}

/// The column braces are counted from: the opening brace's own column if
/// it starts its line (GNU style), otherwise its line's indentation.
fn brace_base(s: &Site, cx: &Cx) -> Option<usize> {
    let open = children(s.parent).find(|c| c.kind() == "{")?;
    Some(if cx.standalone(open) {
        cx.column(open.start_byte())
    } else {
        cx.bol_column(open.start_byte())
    })
}

/// The `(` in `node` that is still open at `pos`.
fn open_paren(node: Node, pos: usize) -> Option<Node> {
    let mut open = Vec::new();
    for c in children(node) {
        if c.start_byte() >= pos {
            break;
        }
        match c.kind() {
            "(" if !c.is_named() => open.push(c),
            ")" if !c.is_named() => {
                open.pop();
            }
            _ => {}
        }
    }
    open.pop()
}

/// For a line inside parentheses, the column after the innermost open
/// parenthesis, up to the nearest braces or statement.
fn after_paren(s: &Site, cx: &Cx) -> Option<usize> {
    let pos = if cx.blank { cx.start } else { cx.bol };
    let mut n = Some(s.parent);
    while let Some(a) = n {
        if BRACES.contains(&a.kind())
            || a.kind().ends_with("statement")
                && a.kind() != "expression_statement"
                && open_paren(a, pos).is_none()
        {
            return None;
        }
        if let Some(p) = open_paren(a, pos)
            && p.start_byte() < cx.start
        {
            return Some(cx.column(p.start_byte()) + 1);
        }
        n = a.parent();
    }
    None
}

/// The column of the statements in the braces around a label.
fn statement_column(s: &Site, cx: &Cx) -> Option<usize> {
    let mut n = s.parent;
    while !BRACES.contains(&n.kind()) {
        n = n.parent()?;
    }
    let open = children(n).find(|c| c.kind() == "{")?;
    let base = if cx.standalone(open) {
        cx.column(open.start_byte())
    } else {
        cx.bol_column(open.start_byte())
    };
    Some(base + cx.opts.offset)
}

/// A label is one level out from the statements around it, but not at
/// column 0.
fn label(s: &Site, cx: &Cx) -> Option<usize> {
    Some(
        statement_column(s, cx)?
            .saturating_sub(cx.opts.offset)
            .max(1),
    )
}

fn label_statement(s: &Site, cx: &Cx) -> Option<usize> {
    statement_column(s, cx)
}
