//! C and C++, as the oracle Emacs's c-ts-mode and c++-ts-mode indent
//! them, in the GNU style unless `c-ts-mode-indent-style` names another:
//! c-ts-mode's rules in its order, which the two modes share, then
//! c-ts-common's baseline rule. The rules for what only C++ has match
//! nothing in C.
//! What is at the top level is at column 0, and what a namespace's or a
//! class's braces hold a level in from the line they start on; a
//! function's and a struct's braces line up with it, a class's are a
//! level in; a statement lines up with the one on the line before it,
//! and what is in parentheses with what follows the opening one; the
//! preprocessor's lines are at column 0.
//!
//! c-ts-mode matches node kinds with unanchored regexps, so `"preproc"`
//! is every kind with it in its name and `"else"` is `else_clause`,
//! `preproc_else` and `#else` too: the matchers below look for the same
//! text in a kind's name. A rule of its that finds nothing to line up
//! with leaves the line as it is, where one that doesn't match lets the
//! next rule try.

use tree_sitter::Node;

use super::c_common::{self, Lists, prev_line_node, standalone_from};
use super::rules::{self, Anchor::*, Comments, Matcher, Matcher::*, Offset::*, Site, Table, rule};
use super::{CStyle, Cx, Indentation, children, generic};

static TABLE: Table = Table {
    transparent: &[],
    keep: &[],
    // Unused: with nothing kept, the rules indent comments.
    comments: Comments::Stars,
    align_in_parens: true,
    rules: &[
        // The Linux style's labels, and the BSD style's braces, which
        // come before the rules the styles share.
        rule(
            Pred(|s, cx| cx.opts.style == CStyle::Linux && is(s.node, &["labeled_statement"])),
            Column0,
            Lvl(0),
        ),
        rule(
            Pred(|s, cx| {
                cx.opts.style == CStyle::Bsd
                    && is(s.node, &["compound_statement"])
                    && has(s.parent, "compound_statement")
            }),
            StandaloneParent,
            Lvl(1),
        ),
        rule(
            Pred(|s, cx| cx.opts.style == CStyle::Bsd && is(s.node, &["compound_statement"])),
            StandaloneParent,
            Lvl(0),
        ),
        rule(Matcher::Always, Fn(for_each_body), Lvl(0)),
        rule(
            Pred(|s, _| has(s.parent, "translation_unit")),
            Column0,
            Lvl(0),
        ),
        rule(
            Pred(|s, _| is(s.node, &["else", "case"])),
            StandaloneParent,
            Lvl(0),
        ),
        // The `while` that ends a `do` lines up with it.
        rule(
            Pred(|s, _| is(s.node, &["while"]) && has(s.parent, "do_statement")),
            Parent,
            Lvl(0),
        ),
        rule(Matcher::Always, Fn(in_parenthesized), Lvl(0)),
        rule(Matcher::Always, Fn(for_header), Lvl(0)),
        rule(Matcher::Always, Fn(label), Lvl(0)),
        // The preprocessor: its lines, and what its conditionals hold.
        rule(
            Pred(|s, _| is(s.node, &["preproc", "#endif"])),
            Column0,
            Lvl(0),
        ),
        rule(
            Pred(|_, cx| is(prev_line_node(cx), &["#endif"])),
            Fn(prev_sibling_or_keep),
            Lvl(0),
        ),
        rule(
            Pred(|s, _| {
                has(s.parent, "preproc")
                    && s.parent
                        .parent()
                        .is_some_and(|g| has(g, "translation_unit"))
            }),
            Column0,
            Lvl(0),
        ),
        rule(
            Pred(|s, _| s.node.is_none() && (has(s.parent, "\n") || has(s.parent, "preproc"))),
            Fn(after_directive),
            Lvl(0),
        ),
        rule(Pred(first_in_conditional), Fn(in_conditional), Lvl(0)),
        rule(
            Pred(|s, _| has(s.parent, "preproc")),
            Fn(prev_sibling_or_keep),
            Lvl(0),
        ),
        rule(Matcher::Always, Fn(macro_block), Lvl(0)),
        rule(Matcher::Always, Fn(for_each_tail), Lvl(0)),
        // The parts of a function's or a type's definition line up, its
        // braces too.
        rule(
            Pred(|s, _| {
                [
                    "function_definition",
                    "struct_specifier",
                    "enum_specifier",
                    "union_specifier",
                    "function_declarator",
                    "template_declaration",
                    "concatenated_string",
                ]
                .iter()
                .any(|k| has(s.parent, k))
            }),
            StandaloneParent,
            Lvl(0),
        ),
        rule(
            Pred(|s, _| {
                is(s.node, &["function_declarator"])
                    && s.field().is_some_and(|f| f.contains("declarator"))
            }),
            ParentBol,
            Lvl(0),
        ),
        rule(
            Pred(|s, _| has(s.parent, "comment")),
            Fn(block_comment),
            Lvl(0),
        ),
        rule(
            Pred(|s, _| is(s.node, &["access_specifier"])),
            ParentBol,
            Lvl(0),
        ),
        rule(
            Pred(|_, cx| is(prev_line_node(cx), &["access_specifier"])),
            ParentBol,
            Lvl(1),
        ),
        rule(Matcher::Always, Fn(baseline), Lvl(0)),
    ],
};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    let mut site = Site::new(cx, TABLE.transparent);
    // The C modes keep applying their syntax rules to the recovered
    // tree, even after a parse error in an earlier statement. The
    // standalone formatter uses bracket-based recovery.
    if missing_sibling(cx, &site) {
        return Indentation::Error("Wrong type argument: integer-or-marker-p, nil".into());
    }
    if !cx.opts.major_mode
        && let Some(col) = recover(cx, &site)
    {
        return Indentation::Column(col);
    }
    // A blank line at the end of a block the parser closed with a brace
    // of its own is in that block.
    if site.node.is_none()
        && let Some(block) = closed_by_parser(cx)
    {
        site = site.with_parent(block);
    }
    match rules::column(cx, &TABLE, &site) {
        Some(col) => Indentation::Column(col),
        None => Indentation::Keep,
    }
}

fn missing_sibling(cx: &Cx, site: &Site) -> bool {
    if !cx.opts.major_mode {
        return cx.blank && matches!(site.parent.kind(), "parameter_list" | "argument_list");
    }
    if !site
        .parent
        .child(0)
        .is_some_and(|n| matches!(n.kind(), "(" | "["))
    {
        return false;
    }
    if cx.lang == crate::Lang::C {
        // The first argument aligns after the opener. An initial
        // comment or stray punctuation isn't an argument, so the rule
        // asks for a previous named sibling, as on an empty line.
        return site.node.is_none_or(|n| {
            (!n.is_named() || n.kind() == "comment")
                && !matches!(n.kind(), ")" | "]")
                && n.prev_named_sibling().is_none()
        });
    }
    // In C++ a blank line can follow a sibling that starts the preceding
    // line. Otherwise the list rule looks for a sibling of a missing
    // node. This also applies to conditions and lambda captures.
    cx.blank && prev_line_node(cx).and_then(|n| n.parent()) != Some(site.parent)
}

fn recover(cx: &Cx, site: &Site) -> Option<usize> {
    // A name after a call without its semicolon can still be grouped
    // with the call. The baseline rule indents it as a continuation.
    let continuation = site.parent.is_error()
        && site.node.is_some_and(|n| {
            n.kind() == "identifier"
                && n.prev_named_sibling()
                    .is_some_and(|p| p.kind() == "call_expression")
        });
    // An incomplete opening parenthesis at top level has no
    // arguments to align with.
    if cx.blank
        && site.parent.kind() == "translation_unit"
        && generic::last_token_before(cx, cx.root, cx.start).is_some_and(|t| t.kind() == "(")
    {
        return Some(0);
    }
    if continuation {
        return None;
    }
    // In a broken declaration the parser can still recognize a
    // parameter. Give it one level under the declaration.
    let parameter = site.parent.is_error() && is(site.node, &["parameter_declaration"]);
    generic::recover(cx, TABLE.align_in_parens && !parameter)
}

/// Whether `node`'s kind has `text` in its name.
fn has(node: Node, text: &str) -> bool {
    node.kind().contains(text)
}

/// Whether there is a node and its kind has one of `texts` in its name.
fn is(node: Option<Node>, texts: &[&str]) -> bool {
    node.is_some_and(|n| texts.iter().any(|t| has(n, t)))
}

/// The leaf at `pos` as treesit finds it: the one around or at `pos`,
/// else the one that ends there, else the next one; the tree's last
/// after all of them.
fn leaf_at<'a>(cx: &Cx<'a>, pos: usize) -> Node<'a> {
    let down = |from: Node<'a>, pos: usize| {
        let mut n = from;
        while let Some(c) = children(n).find(|c| c.end_byte() > pos) {
            n = c;
        }
        n
    };
    let node = down(cx.root, pos);
    if node.id() == cx.root.id() {
        let mut n = node;
        while let Some(c) = n.child(n.child_count().saturating_sub(1)) {
            n = c;
        }
        return n;
    }
    if node.start_byte() <= pos {
        return node;
    }
    let before = down(cx.root, pos.saturating_sub(1));
    if before.end_byte() == pos {
        before
    } else {
        node
    }
}

/// The block that the leaf at the line is the closing brace of, when the
/// parser put it there itself, the text having none.
fn closed_by_parser<'a>(cx: &Cx<'a>) -> Option<Node<'a>> {
    let leaf = leaf_at(cx, cx.bol);
    (leaf.kind() == "}" && leaf.start_byte() == leaf.end_byte())
        .then(|| leaf.parent())
        .flatten()
}

/// The first ancestor from `node` up that starts its line and isn't the
/// preprocessor's or a label, as c-ts-mode's own `standalone-parent`
/// has it.
fn unlabeled_parent(cx: &Cx, node: Node) -> Option<usize> {
    let mut n = Some(node);
    while let Some(a) = n {
        if !has(a, "preproc") && !has(a, "labeled_statement") && cx.standalone(a) {
            return Some(cx.column(a.start_byte()));
        }
        n = a.parent();
    }
    None
}

/// A level in from what the conditional is in.
fn in_conditional(s: &Site, cx: &Cx) -> Option<usize> {
    Some(unlabeled_parent(cx, s.parent).map_or(cx.current(), |c| c + cx.opts.offset))
}

/// The column of the statement before the line, as c-ts-mode's own
/// `prev-sibling` finds it: the sibling before, or under a label or in a
/// conditional of the preprocessor's the last statement there, and from
/// it back to one that starts its line or is the parent's first.
fn prev_sibling(s: &Site, cx: &Cx) -> Option<usize> {
    let parent = s.parent;
    fn named_before(n: Node) -> Option<Node> {
        n.prev_named_sibling()
    }
    let mut prev = s
        .node
        .and_then(named_before)
        .or_else(|| {
            children(parent)
                .find(|c| c.end_byte() > cx.bol)
                .and_then(named_before)
        })
        .or_else(|| parent.named_child(parent.named_child_count().checked_sub(1)? as u32))?;
    fn from_end(n: Node, back: u32) -> Option<Node> {
        n.child(n.child_count().checked_sub(back)?)
    }
    loop {
        prev = match prev.kind() {
            "labeled_statement" => prev.child(2)?,
            "preproc_if" | "preproc_ifdef" => from_end(prev, 2)?,
            "preproc_elif" | "preproc_else" => from_end(prev, 1)?,
            "#elif" | "#else" => prev.parent()?.prev_named_sibling()?,
            _ => {
                if cx.standalone(prev) || parent.named_child(0).is_some_and(|f| f.id() == prev.id())
                {
                    break;
                }
                prev.prev_sibling()?
            }
        };
    }
    Some(cx.column(prev.start_byte()))
}

fn prev_sibling_or_keep(s: &Site, cx: &Cx) -> Option<usize> {
    prev_sibling(s, cx).or(Some(cx.current()))
}

/// The line after one that starts with one of Emacs's own `FOR_EACH_`
/// macros is its body, a level in from it. (c-ts-mode looks for them in
/// any C or C++, whatever case they are in.)
fn for_each_body(_: &Site, cx: &Cx) -> Option<usize> {
    const MACROS: &[&str] = &[
        "FOR_EACH_TAIL",
        "FOR_EACH_ALIST_VALUE",
        "FOR_EACH_LIVE_BUFFER",
        "FOR_EACH_FRAME",
    ];
    // On the first line the line before is the line itself.
    let line = cx.line.saturating_sub(1);
    let first = cx.first_nonblank(line);
    let starts = |m: &str| {
        m.bytes().enumerate().all(|(i, b)| {
            cx.text
                .byte_at(first + i)
                .is_some_and(|c| c.eq_ignore_ascii_case(&b))
        })
    };
    MACROS
        .iter()
        .any(|m| starts(m))
        .then(|| cx.column(first) + cx.opts.offset)
}

/// A line in a condition or a conditional expression inside parentheses
/// lines up with the first thing in them.
fn in_parenthesized(s: &Site, cx: &Cx) -> Option<usize> {
    if !has(s.parent, "binary_expression") && !has(s.parent, "conditional_expression") {
        return None;
    }
    let mut n = Some(s.parent);
    while let Some(a) = n
        && !has(a, "parenthesized_expression")
    {
        n = a.parent();
    }
    Some(
        n?.named_child(0)
            .map_or(cx.current(), |f| cx.column(f.start_byte())),
    )
}

/// The parts of a `for`: its body a level in, and the clauses in its
/// parentheses lined up after the opening one.
fn for_header(s: &Site, cx: &Cx) -> Option<usize> {
    let parent = s.parent;
    if !has(parent, "for_statement") {
        return None;
    }
    let node = s.node?;
    let last = parent.named_child(parent.named_child_count().checked_sub(1)? as u32);
    if last.is_some_and(|l| l.id() == node.id()) {
        return Some(standalone_from(cx, parent).map_or(cx.current(), |c| c + cx.opts.offset));
    }
    // The opening parenthesis.
    let open = |plus: usize| {
        parent
            .child(1)
            .map_or(cx.current(), |p| cx.column(p.start_byte()) + plus)
    };
    if node.is_named() {
        let mut index = 0;
        let mut before = node.prev_named_sibling();
        let prev = before;
        while let Some(b) = before {
            index += 1;
            before = b.prev_named_sibling();
        }
        match (index, prev) {
            (0, _) => return Some(open(1)),
            (1 | 2, Some(p)) => return Some(cx.column(p.start_byte())),
            _ => {}
        }
    }
    has(node, ")").then(|| open(0))
}

/// Labels: in the GNU style a function's own are at column 1; others,
/// and in the other styles those too, line up with the block they are
/// in, and the statement after one is a level in from that.
fn label(s: &Site, cx: &Cx) -> Option<usize> {
    let labeled = is(s.node, &["labeled_statement"]);
    let keep = cx.current();
    if labeled
        && cx.opts.style == CStyle::Gnu
        && s.parent
            .parent()
            .is_some_and(|g| has(g, "function_definition"))
    {
        return Some(1);
    }
    if labeled {
        return Some(unlabeled_parent(cx, s.parent).unwrap_or(keep));
    }
    if has(s.parent, "labeled_statement") {
        return Some(unlabeled_parent(cx, s.parent).map_or(keep, |c| c + cx.opts.offset));
    }
    let node = s.node?;
    if !has(node, "}")
        && node
            .prev_sibling()
            .is_some_and(|p| has(p, "labeled_statement"))
    {
        return prev_sibling_or_keep(s, cx);
    }
    None
}

/// A blank line after a directive, or a line of a macro's body after
/// its first: lined up with what the directive is in, a level in unless
/// that is the file.
fn after_directive(s: &Site, cx: &Cx) -> Option<usize> {
    let Some(col) = unlabeled_parent(cx, s.parent) else {
        return Some(cx.current());
    };
    let at_top = cx
        .smallest_at(cx.start)
        .parent()
        .and_then(|p| p.parent())
        .is_some_and(|g| g.kind() == "translation_unit");
    Some(if at_top { col } else { col + cx.opts.offset })
}

/// The first thing a conditional of the preprocessor's holds, after its
/// condition, or the first after `#else`. c-ts-mode goes by the place
/// among the conditional's children, so for `#ifdef` this is the first
/// two.
fn first_in_conditional(s: &Site, _: &Cx) -> bool {
    let Some(index) = s.index() else {
        return false;
    };
    let p = s.parent;
    ((has(p, "preproc_if") || has(p, "preproc_elif")) && index == 3)
        || (has(p, "preproc_ifdef") && index == 2)
        || (has(p, "preproc_else") && index == 1)
}

/// What follows a statement that turned out to be a macro with a block
/// after it, `FOR_EACH (x) { ... }`: the block's first statement a level
/// in from the macro's line, and its closing brace lined up with it.
fn macro_block(s: &Site, cx: &Cx) -> Option<usize> {
    if !has(s.parent, "compound_statement")
        || !s
            .parent
            .prev_sibling()
            .is_some_and(|p| has(p, "expression_statement"))
    {
        return None;
    }
    let node = s.node?;
    let base = cx.bol_column(s.parent.start_byte());
    if has(node, "}") {
        return Some(base);
    }
    s.parent
        .named_child(0)
        .is_some_and(|f| f.id() == node.id())
        .then_some(base + cx.opts.offset)
}

/// The body of Emacs's own `FOR_EACH_TAIL`, which parses as a function.
fn for_each_tail(s: &Site, cx: &Cx) -> Option<usize> {
    if !has(s.parent, "function_definition") {
        return None;
    }
    let ty = s.parent.child_by_field_name("type")?;
    (cx.text.slice_string(ty.byte_range()) == "FOR_EACH_TAIL")
        .then(|| cx.column(s.parent.start_byte()) + cx.opts.offset)
}

/// A line of a block comment after its first: a `*` line a column in
/// from the comment, the second line and one after an unindented line
/// three, where the comment's text starts, and any other as far from
/// the comment's start as the line before it is. In `indent-region`
/// that is as far as it was when the batch started, both lines' columns
/// being from before it.
fn block_comment(s: &Site, cx: &Cx) -> Option<usize> {
    let start = s.parent.start_byte();
    let col = cx.column(start);
    if cx.text.byte_at(cx.bol) == Some(b'*') {
        return Some(col + 1);
    }
    let prev = cx.line.saturating_sub(1);
    let prev_indent = cx.indent_before(prev);
    if cx.text.line_start(prev) <= start || prev_indent == 0 {
        return Some(col + 3);
    }
    let first = cx.text.line_of(start);
    let col_before = col + cx.indent_before(first) - cx.line_indent(first);
    Some((col + prev_indent).saturating_sub(col_before))
}

fn baseline(s: &Site, cx: &Cx) -> Option<usize> {
    // On a blank line within a C block there is no sibling to align
    // with yet. Once text is inserted it can follow the preceding
    // statement. A missing closing brace can be before the blank line.
    if cx.lang == crate::Lang::C
        && cx.opts.major_mode
        && cx.blank
        && s.parent.kind() == "compound_statement"
        && cx.start < s.parent.end_byte()
    {
        return Some(standalone_from(cx, s.parent)? + cx.opts.offset);
    }
    c_common::baseline(s, cx, Lists::Align, |n| has(n, "comment")).or(Some(cx.current()))
}
