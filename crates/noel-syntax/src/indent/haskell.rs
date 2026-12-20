//! Haskell indentation (2-space `ormolu` conventions).

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &["declarations", "imports"],
    keep: &["string", "quasiquote_body", "comment", "haddock"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["haskell"]), Column0, Lvl(0)),
        // Closing brackets align with their opener's line.
        rule(node_is(&[")", "]", "}", "|]"]), ParentBol, Lvl(0)),
        // Multi-line type signatures (`foo ::\n  (C a) =>\n  A ->\n  -- | doc\n  B`):
        // all arrow components, contexts and haddocks align at `signature_bol + 2`.
        rule(Pred(in_signature_type), Fn(signature_bol), Lvl(1)),
        // `then` and `else` indent 1 level from `if` (ormolu style).
        rule(
            and(&[node_is(&["then", "else"]), parent_is(&["conditional"])]),
            ParentBol,
            Lvl(1),
        ),
        // `in` in `let ... in`: aligns with `let` + 1 when bindings started on the `let`
        // line (`let x = 1\n in x`), else with `let`.
        rule(
            and(&[node_is(&["in"]), parent_is(&["let_in"])]),
            Fn(let_in_anchor),
            Lvl(0),
        ),
        // `deriving` indents 1 level from `data`/`newtype`.
        rule(
            and(&[node_is(&["deriving"]), parent_is(&["data_type", "newtype"])]),
            ParentBol,
            Lvl(1),
        ),
        // `where` at module header stays at column 0; in functions/binds indents 1 level.
        rule(
            and(&[node_is(&["where"]), parent_is(&["header"])]),
            Column0,
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["where"]), parent_is(&["function", "bind"])]),
            ParentBol,
            Lvl(1),
        ),
        // First binding line inside `where` or `let`:
        rule(
            and(&[node_is(&["local_binds"]), parent_is(&["function", "bind"])]),
            Fn(where_binds_col),
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["local_binds"]), parent_is(&["let", "let_in"])]),
            Fn(let_binds_col),
            Lvl(0),
        ),
        // Subsequent bindings and comments inside `local_binds` align with the first
        // actual declaration (not `local_binds`'s zero-width scanner layout token).
        rule(
            parent_is(&["local_binds"]),
            Fn(local_binds_first_col),
            Lvl(0),
        ),
        // Data constructors `data T\n  = A\n  | B`: `=`/`|` sit at `data_type` BOL + 2,
        // while a constructor on the line after `= -- | comment` sits at `data_type` BOL + 4.
        rule(
            and(&[
                node_is(&["=", "|"]),
                parent_is(&["data_type", "data_constructors"]),
            ]),
            Fn(data_type_bol),
            Lvl(1),
        ),
        rule(
            and(&[
                node_is(&["data_constructors", "data_constructor"]),
                parent_is(&["data_type", "data_constructors"]),
            ]),
            Fn(data_constructor_col),
            Lvl(0),
        ),
        // Record construction/update fields `{ a = 1,\n  b = 2 }` align 2 columns past `{`
        // (under `a`).
        rule(parent_is(&["record"]), Fn(record_field_col), Lvl(0)),
        // RHS of a `bind`/`function` inside `local_binds` (`let x =\n  body`) indents
        // from the binding's start column (`Parent`), not the `let` line's BOL.
        rule(
            and(&[
                parent_is(&["bind", "function"]),
                Pred(parent_in_local_binds),
            ]),
            Parent,
            Lvl(1),
        ),
        // Chained infix operators (`&&`, `||`, `<$>`, `<>`, ...) align with chain root.
        rule(
            and(&[
                node_is(&["operator", "constructor_operator", "infix_id"]),
                parent_is(&["infix"]),
            ]),
            Fn(infix_chain_col),
            Lvl(0),
        ),
        // Statements in `do` / `case` alternatives / `class`/`instance` / brackets.
        rule(
            parent_is(&[
                "do",
                "case",
                "alternative",
                "match",
                "guards",
                "guard_equation",
                "let_in",
                "let",
                "function",
                "bind",
                "signature",
                "class",
                "class_declarations",
                "instance",
                "instance_declarations",
                "data_type",
                "data_constructors",
                "gadt_constructors",
                "newtype",
                "type_synonym",
                "type_family",
                "fields",
                "list",
                "tuple",
                "parens",
                "exports",
                "import",
                "import_list",
                "apply",
                "infix",
                "lambda",
                "lambda_case",
                "conditional",
                "deriving",
                "context",
                "constraints",
                "type_application",
            ]),
            ParentBol,
            Lvl(1),
        ),
        rule(NoNode, ParentBol, Lvl(1)),
    ],
};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if let Some(i) = rules::keep(cx, &TABLE) {
        return i;
    }
    if cx.blank
        && let Some(t) = generic::last_token_before(cx, cx.root, cx.start)
        && matches!(
            t.kind(),
            "{" | "(" | "[" | "do" | "where" | "let" | "of" | "then" | "else" | "=" | "->"
        )
    {
        return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
    }
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

fn enclosing_signature(mut n: Node) -> Option<Node> {
    loop {
        if n.kind() == "signature" {
            return Some(n);
        }
        if !matches!(
            n.kind(),
            "function" | "quantified_type" | "context" | "type_application"
        ) {
            return None;
        }
        n = n.parent()?;
    }
}

fn in_signature_type(s: &Site, _cx: &Cx) -> bool {
    if !matches!(
        s.parent.kind(),
        "signature" | "function" | "quantified_type" | "context"
    ) {
        return false;
    }
    enclosing_signature(s.parent).is_some()
}

fn signature_bol(s: &Site, cx: &Cx) -> Option<usize> {
    let sig = enclosing_signature(s.parent)?;
    Some(cx.bol_column(sig.start_byte()))
}

fn where_binds_col(s: &Site, cx: &Cx) -> Option<usize> {
    let mut c = s.parent.walk();
    if let Some(w) = s.parent.children(&mut c).find(|ch| ch.kind() == "where") {
        return Some(cx.bol_column(w.start_byte()) + cx.opts.offset);
    }
    Some(cx.bol_column(s.parent.start_byte()) + cx.opts.offset * 2)
}

fn first_bind_node(local_binds: Node) -> Node {
    let mut c = local_binds.walk();
    local_binds
        .named_children(&mut c)
        .find(|ch| !matches!(ch.kind(), "comment" | "haddock"))
        .unwrap_or(local_binds)
}

fn local_binds_first_col(s: &Site, cx: &Cx) -> Option<usize> {
    let first = first_bind_node(s.parent);
    if first.start_byte() < cx.bol {
        return Some(cx.column(first.start_byte()));
    }
    // We're on the first binding itself; compute from enclosing `let` or `where`.
    if let Some(gp) = s.parent.parent() {
        if matches!(gp.kind(), "let" | "let_in") {
            let let_col = cx.column(gp.start_byte());
            return Some(let_col + cx.opts.offset);
        }
        if matches!(gp.kind(), "function" | "bind") {
            let mut c = gp.walk();
            if let Some(w) = gp.children(&mut c).find(|ch| ch.kind() == "where") {
                return Some(cx.bol_column(w.start_byte()) + cx.opts.offset);
            }
        }
    }
    Some(cx.bol_column(s.parent.start_byte()))
}

fn let_binds_col(s: &Site, cx: &Cx) -> Option<usize> {
    let let_col = cx.column(s.parent.start_byte());
    let let_line = cx.text.line_of(s.parent.start_byte());
    let mut c = s.parent.walk();
    if let Some(lb) = s
        .parent
        .children(&mut c)
        .find(|ch| ch.kind() == "local_binds")
    {
        let first = first_bind_node(lb);
        if cx.text.line_of(first.start_byte()) == let_line {
            return Some(cx.column(first.start_byte()));
        }
    }
    Some(let_col + cx.opts.offset)
}

fn let_in_anchor(s: &Site, cx: &Cx) -> Option<usize> {
    let let_col = cx.column(s.parent.start_byte());
    let let_line = cx.text.line_of(s.parent.start_byte());
    let mut c = s.parent.walk();
    if let Some(lb) = s
        .parent
        .children(&mut c)
        .find(|ch| ch.kind() == "local_binds")
    {
        let first = first_bind_node(lb);
        if cx.text.line_of(first.start_byte()) == let_line
            && cx.column(first.start_byte()) == let_col + 4
        {
            return Some(let_col + 1);
        }
    }
    Some(let_col)
}

fn data_type_bol(s: &Site, cx: &Cx) -> Option<usize> {
    let mut n = s.parent;
    if n.kind() == "data_constructors"
        && let Some(p) = n.parent()
    {
        n = p;
    }
    Some(cx.bol_column(n.start_byte()))
}

fn data_constructor_col(s: &Site, cx: &Cx) -> Option<usize> {
    let base = data_type_bol(s, cx)?;
    // If this line starts with `=` or `|`, it sits at `base + 2`; if the `=`/`|`
    // was on an earlier line (e.g. `= -- | doc\n  Con`), sit at `base + 4`.
    if matches!(cx.text.char_at(cx.bol), Some('=' | '|')) {
        Some(base + cx.opts.offset)
    } else {
        Some(base + cx.opts.offset * 2)
    }
}

fn record_field_col(s: &Site, cx: &Cx) -> Option<usize> {
    let mut c = s.parent.walk();
    if let Some(brace) = s.parent.children(&mut c).find(|ch| ch.kind() == "{") {
        return Some(cx.column(brace.start_byte()) + cx.opts.offset);
    }
    Some(cx.bol_column(s.parent.start_byte()) + cx.opts.offset)
}

fn parent_in_local_binds(s: &Site, _cx: &Cx) -> bool {
    s.parent
        .parent()
        .is_some_and(|gp| gp.kind() == "local_binds")
}

fn infix_chain_col(s: &Site, cx: &Cx) -> Option<usize> {
    let mut root = s.parent;
    while let Some(p) = root.parent() {
        if p.kind() == "infix" {
            root = p;
        } else {
            break;
        }
    }
    Some(cx.bol_column(root.start_byte()) + cx.opts.offset)
}
