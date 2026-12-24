//! Go, as gofmt indents it: one tab per level. A block's contents are one
//! level in from the line its statement starts on; anything else that
//! spans lines (arguments, composite literals, parameters, operands) is
//! one level in from the line where it starts.
//!
//! gofmt keeps a line break only in some places, and joins the lines
//! around any other. A line it would not start has no shape of gofmt's,
//! so go-ts-mode's stands (design §15.5): a level in where the mode has
//! a rule for the line's parent, and where it has none, wherever the line
//! is.

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, field_is, node_is, parent_is,
    rule,
};
use super::{Cx, Indentation, children, rules};

const CLOSE: &[&str] = &[")", "]", "}"];
const CASES: &[&str] = &[
    "expression_case",
    "default_case",
    "type_case",
    "communication_case",
];
const SWITCHES: &[&str] = &[
    "expression_switch_statement",
    "type_switch_statement",
    "select_statement",
];

/// The parents go-ts-mode has a rule for, but for the blocks, cases,
/// switches and labels above: whatever starts a line in one is a level
/// in. The mode's patterns are regexps, so its `parameter_list` is for
/// type parameters too, and its `var_declaration` for `:=`.
const MODE: &[&str] = &[
    "argument_list",
    "const_declaration",
    "field_declaration_list",
    "import_spec_list",
    "interface_type",
    "literal_value",
    "parameter_list",
    "selector_expression",
    "short_var_declaration",
    "type_declaration",
    "type_parameter_list",
    "type_spec",
    "var_declaration",
    "var_spec_list",
];

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if cx.opts.major_mode {
        return editing_indent(cx);
    }
    // Splitting a keyword can leave two bare identifiers as adjacent
    // statements. Leave the fragment's whitespace alone.
    let leaf = cx.smallest_at(cx.bol);
    if leaf.kind() == "identifier"
        && let Some(stmt) = leaf.parent()
        && stmt.kind() == "expression_statement"
        && stmt.parent().is_some_and(|p| p.kind() != "source_file")
        && stmt.prev_named_sibling().is_some_and(|n| {
            n.kind() == "expression_statement"
                && n.named_child(0).is_some_and(|c| c.kind() == "identifier")
        })
    {
        return Indentation::Keep;
    }
    rules::indent_or_keep(cx, &TABLE)
}

/// A line break can turn an operand, or part of a keyword, into an
/// expression_statement. Go permits only calls and receive operations
/// to stand as statements. The other fragments have no gofmt shape.
fn fragment(cx: &Cx, stmt: tree_sitter::Node) -> bool {
    if stmt.kind() != "expression_statement" {
        return false;
    }
    let mut expr = stmt.named_child(0);
    while let Some(n) = expr {
        match n.kind() {
            "parenthesized_expression" => expr = n.named_child(0),
            "call_expression" => return n.has_error(),
            "unary_expression" => return !cx.has_at(n.start_byte(), "<-"),
            _ => return true,
        }
    }
    true
}

/// During editing, follow the partial tree even when error recovery
/// has consumed a delimiter. Bracket nesting alone cannot distinguish
/// an unfinished declaration from a block. Keep gofmt's indentation
/// for real statements after the first, but leave fragments alone.
fn editing_indent(cx: &Cx) -> Indentation {
    // The body and closing delimiter of a block comment follow the
    // opening line's indentation, even for a trailing comment.
    if let Some(comment) = super::generic::inside(cx, &["comment"])
        && cx.has_at(comment.start_byte(), "/*")
    {
        return Indentation::Column(cx.bol_column(comment.start_byte()));
    }
    if let Some(ind) = rules::keep(cx, &TABLE) {
        return ind;
    }
    let site = Site::new(cx, TABLE.transparent);
    let later = site.raw_parent.kind() == "statement_list" && site.raw_parent.start_byte() < cx.bol;
    if later
        && let Some(stmt) = site.node
        && (stmt.is_error()
            || stmt.kind() == "comment"
            || fragment(cx, stmt)
            || matches!(stmt.kind(), "labeled_statement" | "block")
                && stmt
                    .prev_named_sibling()
                    .is_some_and(|prev| prev.is_error() || fragment(cx, prev)))
    {
        return Indentation::Keep;
    }
    let parent = site.parent.kind();
    let container = matches!(parent, "block" | "source_file" | "labeled_statement")
        || MODE.contains(&parent)
        || SWITCHES.contains(&parent)
        || CASES.contains(&parent);
    // Before a new statement exists, a blank line follows its
    // enclosing syntax. A statement_list starts on its first line,
    // which may use a different indentation than gofmt would choose.
    if site.node.is_none() && cx.blank && (site.raw_parent.kind() == "statement_list" || !container)
    {
        return Indentation::Column(cx.bol_column(site.raw_parent.start_byte()));
    }
    // A closer still aligns with the parent of the closing token in
    // an ERROR. Other children of the error have no mode rule.
    if site.parent.is_error() && !site.node.is_some_and(|n| CLOSE.contains(&n.kind())) {
        return Indentation::Keep;
    }
    // A comment or line break can split a declaration where gofmt
    // would never start a line. Don't manufacture another nesting level.
    if !container && site.node.is_none_or(|n| n.kind() == "comment") {
        return Indentation::Keep;
    }
    match rules::column(cx, &TABLE, &site) {
        // go-ts-mode has no rule for a later statement. When gofmt's
        // column already agrees, leave point before any indentation.
        Some(col) if later && col == cx.current() => Indentation::Keep,
        Some(col) => Indentation::Column(col),
        None => Indentation::Keep,
    }
}

static TABLE: Table = Table {
    transparent: &["statement_list"],
    keep: &[
        "raw_string_literal",
        "interpreted_string_literal",
        "comment",
    ],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        // A block's closing brace lines up with the line its statement
        // starts on, even after a header that spans lines.
        rule(
            and(&[node_is(&["}"]), parent_is(&["block"])]),
            Fn(block_bol),
            Lvl(0),
        ),
        rule(node_is(CLOSE), ParentBol, Lvl(0)),
        rule(parent_is(&["source_file"]), Column0, Lvl(0)),
        // A label is one level out from the statements around it.
        rule(
            and(&[node_is(&["labeled_statement"]), parent_is(&["block"])]),
            Fn(block_bol),
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["labeled_statement"]), parent_is(CASES)]),
            ParentBol,
            Lvl(0),
        ),
        rule(parent_is(&["block"]), Fn(block_bol), Lvl(1)),
        rule(node_is(CASES), ParentBol, Lvl(0)),
        rule(parent_is(CASES), ParentBol, Lvl(1)),
        rule(
            and(&[node_is(&["comment"]), parent_is(SWITCHES)]),
            Fn(comment_in_switch),
            Lvl(0),
        ),
        // A blank line after a case is for the case's statements.
        rule(
            and(&[NoNode, parent_is(SWITCHES), Pred(after_case)]),
            ParentBol,
            Lvl(1),
        ),
        rule(parent_is(SWITCHES), ParentBol, Lvl(0)),
        rule(parent_is(&["labeled_statement"]), ParentBol, Lvl(1)),
        rule(parent_is(MODE), ParentBol, Lvl(1)),
        // The line breaks gofmt keeps where the mode has no rule: after
        // an operator or a `=`,
        rule(
            and(&[
                parent_is(&[
                    "binary_expression",
                    "assignment_statement",
                    "receive_statement",
                ]),
                field_is(&["right"]),
            ]),
            ParentBol,
            Lvl(1),
        ),
        // after the `|` of a constraint and the `.` of a package's type,
        rule(
            and(&[
                parent_is(&["type_elem", "type_constraint", "qualified_type"]),
                Pred(after_separator),
            ]),
            ParentBol,
            Lvl(1),
        ),
        // after the `(` of a conversion, and after the `[` of a type's
        // arguments or a comma between them, where there are two or
        // more,
        rule(
            and(&[
                parent_is(&["type_conversion_expression"]),
                Pred(after_separator),
            ]),
            ParentBol,
            Lvl(1),
        ),
        rule(
            and(&[
                parent_is(&["type_arguments"]),
                Pred(after_separator),
                Pred(several),
            ]),
            ParentBol,
            Lvl(1),
        ),
        // and after a comma between expressions or between the names
        // of a parameter, but not between the two names of a `range`,
        // whose lines gofmt joins.
        rule(
            and(&[
                parent_is(&["expression_list", "parameter_declaration"]),
                Pred(after_separator),
                Pred(outside_range),
            ]),
            ParentBol,
            Lvl(1),
        ),
        // The names after the first of a field, a `var` or a `const`.
        rule(
            and(&[
                parent_is(&["field_declaration", "var_spec", "const_spec"]),
                Pred(after_separator),
            ]),
            Fn(later_name),
            Lvl(0),
        ),
        // A comment has a line wherever it is, and a blank line
        // continues what it is in.
        rule(node_is(&["comment"]), ParentBol, Lvl(1)),
        rule(NoNode, ParentBol, Lvl(1)),
    ],
};

/// Whether the line's node, which is no punctuation itself, comes after
/// a comma or the token that opens or divides its parent, with nothing
/// but comments between.
fn after_separator(s: &Site, _: &Cx) -> bool {
    let Some(node) = s.node else {
        return false;
    };
    if !node.is_named() {
        return false;
    }
    let mut prev = node.prev_sibling();
    while let Some(p) = prev
        && p.is_extra()
    {
        prev = p.prev_sibling();
    }
    prev.is_some_and(|p| matches!(p.kind(), "," | "|" | "." | "(" | "["))
}

/// Whether the parent's list has a comma: two things in it, or more.
fn several(s: &Site, _: &Cx) -> bool {
    children(s.parent).any(|c| c.kind() == ",")
}

fn outside_range(s: &Site, _: &Cx) -> bool {
    s.grandparent().is_none_or(|g| g.kind() != "range_clause")
}

/// A name after the first that a field or a spec declares: lined up with
/// the first where that starts its line, as in a struct or a `var (`
/// group, and a level in from a `var` or a `const` on the first's line.
fn later_name(s: &Site, cx: &Cx) -> Option<usize> {
    let spec = s.parent;
    Some(if cx.standalone(spec) {
        cx.column(spec.start_byte())
    } else {
        cx.bol_column(spec.start_byte()) + cx.opts.offset
    })
}

/// The indentation of the line where a block's statement starts: the
/// block's own line for a block statement, or the line of the `if`, `for`
/// or `func` the block belongs to.
fn block_bol(s: &Site, cx: &Cx) -> Option<usize> {
    let block = s.parent;
    let owner = match block.parent() {
        Some(p) if cx.opts.major_mode && (p.is_error() || p.kind() == "source_file") => block,
        // A break just after "if" or just before the brace isn't a
        // gofmt continuation. The partial header anchors at the brace.
        Some(p)
            if cx.opts.major_mode
                && p.start_position().row != block.start_position().row
                && (cx.standalone(block)
                    || p.kind() == "if_statement"
                        && p.child(1).is_some_and(|condition| {
                            condition.start_position().row > p.start_position().row
                        })
                    || p.parent().is_some_and(|parent| parent.is_error())) =>
        {
            block
        }
        Some(p) if !matches!(p.kind(), "statement_list" | "block") => p,
        _ => block,
    };
    Some(cx.bol_column(owner.start_byte()))
}

fn after_case(s: &Site, _: &Cx) -> bool {
    let mut prev = s.prev_child();
    while let Some(p) = prev
        && p.is_extra()
    {
        prev = p.prev_sibling();
    }
    prev.is_some_and(|c| CASES.contains(&c.kind()))
}

/// A comment between the cases of a switch. Before a case, gofmt keeps it
/// lined up with the case or with the statements of the case before;
/// before the closing brace, it goes with the statements.
fn comment_in_switch(s: &Site, cx: &Cx) -> Option<usize> {
    let base = cx.bol_column(s.parent.start_byte());
    let inner = base + cx.opts.offset;
    let node = s.node?;
    let mut next = node.next_sibling();
    while let Some(n) = next
        && n.kind() == "comment"
    {
        next = n.next_sibling();
    }
    let before_case = next.is_some_and(|n| CASES.contains(&n.kind()));
    let after_open = s.prev_child().is_some_and(|c| c.kind() == "{");
    let cur = cx.current();
    Some(if before_case && (cur == base || after_open) {
        base
    } else {
        inner
    })
}
