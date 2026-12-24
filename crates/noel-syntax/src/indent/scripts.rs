//! Indentation of keyword-delimited Ruby and Elixir blocks, PHP and HEEx.
//! Anchor a clause on its opening line, even if a grammar wraps the
//! statements in an intermediate body node starting on the next line.

use tree_sitter::{Node, Tree};

use super::{Bracket, Cx, Indentation, bracket, generic, mhtml};
use crate::{Lang, MhtmlTrees, up};

/// A blank line at the end of a buffer can be beyond the last node.
/// The previous line can also be all there is of a new block.
fn incomplete(cx: &Cx) -> Option<usize> {
    let prev = cx.prev_nonblank_line()?;
    after_opener(cx, prev, cx.first_nonblank(prev))
}

/// In ERB the first token of the line can follow a template delimiter.
pub(super) fn after_opener(cx: &Cx, prev: usize, start: usize) -> Option<usize> {
    let end = cx.text.line_end(prev);
    let last = generic::last_token_before(cx, cx.root, end)?;
    let first = cx.smallest_at(start);
    let opens = match cx.lang {
        Lang::Ruby => {
            matches!(
                first.kind(),
                "class"
                    | "module"
                    | "def"
                    | "begin"
                    | "if"
                    | "unless"
                    | "while"
                    | "until"
                    | "for"
                    | "elsif"
                    | "else"
                    | "when"
                    | "ensure"
                    | "rescue"
            ) && last.kind() != "end"
                || matches!(last.kind(), "do" | "then" | "|")
        }
        Lang::Elixir => matches!(
            last.kind(),
            "do" | "->" | "else" | "rescue" | "after" | "catch" | "fn"
        ),
        Lang::Heex => {
            last.kind() == ">"
                && last.parent().is_some_and(|p| {
                    matches!(p.kind(), "start_tag" | "start_component" | "start_slot")
                })
        }
        _ => false,
    };
    let col = cx.line_indent(prev);
    if opens || bracket(last) == Some(Bracket::Open) {
        Some(col + cx.opts.offset)
    } else {
        None
    }
}

fn literal(n: Node) -> bool {
    matches!(
        n.kind(),
        "string"
            | "heredoc"
            | "heredoc_body"
            | "nowdoc"
            | "encapsed_string"
            | "charlist"
            | "regex"
            | "sigil"
            | "quoted_attribute_value"
    )
}

fn group(cx: &Cx, n: Node) -> Option<usize> {
    let open = n.child(0)?;
    if bracket(open) != Some(Bracket::Open) && !matches!(n.kind(), "map" | "bitstring") {
        return None;
    }
    // A Ruby parameter list with a first parameter or comment on
    // the opening line aligns the closing paren with the opening one.
    // A list starting on the next line uses the method name as base.
    if cx.lang == Lang::Ruby
        && matches!(n.kind(), "method_parameters" | "argument_list")
        && open.kind() == "("
    {
        let same_line = n
            .named_child(0)
            .is_some_and(|first| first.start_position().row == open.start_position().row);
        if same_line && cx.starts_with(")") {
            return Some(cx.column(open.start_byte()));
        }
        if !same_line
            && n.kind() == "method_parameters"
            && let Some(name) = n.parent().and_then(|m| m.child_by_field_name("name"))
        {
            return Some(
                cx.column(name.start_byte())
                    + if cx.starts_with(")") {
                        0
                    } else {
                        cx.opts.offset
                    },
            );
        }
    }
    let base = if cx.lang == Lang::Elixir
        && n.kind() == "arguments"
        && let Some(call) = n.parent().filter(|p| p.kind() == "call")
    {
        cx.column(call.start_byte())
    } else {
        cx.bol_column(n.start_byte())
    };
    if [")", "]", "}", ">>"].iter().any(|c| cx.starts_with(c)) {
        return Some(base);
    }
    if matches!(cx.lang, Lang::Ruby | Lang::Elixir)
        && open.kind() == "("
        && let Some(first) = n.named_child(0)
        && first.start_position().row == open.start_position().row
    {
        // A split Ruby identifier without a separating comma
        // becomes an error node. Method parameters then align to
        // the parenthesis, call arguments to the continuation level.
        if cx.lang == Lang::Ruby
            && n.named_child(1)
                .is_some_and(|c| c.is_error() && c.start_byte() >= cx.start)
        {
            return Some(if n.kind() == "method_parameters" {
                cx.column(open.start_byte())
            } else {
                base + cx.opts.offset
            });
        }
        return Some(cx.column(first.start_byte()));
    }
    Some(base + cx.opts.offset)
}

/// The Ruby mode can target an intermediate node, such as a split
/// argument list or a half-written call. Check that immediate context
/// before looking for an enclosing method, class or control statement.
fn ruby_line(cx: &Cx) -> Option<Indentation> {
    use Indentation::Column;
    let site = super::rules::Site::new(cx, &[]);
    let kind = site.node.map_or("", |n| n.kind());
    let parent = site.parent;
    let at = parent.start_byte();
    let base = cx.bol_column(at);
    let level = cx.opts.offset;
    if up::chain(cx.root, parent).any(|n| matches!(n.kind(), "heredoc_body" | "regex")) {
        // Keep the literal bytes, but move point past indentation.
        return Some(Column(cx.current()));
    }
    // With an unfinished heredoc the scanner can leave its last
    // newline just outside the body, in the enclosing ERROR.
    if cx.blank
        && parent.is_error()
        && super::children(parent)
            .next_back()
            .is_some_and(|last| last.kind() == "heredoc_body" && last.end_byte() == cx.start)
    {
        return Some(Column(cx.current()));
    }
    // In an incomplete method, the parser can pair the outer end
    // with the innermost do. Indent all statements from the outer
    // opener, including those after the first statement of that do.
    let container = if parent.kind() == "body_statement" {
        parent.parent()?
    } else {
        parent
    };
    if container.kind() == "do_block"
        && (parent.kind() == "body_statement" || matches!(kind, "body_statement" | "end"))
        && container
            .parent()
            .and_then(|n| n.parent())
            .is_some_and(|n| n.is_error())
    {
        let outer = cx.bol_column(cx.root.start_byte());
        return Some(Column(outer + if kind == "end" { 0 } else { level }));
    }
    // A comment after an opening bracket doesn't supply a column
    // for subsequent arguments, elements, or the closing bracket.
    let first_inline = || {
        parent.named_child(0).filter(|first| {
            first.kind() != "comment" && first.start_position().row == parent.start_position().row
        })
    };
    let col = match parent.kind() {
        "program" => 0,
        "ERROR"
            if matches!(
                kind,
                "class" | "singleton_class" | "module" | "def" | "identifier"
            ) =>
        {
            cx.current()
        }
        "ERROR" => base + level,
        "block_parameters" => cx.column(at) + 1,
        "method_parameters" if cx.blank || kind == "ERROR" => cx.column(at),
        "method" if kind == "ERROR" => base + level,
        // Without parentheses, line up actual arguments with the first.
        // A blank line still uses the ordinary continuation level.
        "argument_list" if !cx.has_at(at, "(") => {
            if cx.blank {
                base + level
            } else {
                cx.column(at)
            }
        }
        "argument_list" if first_inline().is_none() => {
            // In `outer inner(\narg)` the inner method is itself
            // an argument. Its column anchors this continuation.
            let call = parent.parent()?;
            let anchor = if call.parent().is_some_and(|n| n.kind() == "argument_list") {
                cx.column(call.start_byte())
            } else {
                base
            };
            anchor + if kind == ")" { 0 } else { level }
        }
        "parenthesized_statements" => base + if kind == ")" { 0 } else { level },
        "left_assignment_list" => base + level,
        "binary" if parent.child(0).is_some_and(|c| c.is_missing()) => {
            // A missing left operand starts at the preceding line's
            // newline. The leading operator is one column in, unless
            // separated from that line by an empty line.
            if kind == ">" || kind == "<" {
                usize::from(cx.start > 1 && cx.text.byte_at(cx.start - 2) != Some(b'\n'))
            } else {
                base
            }
        }
        "binary"
            if cx.blank
                && (parent.has_error() || parent.parent().is_some_and(|n| n.is_error())) =>
        {
            base
        }
        "binary" => cx.column(at) + level,
        "array" | "hash" if first_inline().is_some() => {
            if matches!(kind, "]" | "}") {
                cx.column(at)
            } else {
                cx.column(parent.named_child(0)?.start_byte())
            }
        }
        "array" | "hash" => base + if matches!(kind, "]" | "}") { 0 } else { level },
        "call" if matches!(kind, "." | "&.") => cx.column(at) + level,
        "call" if matches!(kind, "identifier" | "ERROR" | "argument_list") || cx.blank => {
            base + level
        }
        _ => return None,
    };
    Some(Column(col))
}

/// Calls in a pipeline begin at the pipe for indentation purposes,
/// even when the function name starts several columns later.
fn elixir_expression(cx: &Cx, n: Node) -> usize {
    let pos = n.start_byte();
    if pos == cx.first_nonblank(cx.text.line_of(pos)) {
        return cx.column(pos);
    }
    let outer = up::ancestors(cx.root, n)
        .find(|p| matches!(p.kind(), "call" | "binary_operator" | "list" | "keywords"))
        .map_or(pos, |p| p.start_byte());
    let first = cx.first_nonblank(cx.text.line_of(outer));
    cx.column(if cx.has_at(first, "|>") { first } else { outer })
}

/// Indentation while editing Elixir. The immediate syntactic context
/// matters in incomplete code: breaking an identifier can turn its tail
/// into a bare argument of a new call, where there is no indentation
/// rule. Falling through to an outer pair of parentheses would then
/// move the tail all the way across the line.
fn elixir_line(cx: &Cx) -> Indentation {
    use Indentation::{Column, Keep};
    let site = super::rules::Site::new(cx, &[]);
    let kind = site.node.map_or("", |n| n.kind());
    let parent = site.parent;
    let owner = parent.parent().unwrap_or(parent);
    let level = cx.opts.offset;
    let base = cx.bol_column(parent.start_byte());
    if parent.kind() == "source" {
        return Column(0);
    }
    // A break inside a run of literal text uses the line on which
    // that run began, retaining any whitespace already present.
    // Escapes and interpolations split the text into separate runs.
    if parent.kind() == "quoted_content" {
        return Column(if cx.current() == 0 {
            base
        } else {
            cx.current()
        });
    }
    // A string's closing quote and interpolations belong to the
    // string itself. This includes a heredoc's closing delimiter.
    if parent.kind() == "string" || (kind == "\"\"\"" && !parent.is_error()) {
        return Column(base);
    }
    if matches!(kind, "|>" | "|") {
        return Column(base);
    }
    // An unfinished string can leave an interpolation with no
    // enclosing expression to anchor its closing brace.
    if kind == "}" && parent.kind() == "interpolation" && owner.is_error() {
        return Keep;
    }
    if matches!(kind, ")" | "]" | "}" | ">>") {
        return Column(elixir_expression(cx, parent));
    }
    if kind == "end" {
        if owner
            .parent()
            .is_some_and(|n| n.kind() == "arguments" && n.has_error())
        {
            // A missing argument can start on the preceding line.
            // Keep the end aligned with the line of the call itself.
            return Column(base);
        }
        let line = up::chain(cx.root, parent)
            .find(|n| n.start_byte() == cx.first_nonblank(cx.text.line_of(n.start_byte())));
        return Column(line.map_or(base, |n| cx.column(n.start_byte())));
    }
    if matches!(
        kind,
        "else_block" | "catch_block" | "rescue_block" | "after_block"
    ) {
        return Column(cx.column(owner.start_byte()));
    }
    match parent.kind() {
        "arguments" | "list" | "tuple" | "access_call" => {
            let first = parent.named_child(0);
            if let Some(first) = first
                && Some(first) != site.node
            {
                return Column(cx.column(first.start_byte()));
            }
            Column(elixir_expression(cx, parent) + if cx.blank { 0 } else { level })
        }
        "body" | "anonymous_function" => Column(cx.bol_column(owner.start_byte()) + level),
        "do_block" if kind == "stab_clause" => Column(base + level),
        "do_block" => Column(cx.column(owner.start_byte()) + level),
        "else_block" | "catch_block" | "rescue_block" | "after_block" | "pair" | "bitstring" => {
            Column(cx.column(parent.start_byte()) + level)
        }
        "map_content" | "keywords" => Column(base),
        "map" => Column(elixir_expression(cx, parent) + level),
        // An operator starting the line uses the enclosing expression
        // as its anchor, unlike the operand following a line break.
        "binary_operator" if site.node.is_some_and(|n| !n.is_named()) => {
            Column(cx.column(owner.start_byte()))
        }
        "binary_operator" => {
            let outer = up::chain(cx.root, parent)
                .take_while(|n| n.kind() == "binary_operator")
                .last()
                .unwrap_or(parent);
            Column(cx.column(outer.start_byte()) + level)
        }
        "dot" if cx.blank && parent.has_error() => {
            Column(cx.bol_column(owner.start_byte()) + level)
        }
        "dot" if cx.blank => Column(base),
        "interpolation" if kind == "binary_operator" => Column(base),
        "call" | "interpolation" if cx.blank && cx.line + 1 < cx.text.line_count() => {
            // A blank before an interpolated expression or part of
            // a function head takes its anchor from the next token.
            let next = cx.first_nonblank(cx.line + 1);
            let at = cx.smallest_at(next);
            Column(at.parent().map_or(base, |p| cx.column(p.start_byte())))
        }
        "ERROR"
            if kind == "comment"
                && site
                    .node
                    .and_then(|n| n.prev_sibling())
                    .filter(|n| n.kind() == "comment")
                    .and_then(|n| n.prev_sibling())
                    .is_some_and(|n| n.is_named() && n.end_position().row + 1 == cx.line) =>
        {
            // A continued comment after a statement stays level with
            // it. After an opening keyword it goes one level deeper.
            Column(cx.line_indent(cx.line.saturating_sub(1)))
        }
        "ERROR" if kind == "binary_operator" => Column(base),
        "ERROR" => Column(
            cx.line
                .checked_sub(1)
                .map_or(0, |l| cx.line_indent(l) + level),
        ),
        _ if matches!(kind, "call" | "comment" | "keywords" | "stab_clause") => {
            Column(base + level)
        }
        _ => Keep,
    }
}

/// Elixir spanning multiple HEEx directives. An operator at the
/// beginning of a line is aligned with its expression, whereas its
/// right operand is indented by the usual Elixir rule.
pub(super) fn heex_directive(cx: &Cx) -> Indentation {
    use Indentation::{Column, Keep};
    let site = super::rules::Site::new(cx, &[]);
    if let Some(node) = site.node {
        if !node.is_named()
            && site.parent.kind() == "binary_operator"
            && let Some(owner) = site.parent.parent()
        {
            return Column(cx.column(owner.start_byte()));
        }
        // The enclosing expression can start after the <% delimiter,
        // leaving no standalone line to align a detached end with.
        if node.kind() == "end" && !up::chain(cx.root, site.parent).any(|n| cx.standalone(n)) {
            return Keep;
        }
    }
    // A break before the whitespace introducing 'do' leaves that
    // whitespace with the HEEx token, continuing the preceding line.
    if cx.bol > cx.start && cx.smallest_at(cx.bol).kind() == "do" {
        return Column(cx.bol_column(site.parent.start_byte()) + cx.opts.offset);
    }
    indent(cx)
}

/// The HEEx mode works on the immediate node at indentation. A line
/// starting partway through a token continues that token. In contrast,
/// a new token inside an attribute (such as its equals sign or opening
/// quote) has no indentation rule and retains its whitespace.
fn heex_line(cx: &Cx) -> Indentation {
    use Indentation::{Column, Keep};

    let site = super::rules::Site::new(cx, &[]);
    let parent = site.parent;
    let base = cx.bol_column(parent.start_byte());
    if parent.kind() == "fragment" {
        return Column(0);
    }
    if site.node.is_some_and(|n| {
        n.kind().ends_with('>')
            || matches!(n.kind(), "end_tag" | "end_component" | "end_slot" | "}")
    }) {
        return Column(base);
    }
    match parent.kind() {
        "comment" => cx
            .line
            .checked_sub(1)
            .filter(|&line| cx.first_nonblank(line) != cx.text.line_end(line))
            .map_or(Keep, |line| Column(cx.line_indent(line))),
        // An opening or closing name can itself span several lines
        // after a split. Keep the name anchored to that delimiter.
        kind if kind.contains("tag") || kind.contains("component") || kind.contains("slot") => {
            Column(base + cx.opts.offset)
        }
        _ if site.node.is_none() => Column(base + cx.opts.offset),
        _ => Keep,
    }
}

pub fn indent(cx: &Cx) -> Indentation {
    if cx.lang == Lang::Heex && cx.opts.major_mode {
        return heex_line(cx);
    }
    let level = cx.opts.offset;
    let leaf = cx.smallest_at(cx.bol);
    // A do on its own line belongs to the preceding call. Elixir's
    // mode leaves its existing whitespace and point alone.
    if cx.lang == Lang::Elixir
        && leaf.kind() == "do"
        && leaf
            .parent()
            .filter(|p| !cx.opts.major_mode || p.kind() == "do_block")
            .and_then(|n| n.parent())
            .is_some_and(|p| p.start_byte() < cx.start)
    {
        return Indentation::Keep;
    }
    // The right side of a dotted call can start its own line.
    // Elixir leaves it wherever it is, like a separate do keyword.
    if cx.lang == Lang::Elixir
        && !cx.blank
        && leaf
            .parent()
            .is_some_and(|p| p.kind() == "dot" && p.start_byte() < cx.start)
        && (!cx.opts.major_mode || !matches!(leaf.kind(), "ERROR" | "comment"))
    {
        return Indentation::Keep;
    }
    // In an unfinished interpolated string the opening quote can
    // disappear into a recovery node. Preserve the literal's blanks
    // even if a parenthesis was open when the quote was typed.
    if cx.lang == Lang::Elixir
        && cx.blank
        && cx.root.has_error()
        && let Some(err) = super::children(cx.root)
            .next_back()
            .filter(|c| c.is_error())
        && err.end_byte() <= cx.start
        && super::children(err).any(|c| c.kind() == "quoted_content")
    {
        return Indentation::Keep;
    }
    if cx.lang == Lang::Elixir && cx.opts.major_mode {
        return elixir_line(cx);
    }
    if cx.lang == Lang::Ruby
        && cx.opts.major_mode
        && let Some(ind) = ruby_line(cx)
    {
        return ind;
    }
    let aligns = match cx.lang {
        Lang::Ruby => matches!(
            leaf.kind(),
            "end" | "else" | "elsif" | "when" | "in" | "rescue" | "ensure"
        ),
        Lang::Elixir => matches!(leaf.kind(), "end" | "else" | "rescue" | "after" | "catch"),
        Lang::Heex => cx.starts_with("</") || cx.starts_with("/>") || cx.starts_with(">"),
        _ => false,
    };
    // Use the innermost enclosing construct that began on an earlier
    // line. In particular, a do block's end belongs to the do, not to
    // the last statement in its body.
    for n in up::chain(cx.root, leaf) {
        // An unclosed comment leaves the rest of the element
        // outside the last parsed child, even its closing tag.
        // Nested elements can turn the root itself into an error.
        if cx.lang == Lang::Heex
            && !cx.blank
            && n.is_error()
            && let Some(open) = n.named_child(0).filter(|c| c.kind() == "start_tag")
            && let Some(last) = n.named_child((n.named_child_count() - 1) as u32)
            && cx
                .text
                .chars_from(last.end_byte())
                .take_while(|&(p, _)| p < cx.start)
                .find(|&(_, c)| !c.is_whitespace())
                .is_some_and(|(p, _)| cx.has_at(p, "<!--"))
        {
            return Indentation::Column(cx.bol_column(open.start_byte()) + level);
        }
        if n.start_byte() >= cx.start || n.id() == cx.root.id() {
            continue;
        }
        if matches!(n.kind(), "interpolation" | "string") {
            // Elixir preserves the contents of a multiline string.
            // Ruby indents a line after #{ even before its closing }.
            return if cx.lang == Lang::Ruby {
                Indentation::Column(cx.bol_column(n.start_byte()) + level)
            } else {
                Indentation::Keep
            };
        }
        if n.is_error() && cx.lang == Lang::Ruby && aligns {
            // An orphaned end lines up with the preceding statement.
            return Indentation::Column(cx.prev_nonblank_line().map_or(0, |l| cx.line_indent(l)));
        }
        // HEEx tokenizes the braces of JavaScript and CSS as Elixir
        // expressions. Reindenting their contents as one expression
        // flattens nested blocks in colocated hooks.
        if cx.lang == Lang::Heex
            && !cx.blank
            && n.kind() == "expression"
            && let Some(tag) = n.parent().filter(|parent| parent.kind() == "tag")
            && let Some(name) = tag.named_child(0).and_then(|open| open.named_child(0))
            && name.kind() == "tag_name"
            && matches!(name.byte_range().len(), 5 | 6)
            && matches!(
                cx.text.slice_string(name.byte_range()).as_str(),
                "script" | "style"
            )
        {
            return Indentation::Keep;
        }
        if cx.lang == Lang::Heex && n.kind() == "comment" && cx.has_at(n.start_byte(), "<!--") {
            return Indentation::Column(cx.bol_column(n.start_byte()));
        }
        if cx.lang == Lang::Heex && n.is_error() && !cx.blank {
            // A missing end tag can turn the whole template into one
            // error node. Don't shift all the siblings on each pass.
            return Indentation::Keep;
        }
        if literal(n) || n.kind() == "comment" {
            return Indentation::Keep;
        }
        if let Some(col) = group(cx, n) {
            return Indentation::Column(col);
        }
        let base = cx.bol_column(n.start_byte());
        let body = match cx.lang {
            Lang::Ruby => match n.kind() {
                "call" if cx.starts_with(".") || cx.starts_with("&.") => {
                    return Indentation::Column(base + level);
                }
                "binary" | "assignment" | "operator_assignment" => {
                    return Indentation::Column(base + level);
                }
                "when" | "in_clause" | "elsif" | "else" | "ensure" | "rescue" => !aligns,
                "class" | "module" | "singleton_class" | "method" | "singleton_method"
                | "do_block" | "block" | "if" | "unless" | "while" | "until" | "for" | "begin"
                | "case" | "case_match" => true,
                _ => false,
            },
            Lang::Elixir => match n.kind() {
                "binary_operator" => {
                    return Indentation::Column(if cx.starts_with("|>") {
                        base
                    } else {
                        base + level
                    });
                }
                "stab_clause" => !aligns,
                "do_block" | "anonymous_function" | "else_block" | "catch_block"
                | "after_block" | "rescue_block" => true,
                _ => false,
            },
            Lang::Heex => matches!(
                n.kind(),
                "tag"
                    | "component"
                    | "slot"
                    | "start_tag"
                    | "start_component"
                    | "start_slot"
                    | "self_closing_tag"
                    | "self_closing_component"
                    | "self_closing_slot"
                    | "expression"
            ),
            _ => false,
        };
        if body {
            return Indentation::Column(if aligns { base } else { base + level });
        }
    }
    if cx.lang == Lang::Ruby && cx.root.has_error() {
        if cx.blank
            && leaf == cx.root
            && let Some(prev) = cx.prev_nonblank_line()
            && cx.text.byte_at(cx.text.line_end(prev).saturating_sub(1)) == Some(b'(')
        {
            return Indentation::Column(cx.line_indent(prev));
        }
        // After an invalid class name the final end can be
        // tokenized as an identifier in the outer ERROR.
        if leaf.kind() == "identifier"
            && cx.starts_with("end")
            && let Some(err) = leaf.parent().filter(|p| p.is_error())
            && err.start_byte() < cx.start
            && cx.text.starts_with_at(err.start_byte(), "class ")
        {
            return Indentation::Column(cx.bol_column(err.start_byte()));
        }
    }
    if cx.lang == Lang::Ruby && cx.root.is_error() {
        // An unclosed outer definition can make the entire file an
        // error node. Indent its children from the opening line.
        if leaf.parent().is_some_and(|n| n.id() == cx.root.id())
            && matches!(leaf.kind(), "class" | "def" | "module")
        {
            return Indentation::Column(incomplete(cx).unwrap_or(0));
        }
        return Indentation::Column(cx.bol_column(cx.root.start_byte()) + level);
    }
    if !cx.blank && cx.lang == Lang::Ruby && cx.root.has_error() {
        // An error elsewhere in the file doesn't make a top-level
        // declaration a continuation of the preceding line.
        if !up::chain(cx.root, leaf).any(|n| n.is_error()) {
            return Indentation::Column(0);
        }
    }
    if cx.blank || cx.root.has_error() {
        if let Some(col) = incomplete(cx) {
            return Indentation::Column(col);
        }
        if let Some(col) = generic::recover_by_brackets(cx) {
            return Indentation::Column(col);
        }
        if cx.root.has_error()
            && let Some(prev) = cx.prev_nonblank_line()
        {
            let base = cx.line_indent(prev);
            return Indentation::Column(if aligns {
                base.saturating_sub(level)
            } else {
                base
            });
        }
    }
    Indentation::Column(0)
}

pub fn php(tree: &Tree, cx: &Cx, page: Option<&MhtmlTrees>) -> Indentation {
    // Blank lines outside the program take their indentation from
    // the last text interpolation, which starts at the closing tag.
    if cx.blank
        && (cx.bol == cx.text.len() || cx.bol < cx.root.start_byte())
        && let Some(last) = cx
            .root
            .named_child_count()
            .checked_sub(1)
            .and_then(|i| cx.root.named_child(i as u32))
        && last.kind() == "text_interpolation"
    {
        return Indentation::Column(cx.column(last.start_byte()));
    }
    let parsed;
    let page = match page {
        Some(m) => Some(m),
        None => {
            parsed = crate::mhtml::parse_page(
                Lang::Php,
                tree,
                cx.text.rope(),
                None,
                &mut crate::mhtml::to_the_end,
            );
            parsed.as_ref()
        }
    };
    if let Some(page) = page
        && let Some(html) = &page.html
        && (page.embedded_at(cx.bol).is_some()
            || (!cx.opts.major_mode
                && cx.starts_with("<?")
                && cx.bol > 0
                && page.embedded_at(cx.bol - 1).is_some()))
    {
        let mut opts = cx.opts;
        opts.offset = Lang::Html.info().indent_offset;
        let mut sub = Cx::new(Lang::Mhtml, html, cx.text, cx.line, opts);
        sub.batch = cx.batch;
        return mhtml::indent(html, &sub, Some(page));
    }
    if cx.opts.major_mode {
        return super::php::indent(cx, page);
    }
    let leaf = cx.smallest_at(cx.bol);
    for n in up::chain(cx.root, leaf) {
        if n.start_byte() >= cx.start || n.id() == cx.root.id() {
            continue;
        }
        let base = cx.bol_column(n.start_byte());
        if n.kind() == "comment" {
            return if cx.starts_with("*") {
                Indentation::Column(base + 1)
            } else {
                Indentation::Keep
            };
        }
        if literal(n) {
            return Indentation::Keep;
        }
        // A stray closer doesn't close a different kind of group.
        // The containing block still supplies its indentation.
        if n.kind() == "compound_statement"
            && matches!(leaf.kind(), ")" | "]")
            && leaf.parent().is_some_and(|p| p.is_error())
        {
            return Indentation::Column(base + cx.opts.offset);
        }
        if let Some(col) = group(cx, n) {
            return Indentation::Column(col);
        }
        if matches!(
            n.kind(),
            "case_statement"
                | "default_statement"
                | "colon_block"
                | "member_call_expression"
                | "function_call_expression"
                | "binary_expression"
                | "assignment_expression"
        ) {
            return Indentation::Column(base + cx.opts.offset);
        }
    }
    // A PHP expression continuing an inline echo keeps the
    // embedding element's HTML indentation.
    if let Some(prev) = cx.prev_nonblank_line()
        && cx.has_at(cx.first_nonblank(prev), "<")
        && cx
            .text
            .slice_string(cx.first_nonblank(prev)..cx.text.line_end(prev))
            .contains("<?=")
        && !cx.starts_with("?>")
    {
        return Indentation::Column(cx.line_indent(prev) + Lang::Html.info().indent_offset);
    }
    // Incomplete top-level statements can be fragments of a split
    // comment or the body of a function whose header was commented out.
    if !cx.blank
        && up::chain(cx.root, leaf).any(|n| {
            n.parent() == Some(cx.root)
                && (n.is_error() || (n.kind() == "return_statement" && cx.root.has_error()))
        })
    {
        return Indentation::Keep;
    }
    // A top-level expression with its terminator missing can be
    // part of a declaration the user is editing. Leave its margin alone.
    if !cx.blank
        && up::chain(cx.root, leaf).any(|n| n.kind() == "expression_statement" && n.has_error())
    {
        return Indentation::Keep;
    }
    generic::indent(cx, &generic::BRACKETS)
}
