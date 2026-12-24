//! JavaScript, TypeScript and TSX, as dprint indents them (2 columns):
//! anything that spans lines is one level in from the line where it
//! starts, and a closing bracket or tag lines up with that line.
//!
//! Prettier and Biome indent the same way, except around conditionals:
//! they count a branch's `? ` or `: ` as part of the line's indentation,
//! and indent a conditional nested in another's `: ` branch. dprint does
//! neither. Where the two differ, a line that already has Prettier's
//! column keeps it; otherwise it gets dprint's.

use tree_sitter::Node;

use super::rules::{
    self, Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation};
use crate::Lang;

pub(crate) static TABLE: Table = Table {
    transparent: &[],
    keep: &["template_string", "string", "comment", "regex"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        // A block whose `{` ends a later line of its statement's head,
        // of a parameter list's or a condition's, goes by the line the
        // statement starts on.
        rule(
            and(&[
                node_is(&["}"]),
                parent_is(&["statement_block"]),
                Pred(after_a_head),
            ]),
            Fn(statement_line),
            Lvl(0),
        ),
        rule(
            and(&[parent_is(&["statement_block"]), Pred(after_a_head)]),
            Fn(statement_line),
            Lvl(1),
        ),
        rule(node_is(&[")", "]", "}"]), Fn(parent_line), Lvl(0)),
        rule(
            and(&[
                node_is(&[">"]),
                parent_is(&["type_arguments", "type_parameters", "jsx_opening_element"]),
            ]),
            Fn(parent_line),
            Lvl(0),
        ),
        rule(
            node_is(&["/>", "jsx_closing_element", "else_clause"]),
            Fn(parent_line),
            Lvl(0),
        ),
        // The `while` that ends a `do`.
        rule(
            and(&[node_is(&["while"]), parent_is(&["do_statement"])]),
            Fn(parent_line),
            Lvl(0),
        ),
        // A class's `{` on a line of its own, where Prettier puts it
        // after an `extends` or `implements` on a line of its own, and
        // an `implements` there, which lines up with the `extends`.
        rule(node_is(&["class_body"]), Fn(parent_line), Lvl(0)),
        rule(
            and(&[
                node_is(&["implements_clause"]),
                parent_is(&["class_heritage"]),
            ]),
            Fn(grandparent_inner),
            Lvl(0),
        ),
        rule(parent_is(&["program"]), Column0, Lvl(0)),
        // Text in an element, past its first line.
        rule(parent_is(&["jsx_text"]), Fn(grandparent_inner), Lvl(0)),
        // The `|` lines of a union that starts a line of its own.
        rule(
            and(&[
                node_is(&["|", "&"]),
                parent_is(&["union_type", "intersection_type"]),
            ]),
            Fn(union_line),
            Lvl(0),
        ),
        // What follows a decorator lines up with it.
        rule(Pred(after_decorator), Parent, Lvl(0)),
        rule(
            parent_is(&["binary_expression"]),
            Fn(binary_operand),
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["?", ":"]), parent_is(&["ternary_expression"])]),
            Fn(ternary_branch),
            Lvl(0),
        ),
        // A blank line after a case is for the case's statements.
        rule(
            and(&[NoNode, parent_is(&["switch_body"]), Pred(after_case)]),
            Fn(parent_inner),
            Lvl(1),
        ),
        // A statement's block, or a `switch`'s, whose `{` starts a line.
        // No formatter leaves it there, so it goes where the modes put
        // it: js-ts-mode at the statement's column, and
        // typescript-ts-mode has no rule for it, which leaves it to the
        // one below.
        rule(
            and(&[node_is(&["statement_block"]), Pred(of_a_statement)]),
            Fn(parent_line),
            Lvl(0),
        ),
        rule(
            and(&[node_is(&["switch_body"]), Pred(javascript)]),
            Fn(parent_line),
            Lvl(0),
        ),
        // A `;` that starts a line ends the statement before it, and
        // is at that statement's column, where the formatters that
        // leave semicolons out put the one a line can't start without
        // (`;[1, 2].forEach(f)`). The modes leave it where it is.
        rule(
            and(&[node_is(&[";"]), parent_is(STATEMENTS)]),
            Fn(parent_line),
            Lvl(0),
        ),
        // Everything else continues its parent.
        rule(Always, Fn(parent_inner), Lvl(0)),
    ],
};

/// The statements a `;` ends.
const STATEMENTS: &[&str] = &[
    "expression_statement",
    "lexical_declaration",
    "variable_declaration",
    "return_statement",
    "throw_statement",
    "break_statement",
    "continue_statement",
    "debugger_statement",
    "import_statement",
    "export_statement",
    "type_alias_declaration",
];

/// What has a head a formatter keeps on one line up to its parameters:
/// a function or a method, or the signature of one.
const FUNCTIONS: &[&str] = &[
    "function_declaration",
    "generator_function_declaration",
    "function_expression",
    "generator_function",
    "method_definition",
    "function_signature",
    "method_signature",
    "abstract_method_signature",
];

/// Whether the line starts with something no formatter starts a line
/// with and neither mode has a rule for, so that it stays where it is,
/// as in the modes (design §15.5): where the line was broken, when RET
/// in the middle of a statement made it.
fn stays(site: &Site, cx: &Cx) -> bool {
    let Some(node) = site.node else {
        return false;
    };
    let javascript = cx.lang == Lang::JavaScript;
    // A decorator and what follows one each have a line in the
    // formatters' output, and line up.
    let decorated =
        node.kind() == "decorator" || node.prev_sibling().is_some_and(|p| p.kind() == "decorator");
    match (node.kind(), site.parent.kind()) {
        // A `catch` or a `finally`, which is at its `try`'s column when
        // it is typed there.
        ("catch_clause" | "finally_clause", _) => true,
        // A function's name, its parameters or its return type; and its
        // block in TypeScript, whose mode has no rule for it, where
        // js-ts-mode has the one in the table. Not a decorator, which
        // JavaScript's grammar has in the method, nor what follows one.
        (kind, parent) if FUNCTIONS.contains(&parent) => {
            !decorated && !(javascript && kind == "statement_block")
        }
        // An interface's or an enum's `{`.
        ("interface_body" | "enum_body", _) => true,
        // Leave a break after the dot alone outside interactive
        // js-ts-mode, which handles the property name in js_editing.
        ("property_identifier" | "private_property_identifier", "member_expression") => javascript,
        // A call's arguments, a tagged template's string, which is in
        // their place, and a subscript's `[`.
        ("arguments", "call_expression" | "new_expression") => true,
        ("template_string", "call_expression") => true,
        ("[", "subscript_expression") => true,
        // What an `import` imports, its `from` and what it is from, and
        // the same of an `export`, with what follows its `default` and
        // a comment between any of them. Not the `export` after a
        // class's decorators.
        (kind, "import_statement" | "export_statement") => kind != ";" && !decorated,
        // The names after an import's first, and the `as` and the name
        // of a `* as name`.
        (_, "import_clause" | "namespace_import" | "namespace_export") => true,
        // A type after its `:`, but for a union, which Prettier puts
        // there when it gives each of its types a line.
        ("type_annotation", "required_parameter" | "optional_parameter") => true,
        (kind, "type_annotation") => !matches!(kind, ":" | "union_type"),
        // The first name a declaration declares, which
        // typescript-ts-mode has a level in.
        ("variable_declarator", "lexical_declaration" | "variable_declaration") => {
            javascript && node.prev_sibling().is_some_and(|p| p.kind() != ",")
        }
        ("function_expression", "sequence_expression") if site.parent.has_error() => true,
        _ => false,
    }
}

/// Interactive TypeScript and TSX use the nearest standalone block
/// for statements. JSX children anchor at the opening tag itself,
/// including when the tag follows code on the same line.
fn typescript_indent(cx: &Cx, site: &Site) -> Option<Indentation> {
    let parent = site.parent.kind();
    let kind = site.node.map(|node| node.kind());
    let base = cx.bol_column(site.parent.start_byte());
    let offset = cx.opts.offset;
    let column = match (kind, parent) {
        (_, "program") => 0,
        (Some("}"), _) => StandaloneParent.column(site, cx)?,
        (Some(")" | "]" | ">" | "/>" | "=>"), _) => base,
        (Some("jsx_closing_element"), _) => cx.column(site.parent.start_byte()),
        (Some("jsx_element"), k) if k.ends_with("_statement") => {
            cx.column(site.parent.start_byte()) + offset
        }
        (_, "jsx_element" | "jsx_opening_element" | "jsx_self_closing_element") => {
            cx.column(site.parent.start_byte()) + offset
        }
        (_, "jsx_text" | "jsx_expression") => base + offset,
        (Some("else_clause" | "while"), _) if cx.lang == Lang::TypeScript => base,
        (_, "class_body" | "interface_body" | "enum_body" | "object_type")
            if cx.lang == Lang::TypeScript =>
        {
            StandaloneParent.column(site, cx)? + offset
        }
        // For list and declaration bodies the continuation is anchored
        // on the parent's line, even on a blank before the next child.
        (Some("default_type"), "type_parameter")
        | (
            _,
            "object"
            | "array"
            | "arguments"
            | "array_pattern"
            | "array_type"
            | "arrow_function"
            | "named_imports"
            | "variable_declarator"
            | "member_expression"
            | "type_arguments"
            | "type_parameters"
            | "template_substitution"
            | "lexical_declaration"
            | "variable_declaration"
            | "if_statement"
            | "else_clause"
            | "for_statement"
            | "for_in_statement"
            | "while_statement"
            | "do_statement"
            | "switch_body"
            | "switch_case"
            | "switch_default",
        ) if cx.lang == Lang::TypeScript => base + offset,
        (_, "statement_block" | "ternary_expression") => {
            StandaloneParent.column(site, cx)? + offset
        }
        // A dangling closing tag can be recovered as a comparison
        // nested inside another expression. There is no tag to anchor
        // to in that case. Ordinary comparisons are continuations.
        (Some("<"), "binary_expression")
            if cx.starts_with("</") && site.parent.has_error() && !cx.standalone(site.parent) =>
        {
            return Some(Indentation::Keep);
        }
        (
            _,
            "object_pattern"
            | "formal_parameters"
            | "binary_expression"
            | "parenthesized_expression",
        ) => base + offset,
        (None, _) => base,
        // On a populated line with no matching rule the mode leaves
        // the indentation and point alone, including in broken syntax.
        _ if cx.lang == Lang::TypeScript => return Some(Indentation::Keep),
        (
            _,
            "ERROR"
            | "sequence_expression"
            | "return_statement"
            | "jsx_closing_element"
            | "jsx_attribute"
            | "instantiation_expression"
            | "assignment_expression"
            | "expression_statement"
            | "call_expression",
        ) => return Some(Indentation::Keep),
        _ => return None,
    };
    Some(Indentation::Column(column))
}

fn member_column(cx: &Cx, site: &Site) -> usize {
    // A chain starting a line anchors one level of *characters*
    // after its start. On a short line the anchor can land on
    // the next line (or in its indentation). After other code
    // it is the start of the chain itself.
    let start = site.parent.start_byte();
    if cx.standalone(site.parent) {
        let index = cx.text.char_index(start).saturating_add(cx.opts.offset);
        cx.column(cx.text.pos_of_char_index(index))
    } else {
        cx.column(start)
    }
}

/// Additional anchors in js-ts-mode for breaks a formatter seldom
/// leaves, including in the middle of a token or a broken declaration.
fn js_editing(cx: &Cx, site: &Site) -> Option<Indentation> {
    let parent = site.parent.kind();
    let kind = site.node.map(|n| n.kind());
    let base = cx.bol_column(site.parent.start_byte());
    let column = match (kind, parent) {
        // The first token anchors all top-level lines, including
        // its own. An unmatched rule leaves the indentation intact.
        (_, "program") => base,
        (Some(";"), _) if STATEMENTS.contains(&parent) => return Some(Indentation::Keep),
        _ if after_decorator(site, cx) => return Some(Indentation::Keep),
        (Some("=>" | ">"), _) => base,
        // A split initializer aligns at the declared name or property,
        // including an arrow body on its own line (design §15.5).
        (_, "variable_declarator") => cx.column(site.parent.start_byte()),
        (_, "arrow_function") => {
            let owner = site.grandparent()?;
            if !matches!(owner.kind(), "variable_declarator" | "pair") {
                return None;
            }
            cx.column(owner.start_byte())
        }
        (Some("}"), "statement_block" | "class_body") => StandaloneParent.column(site, cx)?,
        (_, "statement_block") => StandaloneParent.column(site, cx)? + cx.opts.offset,
        (Some("class_body"), "class")
        | (_, "decorator")
        | (Some("," | "variable_declarator"), "lexical_declaration" | "variable_declaration") => {
            return Some(Indentation::Keep);
        }
        (_, "sequence_expression") => base,
        (Some("}"), "template_substitution") => base,
        (_, "template_substitution") => base + cx.opts.offset,
        (
            Some("." | "property_identifier" | "private_property_identifier"),
            "member_expression",
        ) => member_column(cx, site),
        // A binary expression continues one level in, including
        // in an inline condition or after a split compound operator.
        (_, "binary_expression") => base + cx.opts.offset,
        (Some("class_body" | "identifier" | "ERROR"), "class_declaration") => {
            return Some(Indentation::Keep);
        }
        (Some(")" | "]" | "}"), _) => return None,
        (
            None,
            "arguments"
            | "formal_parameters"
            | "parenthesized_expression"
            | "object"
            | "array"
            | "class_body"
            | "if_statement"
            | "for_statement"
            | "for_in_statement"
            | "while_statement"
            | "switch_body",
        ) => return None,
        (None, _) => base,
        (_, "ERROR" | "return_statement" | "subscript_expression" | "call_expression") => {
            return Some(Indentation::Keep);
        }
        (Some("ERROR"), "lexical_declaration" | "variable_declaration") => {
            return Some(Indentation::Keep);
        }
        _ => return None,
    };
    Some(Indentation::Column(column))
}

pub(crate) fn indent(cx: &Cx) -> Indentation {
    indent_script(cx, cx.opts.major_mode && cx.lang == Lang::JavaScript)
}

fn indent_script(cx: &Cx, js_mode: bool) -> Indentation {
    let ts_mode = cx.lang == Lang::TypeScript && cx.opts.major_mode;
    if let Some(i) = rules::keep(cx, &TABLE) {
        if ts_mode && cx.smallest_at(cx.bol).kind() == "comment" {
            let site = Site::new(cx, TABLE.transparent);
            if cx.starts_with("*") {
                return Indentation::Column(cx.column(site.parent.start_byte()) + 1);
            }
            if cx.line == 0 || cx.is_blank_line(cx.line - 1) {
                return Indentation::Keep;
            }
            return super::java::prev_adaptive_prefix(&site, cx).map_or(i, Indentation::Column);
        }
        if (js_mode || ts_mode) && i == Indentation::Keep {
            let literal = cx.smallest_at(cx.bol);
            if literal.kind() == "comment" && cx.line > 0 && !cx.is_blank_line(cx.line - 1) {
                return Indentation::Column(cx.line_indent(cx.line - 1));
            }
            if literal.kind() == "string_fragment" {
                return Indentation::Column(cx.bol_column(literal.start_byte()));
            }
            // Interpolation is code again, though enclosed by the
            // template that protects the literal text from reflow.
            if crate::up::chain(cx.root, literal)
                .skip(usize::from(!ts_mode))
                .take_while(|n| n.kind() != "template_string")
                .any(|n| n.kind() == "template_substitution" && n.start_byte() < cx.start)
            {
                let site = Site::new(cx, TABLE.transparent);
                if ts_mode {
                    return typescript_indent(cx, &site).unwrap_or(Indentation::Keep);
                }
                return js_editing(cx, &site).unwrap_or_else(|| {
                    rules::column(cx, &TABLE, &site).map_or(Indentation::Keep, Indentation::Column)
                });
            }
        }
        if cx.opts.major_mode && cx.lang == Lang::Tsx && i == Indentation::Keep {
            let node = cx.smallest_at(cx.bol);
            let literal = if node.kind() == "string_fragment" {
                node.parent().unwrap_or(node)
            } else {
                node
            };
            if literal
                .parent()
                .is_some_and(|p| p.kind() == "jsx_attribute")
            {
                return Indentation::Column(cx.bol_column(literal.start_byte()));
            }
            // A continued block comment inherits the previous line's
            // indentation. A blank line interrupts that alignment.
            if !cx.blank && literal.kind() == "comment" && cx.line > 0 {
                return Indentation::Column(cx.line_indent(cx.line - 1));
            }
        }
        return i;
    }
    let site = Site::new(cx, TABLE.transparent);
    if js_mode && let Some(ind) = js_editing(cx, &site) {
        return ind;
    }
    if cx.opts.major_mode
        && matches!(cx.lang, Lang::Tsx | Lang::TypeScript)
        && let Some(ind) = typescript_indent(cx, &site)
    {
        return ind;
    }
    // A semicolon on its own has no following expression to line
    // up with. Only TypeScript indents one after a declaration.
    if site.node.is_some_and(|n| n.kind() == ";")
        && STATEMENTS.contains(&site.parent.kind())
        && super::skip_blanks(cx.text, cx.bol + 1) == cx.text.line_end(cx.line)
    {
        return if matches!(cx.lang, Lang::TypeScript | Lang::Tsx)
            && matches!(
                site.parent.kind(),
                "lexical_declaration" | "variable_declaration"
            ) {
            Indentation::Column(cx.bol_column(site.parent.start_byte()) + cx.opts.offset)
        } else {
            Indentation::Keep
        };
    }
    // A complete declaration at program level is independent of
    // earlier errors, including an isolated member access operator.
    if site.parent.kind() == "program"
        && site.parent.has_error()
        && site.node.is_some_and(|n| {
            !n.has_error()
                && matches!(
                    n.kind(),
                    "function_declaration"
                        | "class_declaration"
                        | "lexical_declaration"
                        | "variable_declaration"
                )
        })
    {
        return Indentation::Column(0);
    }
    // A broken parameter has no anchor for a TAB in its leading blanks.
    if site.node.is_some_and(|n| n.is_error()) && site.parent.kind() == "required_parameter" {
        return Indentation::Keep;
    }
    // js-ts-mode aligns a line break before an object initializer
    // with the declared name. Formatters put the brace after the '='.
    if cx.lang == Lang::JavaScript
        && site.parent.kind() == "variable_declarator"
        && site.node.is_some_and(|n| n.kind() == "object")
    {
        return Indentation::Column(cx.column(site.parent.start_byte()));
    }
    if site.parent.kind() == "program" && site.node.is_some_and(|n| n.kind() == "return_statement")
    {
        return Indentation::Column(0);
    }
    // TypeScript aligns a malformed top-level node with the program.
    // JavaScript leaves a broken statement's whitespace in place,
    // except when the error is itself an opening parenthesis.
    if site.parent.kind() == "program" && site.node.is_some_and(|n| n.is_error()) {
        return Indentation::Column(if cx.lang == Lang::JavaScript && !cx.starts_with("(") {
            cx.current()
        } else {
            0
        });
    }
    // A comma leading a malformed sequence has no operand to
    // align with. Leave the line as the user typed it.
    if site.parent.kind() == "sequence_expression"
        && site.parent.parent().is_some_and(|p| p.is_error())
        && cx.starts_with(",")
    {
        return Indentation::Keep;
    }
    if site.parent.kind() == "ERROR" && site.parent.parent().is_some_and(|g| g.kind() == "program")
    {
        return Indentation::Keep;
    }
    // Inside a broken expression a line parsed entirely as an
    // error has no indentation rule. Keep point in its indentation.
    if site.node.is_some_and(|n| n.is_error()) && site.parent.kind() == "assignment_expression" {
        return Indentation::Keep;
    }
    // A stray dot after a statement block cannot start a method
    // chain. Indent the blank line by the surrounding block.
    if cx.lang == Lang::JavaScript
        && cx.blank
        && let Some(dot) = super::generic::last_token_before(cx, cx.root, cx.start)
        && dot.kind() == "."
        && let Some(close) = dot
            .parent()
            .filter(|p| p.is_error())
            .and_then(|p| p.prev_sibling())
        && close.kind() == "}"
        && close
            .parent()
            .is_some_and(|p| p.kind() == "statement_block")
    {
        return Indentation::Column(cx.bol_column(close.start_byte()));
    }
    // A stray dot on a line by itself cannot continue a chain.
    // Use the surrounding block for a blank line or new statement.
    if site.parent.has_error()
        && (cx.blank
            || site.node.is_some_and(|n| {
                matches!(
                    n.kind(),
                    "lexical_declaration" | "variable_declaration" | "comment"
                )
            }))
        && let Some(dot) = super::generic::last_token_before(cx, cx.root, cx.start)
        && dot.kind() == "."
        && cx.standalone(dot)
        && dot.parent().is_some_and(|p| p.is_error())
    {
        match site.parent.kind() {
            "statement_block" => {
                return Indentation::Column(
                    cx.bol_column(site.parent.start_byte()) + cx.opts.offset,
                );
            }
            "program" => return Indentation::Column(0),
            _ => {}
        }
    }
    // A standalone block after a top-level error has no statement
    // to anchor to. In a region the batch uses its original column.
    if site.parent.kind() == "statement_block"
        && site.parent.parent().is_some_and(|p| p.kind() == "program")
        && site.parent.prev_sibling().is_some_and(|p| p.is_error())
    {
        let base = cx.indent_before(site.parent.start_position().row);
        return Indentation::Column(if cx.starts_with("}") {
            base
        } else {
            base + cx.opts.offset
        });
    }
    if stays(&site, cx) {
        return Indentation::Keep;
    }
    if js_mode || ts_mode {
        // The editor uses the recovered syntax tree itself, including
        // after an unmatched opener that isn't a list in that tree.
        return rules::column(cx, &TABLE, &site).map_or(Indentation::Keep, Indentation::Column);
    }
    rules::indent(cx, &TABLE)
}

/// [`indent`] for a line of a `<script>` in `mhtml-ts-mode`, whose top
/// level is at `top_col`, in from the tag. Everything else goes by the
/// lines around it, wherever they are.
pub(crate) fn indent_in_mhtml(cx: &Cx, top_col: usize, interactive: bool) -> Indentation {
    if rules::keep(cx, &TABLE).is_none()
        && Site::new(cx, TABLE.transparent).parent.kind() == "program"
    {
        return Indentation::Column(top_col);
    }
    if interactive {
        let site = Site::new(cx, TABLE.transparent);
        // A declaration continued on another line aligns at its name.
        // A chain in its initializer uses the same anchor.
        let mut ancestors = std::iter::successors(Some(site.parent), |n| n.parent());
        match site.parent.kind() {
            "variable_declarator" => {
                return Indentation::Column(cx.column(site.parent.start_byte()));
            }
            "member_expression" => {
                let col = ancestors
                    .clone()
                    .find(|n| n.kind() == "variable_declarator")
                    .map_or_else(|| member_column(cx, &site), |n| cx.column(n.start_byte()));
                return Indentation::Column(col);
            }
            // A block starting beside the opening tag has no standalone
            // enclosing statement to indent from.
            "statement_block"
                if !cx.standalone(cx.root) && !ancestors.any(|n| cx.standalone(n)) =>
            {
                return Indentation::Keep;
            }
            _ => {}
        }
    }
    indent_script(cx, interactive)
}

/// The column `delta` in from the line containing `pos`. If that line
/// starts with a conditional's `? ` or `: `, Prettier counts them as part
/// of the indentation and dprint doesn't.
fn from_line(cx: &Cx, pos: usize, delta: usize) -> usize {
    let first = cx.first_nonblank(cx.text.line_of(pos));
    let col = cx.column(first) + delta;
    let branch = matches!(cx.text.byte_at(first), Some(b'?' | b':'))
        && cx.text.byte_at(first + 1) == Some(b' ')
        && cx
            .smallest_at(first)
            .parent()
            .is_some_and(|p| p.kind() == "ternary_expression");
    if branch {
        prettier_or(cx, col, col + 2)
    } else {
        col
    }
}

/// dprint's column, or Prettier's if the line has it already.
fn prettier_or(cx: &Cx, dprint: usize, prettier: usize) -> usize {
    if !cx.blank && cx.current() == prettier {
        prettier
    } else {
        dprint
    }
}

fn parent_line(s: &Site, cx: &Cx) -> Option<usize> {
    Some(from_line(cx, s.parent.start_byte(), 0))
}

fn parent_inner(s: &Site, cx: &Cx) -> Option<usize> {
    Some(from_line(cx, s.parent.start_byte(), cx.opts.offset))
}

fn grandparent_inner(s: &Site, cx: &Cx) -> Option<usize> {
    Some(from_line(cx, s.grandparent()?.start_byte(), cx.opts.offset))
}

/// A conditional's `?` and `:` lines: one level in from its first line.
/// A conditional in another's `: ` branch is one level in from the `:` for
/// Prettier, and lined up with it for dprint.
fn ternary_branch(s: &Site, cx: &Cx) -> Option<usize> {
    let t = s.parent;
    let base = cx.bol_column(t.start_byte());
    let nested = !cx.standalone(t)
        && t.parent().is_some_and(|p| {
            p.kind() == "ternary_expression"
                && p.child_by_field_name("alternative")
                    .is_some_and(|a| a.id() == t.id())
        });
    Some(if nested {
        prettier_or(cx, base, base + cx.opts.offset)
    } else {
        base + cx.opts.offset
    })
}

/// Whether a block in JavaScript is a function's or a statement's own,
/// an `if`'s or a loop's, and not a statement among others. An arrow
/// function's is part of an expression, and continues it.
fn of_a_statement(s: &Site, cx: &Cx) -> bool {
    cx.lang == Lang::JavaScript
        && !matches!(
            s.parent.kind(),
            "program" | "statement_block" | "switch_case" | "switch_default" | "arrow_function"
        )
}

fn javascript(_: &Site, cx: &Cx) -> bool {
    cx.lang == Lang::JavaScript
}

/// What the block around the line is a function's or a statement's
/// block of, if its `{` comes after something else on its line and the
/// function or statement starts on a line before that one.
fn head<'a>(s: &Site<'a>, cx: &Cx) -> Option<Node<'a>> {
    let block = s.parent;
    let of = block.parent()?;
    let own = !matches!(
        of.kind(),
        "program" | "statement_block" | "switch_case" | "switch_default"
    );
    let later = cx.text.line_of(of.start_byte()) < cx.text.line_of(block.start_byte());
    (own && later && !cx.standalone(block)).then_some(of)
}

fn after_a_head(s: &Site, cx: &Cx) -> bool {
    head(s, cx).is_some()
}

fn statement_line(s: &Site, cx: &Cx) -> Option<usize> {
    Some(from_line(cx, head(s, cx)?.start_byte(), 0))
}

fn after_case(s: &Site, _: &Cx) -> bool {
    let mut prev = s.prev_child();
    while let Some(p) = prev
        && p.is_extra()
    {
        prev = p.prev_sibling();
    }
    prev.is_some_and(|c| matches!(c.kind(), "switch_case" | "switch_default"))
}

/// Whether the line follows a decorator of what it is in, which starts
/// with its decorators: a class, and in JavaScript's grammar a method.
/// TypeScript's has a method's decorators beside it in the class's body.
fn after_decorator(s: &Site, _: &Cx) -> bool {
    let decorator = |n: Node| n.kind() == "decorator";
    s.node.and_then(|n| n.prev_sibling()).is_some_and(decorator)
        && s.parent.child(0).is_some_and(decorator)
}

fn union_line(s: &Site, cx: &Cx) -> Option<usize> {
    let mut u = s.parent;
    while let Some(p) = u.parent()
        && matches!(p.kind(), "union_type" | "intersection_type")
    {
        u = p;
    }
    Some(if cx.standalone(u) {
        cx.column(u.start_byte())
    } else {
        from_line(cx, u.start_byte(), cx.opts.offset)
    })
}

/// How tightly a binary operator binds; operators that bind the same are
/// formatted as one list.
fn precedence(op: &str) -> u8 {
    match op {
        "??" | "||" => 1,
        "&&" => 2,
        "|" => 3,
        "^" => 4,
        "&" => 5,
        "==" | "!=" | "===" | "!==" => 6,
        "<" | ">" | "<=" | ">=" | "instanceof" | "in" => 7,
        "<<" | ">>" | ">>>" => 8,
        "+" | "-" => 9,
        "*" | "/" | "%" => 10,
        _ => 11,
    }
}

fn operator(n: Node<'_>) -> Option<&str> {
    Some(n.child_by_field_name("operator")?.kind())
}

/// A line inside a binary expression. The operands of a list of operators
/// that bind the same, which starts a line of its own (after `=`,
/// `return (`, `if (`), line up with it; otherwise, as in arguments and
/// in an operand of an operator that binds differently, they are one
/// level in from where it starts.
fn binary_operand(s: &Site, cx: &Cx) -> Option<usize> {
    let mut b = s.parent;
    let prec = precedence(operator(b)?);
    while let Some(p) = b.parent()
        && p.kind() == "binary_expression"
        && operator(p).is_some_and(|op| precedence(op) == prec)
    {
        b = p;
    }
    let nested = b.parent().is_some_and(|p| {
        matches!(
            p.kind(),
            "binary_expression" | "arguments" | "array" | "jsx_expression"
        )
    });
    // In parentheses, or as a conditional's test, the operands line up with
    // the line the expression starts on, unless the parentheses are an
    // operand themselves.
    let aligned = b.parent().is_some_and(|p| match p.kind() {
        "parenthesized_expression" => p.parent().is_none_or(|pp| pp.kind() != "binary_expression"),
        "ternary_expression" => p
            .child_by_field_name("condition")
            .is_some_and(|c| c.id() == b.id()),
        _ => false,
    });
    Some(if cx.standalone(b) && !nested {
        cx.column(b.start_byte())
    } else if aligned {
        from_line(cx, b.start_byte(), 0)
    } else {
        from_line(cx, b.start_byte(), cx.opts.offset)
    })
}
