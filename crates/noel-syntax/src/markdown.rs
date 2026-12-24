//! Markdown highlighting, with the faces of Emacs's markdown-ts-mode:
//! the block grammar's tree, and the inline grammar's for the text of
//! each `inline` node in it, each with its query, whose captures rank the
//! faces they put on (`runtime/queries/markdown/highlights.scm`, and
//! [`crate::ranked`]). Each
//! character ends up with a list of faces, ordered by rank, merged as
//! Emacs merges a face list: the first face's attributes over the
//! next's, and so on.
//!
//! Only the inline nodes that the range highlighted overlaps are parsed,
//! each on its own, when highlighting. Emacs parses all of them as one
//! text, which differs only for markup that would span paragraphs.
//!
//! The code of a fenced block whose info string names a language is
//! highlighted as that language, as markdown-ts-mode fontifies it in the
//! language's tree-sitter mode: each block parsed on its own, with the
//! language's query and none of Markdown's faces.

use std::ops::Range;

use noel_text::Text;
use std::sync::OnceLock;

use streaming_iterator::StreamingIterator;
use tree_sitter::{Node, Parser, Query, QueryCursor, Tree};

use crate::highlight::{Span, overlay};
use crate::parse::SyntaxState;
use crate::queries::{highlight_query, markdown_inline_query};
use crate::ranked;

/// The inline grammar.
pub fn inline_language() -> tree_sitter::Language {
    tree_sitter_md::INLINE_LANGUAGE.into()
}

/// The faces of the bytes in `range` of `text`, a Markdown buffer whose
/// block tree is `state`'s.
pub fn highlight(state: &SyntaxState, text: &Text, range: Range<usize>) -> Vec<Span> {
    highlight_markup(state, text, range, false)
}

/// [`highlight`] with markup hidden or not: hidden, a code block's code
/// has `markdown-ts-code-block-markup-hidden` under its faces, to the end
/// of its last line; a thematic break's newline is underlined across its
/// row (the line markdown-ts-mode shows for it); and hard line breaks have
/// their `-hidden` faces.
pub fn highlight_markup(
    state: &SyntaxState,
    text: &Text,
    range: Range<usize>,
    hidden: bool,
) -> Vec<Span> {
    let spans = highlight_shown(state, text, range.clone());
    if !hidden {
        return spans;
    }
    let Some(tree) = state.tree() else {
        return spans;
    };
    let mut code = Vec::new();
    let mut top = Vec::new();
    let mut stack = vec![tree.root_node()];
    let mut inlines = Vec::new();
    while let Some(n) = stack.pop() {
        let r = n.byte_range();
        if r.end < range.start || r.start > range.end {
            continue;
        }
        match n.kind() {
            "code_fence_content" => {
                let mut e = r.end;
                while e > r.start && matches!(text.char_before(e), Some(' ' | '\t')) {
                    e -= 1;
                }
                code.push(text.bol(r.start)..e);
            }
            "thematic_break" => {
                let e = text.eol(r.start);
                if e < text.len() {
                    top.push(Span {
                        range: e..e + 1,
                        face: "markdown-ts-thematic-break-rule",
                        under: vec!["markdown-ts-thematic-break"],
                    });
                }
            }
            "inline" => inlines.push(n),
            _ => {}
        }
        let mut c = n.walk();
        let children: Vec<Node> = n.children(&mut c).collect();
        stack.extend(children.into_iter().rev());
    }
    let mut parser = Parser::new();
    if parser.set_language(&inline_language()).is_ok() {
        for node in inlines {
            let Some(t) = state.layers.parse(&mut parser, text, node.range()) else {
                continue;
            };
            let mut stack = vec![t.root_node()];
            while let Some(n) = stack.pop() {
                if n.kind() == "hard_line_break" {
                    let r = n.byte_range();
                    let (r, face) = if text.char_at(r.start) == Some('\\') {
                        let e = if text.char_before(r.end) == Some('\n') {
                            r.end - 1
                        } else {
                            r.end
                        };
                        (r.start..e, "markdown-ts-hard-line-break-backslash-hidden")
                    } else {
                        let e = text.eol(r.start);
                        let mut b = e;
                        while b > text.bol(r.start) && text.char_before(b) == Some(' ') {
                            b -= 1;
                        }
                        (b..e, "markdown-ts-hard-line-break-space-hidden")
                    };
                    if !r.is_empty() {
                        top.push(Span {
                            range: r,
                            face,
                            under: Vec::new(),
                        });
                    }
                }
                let mut c = n.walk();
                let children: Vec<Node> = n.children(&mut c).collect();
                stack.extend(children);
            }
        }
    }
    let clip = |r: Range<usize>| r.start.max(range.start)..r.end.min(range.end);
    let mut spans = spans;
    for r in code {
        let r = clip(r);
        if !r.is_empty() {
            spans = underlay(spans, r, "markdown-ts-code-block-markup-hidden");
        }
    }
    top.retain_mut(|s| {
        s.range = clip(s.range.clone());
        !s.range.is_empty()
    });
    top.sort_by_key(|s| s.range.start);
    overlay(spans, top)
}

/// `spans` with `face` under their faces over `r`, and alone where they
/// have none there.
fn underlay(spans: Vec<Span>, r: Range<usize>, face: &'static str) -> Vec<Span> {
    let mut out = Vec::with_capacity(spans.len() + 2);
    let mut pos = r.start;
    for mut s in spans {
        if s.range.end <= r.start || s.range.start >= r.end {
            out.push(s);
            continue;
        }
        if s.range.start > pos {
            out.push(Span {
                range: pos..s.range.start,
                face,
                under: Vec::new(),
            });
        }
        // The parts outside `r` keep their faces as they were.
        if s.range.start < r.start {
            out.push(Span {
                range: s.range.start..r.start,
                ..s.clone()
            });
            s.range.start = r.start;
        }
        let rest = (s.range.end > r.end).then(|| Span {
            range: r.end..s.range.end,
            ..s.clone()
        });
        s.range.end = s.range.end.min(r.end);
        pos = s.range.end;
        s.under.push(face);
        out.push(s);
        out.extend(rest);
    }
    if pos < r.end {
        out.push(Span {
            range: pos..r.end,
            face,
            under: Vec::new(),
        });
    }
    out.sort_by_key(|s| s.range.start);
    out
}

/// [`highlight`] as markdown-ts-mode shows the markup.
fn highlight_shown(state: &SyntaxState, text: &Text, range: Range<usize>) -> Vec<Span> {
    let Some(tree) = state.tree() else {
        return Vec::new();
    };
    let range = range.start.min(text.len())..range.end.min(text.len());
    if range.is_empty() {
        return Vec::new();
    }
    let mut apps = Vec::new();
    let block = highlight_query(crate::Lang::Markdown);
    ranked::collect(&block, tree, text, &range, &mut apps);
    let inline = markdown_inline_query();
    let mut parser = Parser::new();
    let mut html_parser = Parser::new();
    let html_ready = html_parser
        .set_language(&crate::Lang::Html.grammar())
        .is_ok();
    let mut html_spans = Vec::new();
    if parser.set_language(&inline_language()).is_ok() {
        for node in inline_nodes(tree, &range) {
            if let Some(t) = state.layers.parse(&mut parser, text, node.range()) {
                ranked::collect(&inline, &t, text, &range, &mut apps);
                if html_ready {
                    collect_html_nodes(
                        &state.layers,
                        &t,
                        "html_tag",
                        &range,
                        &mut html_parser,
                        text,
                        &mut html_spans,
                    );
                }
            }
        }
    }
    if html_ready {
        collect_html_nodes(
            &state.layers,
            tree,
            "html_block",
            &range,
            &mut html_parser,
            text,
            &mut html_spans,
        );
    }
    let spans = ranked::spans(apps, &range, true);
    let mut code = Vec::new();
    for (lang, node) in code_blocks(tree, text, &range) {
        let mut parser = Parser::new();
        let grammar = if lang == crate::Lang::Php
            && text
                .chars_from(node.start_byte())
                .take_while(|(p, _)| *p < node.end_byte())
                .find(|(_, c)| !c.is_whitespace())
                .is_some_and(|(_, c)| c != '<')
        {
            tree_sitter_php::LANGUAGE_PHP_ONLY.into()
        } else {
            lang.grammar()
        };
        if parser.set_language(&grammar).is_err() {
            continue;
        }
        let r = node.start_byte().max(range.start)..node.end_byte().min(range.end);
        state.layers.with_tree(
            &mut parser,
            text,
            node.range(),
            lang.is_page().then_some(lang),
            |t, page| {
                // Share the buffer's one screen of spans across fences.
                // Never retain a separate viewport for each language.
                let spans = state
                    .items
                    .highlight(state, lang, text, t, r.clone(), |part| {
                        crate::highlight::highlight_layers(&state.layers, lang, t, page, text, part)
                    });
                code.extend(overlay(spans, fence_overrides(lang, t, text, &r)));
            },
        );
    }
    let spans = overlay(spans, code);
    html_spans.sort_by_key(|s| s.range.start);
    overlay(spans, html_spans)
}

/// Parses each `kind` node (`html_block` or `html_tag`) overlapping `range`
/// with the HTML grammar and appends its spans, matching markdown-ts-mode's
/// embedded HTML fontification.
fn collect_html_nodes(
    layers: &crate::layers::Layers,
    tree: &Tree,
    kind: &str,
    range: &Range<usize>,
    parser: &mut Parser,
    text: &Text,
    out: &mut Vec<Span>,
) {
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        let r = n.byte_range();
        if r.end <= range.start || r.start >= range.end {
            continue;
        }
        if n.kind() == kind {
            if let Some(t) = layers.parse(parser, text, n.range()) {
                let sub = r.start.max(range.start)..r.end.min(range.end);
                out.extend(crate::highlight::highlight_tree(
                    layers,
                    crate::Lang::Html,
                    &t,
                    text,
                    sub,
                ));
            }
            continue;
        }
        // A fence can have thousands of punctuation children. Its
        // contents are opaque to the Markdown block grammar.
        if n.kind() == "fenced_code_block" {
            continue;
        }
        let mut c = n.walk();
        let children: Vec<Node> = n.children(&mut c).collect();
        stack.extend(children.into_iter().rev());
    }
}

/// The leaf at `pos`, as Emacs's `treesit-node-at` finds it: down through
/// the first child that ends past `pos`; or if that is a leaf after
/// `pos`, a node ending at `pos` if there is one; past all the text, the
/// last leaf. On the empty line after a heading, it finds the heading.
pub fn node_at(root: Node<'_>, pos: usize) -> Node<'_> {
    node_at_in(root, pos, false)
}

/// [`node_at`] among named nodes only (`treesit-node-at` with NAMED).
pub fn named_node_at(root: Node<'_>, pos: usize) -> Node<'_> {
    node_at_in(root, pos, true)
}

fn node_at_in<'t>(root: Node<'t>, pos: usize, named: bool) -> Node<'t> {
    fn first<'t>(n: Node<'t>, p: usize, named: bool) -> Option<Node<'t>> {
        if named {
            n.first_named_child_for_byte(p)
        } else {
            n.first_child_for_byte(p)
        }
    }
    let descend = |p: usize| {
        let mut node = root;
        while let Some(next) = first(node, p, named) {
            node = next;
        }
        node
    };
    let node = descend(pos);
    if node.id() == root.id() {
        let mut node = root;
        loop {
            let last = if named {
                node.named_child_count()
                    .checked_sub(1)
                    .and_then(|i| node.named_child(i as _))
            } else {
                node.child_count()
                    .checked_sub(1)
                    .and_then(|i| node.child(i as _))
            };
            match last {
                Some(l) => node = l,
                None => return node,
            }
        }
    }
    if node.start_byte() <= pos {
        return node;
    }
    let before = descend(pos.saturating_sub(1));
    if before.end_byte() == pos {
        before
    } else {
        node
    }
}

fn parse_local(
    layers: Option<&crate::layers::Layers>,
    text: &Text,
    node: Node,
    language: tree_sitter::Language,
) -> Option<Tree> {
    let mut parser = Parser::new();
    parser.set_language(&language).ok()?;
    crate::layers::parse_local(layers, &mut parser, text, node)
}

/// The local parsers covering point, innermost first. For navigation a
/// range includes its start but not its end. Seek directly to the branch
/// at point, even in a buffer with thousands of paragraphs.
pub(crate) fn local_trees_at(
    layers: Option<&crate::layers::Layers>,
    tree: &Tree,
    text: &Text,
    pos: usize,
) -> Vec<Tree> {
    let mut trees = Vec::new();
    let mut cursor = tree.walk();
    let mut quoted = false;
    while cursor.goto_first_child_for_byte(pos).is_some() {
        let node = cursor.node();
        if !node.byte_range().contains(&pos) {
            break;
        }
        let local = match node.kind() {
            "inline" => {
                if let Some(inline) = parse_local(layers, text, node, inline_language()) {
                    let root = inline.root_node();
                    if let Some(at) = root.descendant_for_byte_range(pos, pos + 1)
                        && let Some(tag) =
                            crate::up::chain(root, at).find(|n| n.kind() == "html_tag")
                        && let Some(html) =
                            parse_local(layers, text, tag, crate::Lang::Html.grammar())
                    {
                        trees.push(html);
                    }
                    trees.push(inline);
                }
                break;
            }
            "html_block" => parse_local(layers, text, node, crate::Lang::Html.grammar()),
            "fenced_code_block" if !quoted => fenced_code(node, text)
                .filter(|(_, code)| code.byte_range().contains(&pos))
                .and_then(|(lang, code)| parse_local(layers, text, code, lang.grammar())),
            kind => {
                quoted |= kind == "block_quote";
                continue;
            }
        };
        trees.extend(local);
        break;
    }
    trees
}

/// Emphasis commands also look inside an inline range just behind point.
fn inline_tree(tree: &Tree, text: &Text, pos: usize) -> Option<Tree> {
    let inline = inline_nodes(tree, &(pos.saturating_sub(1)..pos + 1))
        .into_iter()
        .find(|n| n.start_byte() <= pos && pos <= n.end_byte())?;
    parse_local(None, text, inline, inline_language())
}

/// The emphasis, strong emphasis, strikethrough or code span around `pos`,
/// the outermost of those nested there, in the inline text of a Markdown
/// buffer whose block tree is `tree`: its range and kind.
pub fn emphasis_at(tree: &Tree, text: &Text, pos: usize) -> Option<(Range<usize>, &'static str)> {
    const KINDS: [&str; 4] = ["emphasis", "strong_emphasis", "strikethrough", "code_span"];
    let t = inline_tree(tree, text, pos)?;
    let mut n = Some(node_at(t.root_node(), pos));
    while let Some(x) = n.filter(|x| !KINDS.contains(&x.kind())) {
        n = x.parent();
    }
    let mut n = n?;
    while let Some(p) = n.parent().filter(|p| KINDS.contains(&p.kind())) {
        n = p;
    }
    let kind = KINDS.into_iter().find(|k| *k == n.kind())?;
    Some((n.byte_range(), kind))
}

/// What markdown-ts-mode shows in place of a Markdown buffer's markup when
/// it hides it (`markdown-ts-hide-markup`): sorted ranges that don't
/// overlap, each with the text shown instead, empty where it is just
/// hidden. Delimiters are hidden: emphasis and code span markers, a
/// heading's `#`s with the blanks after them, its closing `#`s and
/// trailing blanks, a setext underline, block quote markers, code fences
/// and their info strings, link brackets and destinations, autolinks'
/// angle brackets, escapes' backslashes, LaTeX delimiters and a thematic
/// break's dashes. List markers show as `● `, `○ `, `◼ `, `• ` by depth,
/// task boxes as `☐` and `☑`, a hard line break as `¶` (one for each
/// trailing space) in editing mode, and an entity as its character.
/// In view mode the breaks themselves stay hidden.
pub fn hidden_markup(tree: &Tree, text: &Text, view: bool) -> Vec<(Range<usize>, String)> {
    markup(tree, None, text, view)
}

impl SyntaxState {
    /// Reuse the inline trees also used to resolve the Markdown faces.
    pub fn hidden_markup(&self, text: &Text, view: bool) -> Option<Vec<(Range<usize>, String)>> {
        Some(markup(self.tree_for(text)?, Some(&self.layers), text, view))
    }
}

fn markup(
    tree: &Tree,
    layers: Option<&crate::layers::Layers>,
    text: &Text,
    view: bool,
) -> Vec<(Range<usize>, String)> {
    let mut out: Vec<(Range<usize>, String)> = Vec::new();
    let mut hide = |r: Range<usize>, s: &str| {
        if r.start < r.end {
            out.push((r, s.to_string()));
        }
    };
    let eol = |p: usize| text.eol(p);
    let skip_blanks = |mut p: usize, limit: usize| {
        while p < limit && matches!(text.char_at(p), Some(' ' | '\t')) {
            p += 1;
        }
        p
    };
    let mut stack = vec![tree.root_node()];
    let mut inlines = Vec::new();
    while let Some(n) = stack.pop() {
        let r = n.byte_range();
        match n.kind() {
            k if k.starts_with("atx_h") && k.ends_with("_marker") => {
                hide(r.start..skip_blanks(r.end, eol(r.end)), "");
            }
            "atx_heading" => {
                // Trailing blanks, and a closing sequence of `#`s with the
                // blanks before it.
                let e = eol(r.start);
                let mut t = e;
                while t > r.start && matches!(text.char_before(t), Some(' ' | '\t')) {
                    t -= 1;
                }
                let mut h = t;
                while h > r.start && text.char_before(h) == Some('#') {
                    h -= 1;
                }
                let content = n.child(0).map_or(r.start, |m| m.end_byte());
                if h < t && h > content && matches!(text.char_before(h), Some(' ' | '\t')) {
                    let mut b = h;
                    while b > r.start && matches!(text.char_before(b), Some(' ' | '\t')) {
                        b -= 1;
                    }
                    hide(b..e, "");
                } else {
                    hide(t..e, "");
                }
            }
            "setext_h1_underline"
            | "setext_h2_underline"
            | "block_quote_marker"
            | "fenced_code_block_delimiter"
            | "info_string" => hide(r.clone(), ""),
            "setext_heading" => {
                // The title's trailing blanks and its newline, which puts
                // the hidden underline on its line.
                if let Some(c) = n.named_child(0) {
                    let mut t = c.end_byte();
                    while t > c.start_byte() && text.char_before(t).is_some_and(char::is_whitespace)
                    {
                        t -= 1;
                    }
                    hide(t..c.end_byte(), "");
                }
            }
            "thematic_break" => hide(r.start..eol(r.start), ""),
            "list_marker_minus" | "list_marker_plus" | "list_marker_star" => {
                let mut depth = -1i32;
                let mut a = Some(n);
                while let Some(x) = a.filter(|x| x.kind() != "section") {
                    if x.kind() == "list" {
                        depth += 1;
                    }
                    a = x.parent();
                }
                let bullet = ["● ", "○ ", "◼ ", "• "][depth.max(0) as usize % 4];
                hide(skip_blanks(r.start, r.end)..r.end, bullet);
            }
            "task_list_marker_unchecked" => hide(r.clone(), "☐"),
            "task_list_marker_checked" => hide(r.clone(), "☑"),
            "link_reference_definition" => {
                let mut c = n.walk();
                let kids: Vec<Node> = n.named_children(&mut c).collect();
                let label = kids.iter().find(|k| k.kind() == "link_label");
                let dest = kids.iter().find(|k| k.kind() == "link_destination");
                if let Some(l) = label {
                    hide(l.start_byte()..l.start_byte() + 1, "");
                    let to = dest.map_or(l.end_byte() + 1, |d| d.start_byte());
                    hide(l.end_byte() - 1..to, "");
                }
                if let Some(d) = dest {
                    hide(d.byte_range(), "");
                }
            }
            "inline" => {
                inlines.push(n);
                // A quoted paragraph's continuation markers.
                let quoted = n
                    .parent()
                    .filter(|p| p.kind() == "paragraph")
                    .and_then(|p| p.parent())
                    .is_some_and(|q| q.kind() == "block_quote");
                if quoted {
                    let mut c = n.walk();
                    for k in n
                        .children(&mut c)
                        .filter(|k| k.kind() == "block_continuation")
                    {
                        hide(k.byte_range(), "");
                    }
                }
                continue;
            }
            _ => {}
        }
        let mut c = n.walk();
        let children: Vec<Node> = n.children(&mut c).collect();
        stack.extend(children.into_iter().rev());
    }
    let mut parser = Parser::new();
    if parser.set_language(&inline_language()).is_ok() {
        for node in inlines {
            if let Some(t) = crate::layers::parse_local(layers, &mut parser, text, node) {
                inline_markup(t.root_node(), text, view, &mut out);
            }
        }
    }
    out.sort_by_key(|(r, _)| (r.start, r.end));
    let mut merged: Vec<(Range<usize>, String)> = Vec::with_capacity(out.len());
    for (r, s) in out {
        match merged.last() {
            Some((last, _)) if r.start < last.end => {}
            _ => merged.push((r, s)),
        }
    }
    merged
}

/// [`hidden_markup`] for the inline grammar's tree under `root`.
fn inline_markup(root: Node, text: &Text, view: bool, out: &mut Vec<(Range<usize>, String)>) {
    let mut hide = |r: Range<usize>, s: &str| {
        if r.start < r.end {
            out.push((r, s.to_string()));
        }
    };
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        let r = n.byte_range();
        match n.kind() {
            "emphasis_delimiter" | "code_span_delimiter" | "link_destination" => {
                hide(r.clone(), "")
            }
            "inline_link"
            | "full_reference_link"
            | "collapsed_reference_link"
            | "shortcut_link"
            | "image" => {
                let mut c = n.walk();
                for k in n.children(&mut c) {
                    if !k.is_named() && matches!(k.kind(), "[" | "]" | "(" | ")" | "!") {
                        hide(k.byte_range(), "");
                    }
                }
            }
            "uri_autolink" | "email_autolink" if r.len() >= 2 => {
                hide(r.start..r.start + 1, "");
                hide(r.end - 1..r.end, "");
            }
            "backslash_escape" => {
                if n.parent().is_none_or(|p| p.kind() != "latex_block") {
                    hide(r.start..r.start + 1, "");
                }
            }
            "latex_block" => {
                let mut c = n.walk();
                for k in n
                    .children(&mut c)
                    .filter(|k| k.kind() == "latex_span_delimiter")
                {
                    hide(k.byte_range(), "");
                }
            }
            "entity_reference" | "numeric_character_reference" => {
                if let Some(c) = decode_entity(&text.slice_string(r.clone())) {
                    hide(r.clone(), &c);
                }
            }
            "hard_line_break" => {
                if text.char_at(r.start) == Some('\\') {
                    let end = if text.char_before(r.end) == Some('\n') {
                        r.end - 1
                    } else {
                        r.end
                    };
                    hide(r.start..end, if view { "" } else { "¶" });
                } else {
                    let e = text.eol(r.start);
                    let mut b = e;
                    while b > text.bol(r.start) && text.char_before(b) == Some(' ') {
                        b -= 1;
                    }
                    if b < e {
                        if view {
                            hide(b..e, "");
                        } else {
                            hide(b..b + 1, &"¶".repeat(e - b));
                            hide(b + 1..e, "");
                        }
                    }
                }
            }
            _ => {}
        }
        let mut c = n.walk();
        let children: Vec<Node> = n.children(&mut c).collect();
        stack.extend(children.into_iter().rev());
    }
}

/// The character an HTML entity stands for: `&#169;`, `&#xA9;`, or one
/// of the common named ones; `None` for one it doesn't know.
fn decode_entity(s: &str) -> Option<String> {
    let body = s.strip_prefix('&')?.strip_suffix(';')?;
    if let Some(num) = body.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) if (1..=6).contains(&hex.len()) => u32::from_str_radix(hex, 16).ok()?,
            None if (1..=7).contains(&num.len()) => num.parse().ok()?,
            _ => return None,
        };
        let c = char::from_u32(code)
            .filter(|_| code > 0)
            .unwrap_or('\u{FFFD}');
        return Some(c.to_string());
    }
    let c = match body {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "laquo" => '«',
        "raquo" => '»',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "deg" => '°',
        "plusmn" => '±',
        "times" => '×',
        "divide" => '÷',
        "euro" => '€',
        "pound" => '£',
        "yen" => '¥',
        "cent" => '¢',
        "sect" => '§',
        "para" => '¶',
        "middot" => '·',
        "bull" => '•',
        "larr" => '←',
        "rarr" => '→',
        "uarr" => '↑',
        "darr" => '↓',
        "harr" => '↔',
        "check" => '✓',
        _ => return None,
    };
    Some(c.to_string())
}

/// The outline headings of a Markdown buffer whose block tree is `tree`,
/// as markdown-ts-mode's tree-sitter outline finds them: where each
/// `section` that starts with an ATX heading starts, and its depth among
/// such sections, from 1. A setext heading isn't one.
pub fn outline_headings(tree: &Tree) -> Vec<(usize, usize)> {
    let heading =
        |n: Node| n.kind() == "section" && n.child(0).is_some_and(|c| c.kind() == "atx_heading");
    let mut out = Vec::new();
    let mut stack = vec![(tree.root_node(), 0)];
    while let Some((n, depth)) = stack.pop() {
        let depth = if heading(n) {
            out.push((n.start_byte(), depth + 1));
            depth + 1
        } else {
            depth
        };
        let mut c = n.walk();
        let children: Vec<Node> = n.children(&mut c).collect();
        stack.extend(children.into_iter().rev().map(|c| (c, depth)));
    }
    out
}

/// The language a fenced block's tag names, as markdown-ts-mode finds a
/// mode for it, ignoring case: its own short names (`sh`, `rs`, `py`,
/// `yml` ...), or the language of the tree-sitter mode named after the
/// tag (`rust` for rust-ts-mode). Tags whose mode isn't one of the
/// tree-sitter modes noel follows have none; Emacs fontifies those with
/// the mode's own rules (`diff`, `sql`, `makefile`), or not at all. `zig`
/// is noel's own Zig mode, which stands where a zig-ts-mode would, and
/// `kotlin` / `kt` / `kts` are noel's own Kotlin mode, and `swift` is
/// noel's own Swift mode.
pub fn fence_lang(tag: &str) -> Option<crate::Lang> {
    use crate::Lang::*;
    Some(match tag.to_ascii_lowercase().as_str() {
        "bash" | "sh" | "shell" => Bash,
        "c" => C,
        "cmake" => Cmake,
        "cpp" | "c++" => Cpp,
        "csharp" | "c#" => CSharp,
        "css" => Css,
        "dockerfile" => Dockerfile,
        "elixir" | "ex" | "exs" => Elixir,
        "heex" | "eex" | "leex" => Heex,
        "erb" => Erb,
        "vue" => Vue,
        "svelte" => Svelte,
        "nix" | "nixos" => Nix,
        "dart" => Dart,
        "scala" | "scala3" | "sbt" => Scala,
        "php" => Php,
        "ruby" | "rb" => Ruby,
        "go" | "golang" => Go,
        "gomod" | "go-mod" => GoMod,
        "gowork" | "go-work" => GoWork,
        "html" => Html,
        "java" => Java,
        "javascript" | "js" => JavaScript,
        "json" | "jsonc" | "jsonl" | "ndjson" => Json,
        "kotlin" | "kt" | "kts" => Kotlin,
        "lua" => Lua,
        "python" | "py" => Python,
        "rust" | "rs" => Rust,
        "swift" => Swift,
        "toml" => Toml,
        "tsx" => Tsx,
        "typescript" | "ts" => TypeScript,
        "yaml" | "yml" => Yaml,
        "zig" => Zig,
        "xml" | "svg" | "xsl" | "xslt" | "xsd" | "plist" => Xml,
        "graphql" | "gql" => Graphql,
        "scss" => Scss,
        "astro" => Astro,
        "prisma" => Prisma,
        "latex" | "tex" => Latex,
        "typst" | "typ" => Typst,
        "haskell" | "hs" => Haskell,
        "ocaml" | "ml" => Ocaml,
        "mli" | "ocaml-interface" => OcamlInterface,
        "clojure" | "clj" | "cljs" | "cljc" | "edn" => Clojure,
        "erlang" | "erl" => Erlang,
        "gleam" => Gleam,
        "fish" => Fish,
        "nu" | "nushell" => Nu,
        "odin" => Odin,
        "glsl" | "vert" | "frag" | "comp" => Glsl,
        "wgsl" | "wesl" => Wgsl,
        "cue" => Cue,
        "rego" => Rego,
        _ => return None,
    })
}

/// Where markdown-ts-mode's faces for a fenced block's code differ from
/// the language's own mode's, at the author's level, and how: spans to
/// put over the language's.
///
/// - YAML's and TOML's delimiters are in `font-lock-delimiter-face`:
///   markdown-ts-mode sets the two up for front matter itself, with its
///   own features, which include delimiters.
/// - A Python f-string's interpolations are string, braces and code: its
///   features for Python leave out python-ts-mode's for them.
fn fence_overrides(lang: crate::Lang, tree: &Tree, text: &Text, range: &Range<usize>) -> Vec<Span> {
    static YAML: OnceLock<Option<Query>> = OnceLock::new();
    static TOML: OnceLock<Option<Query>> = OnceLock::new();
    static PYTHON: OnceLock<Option<Query>> = OnceLock::new();
    let (cell, source, face) = match lang {
        crate::Lang::Yaml => (&YAML, r#"[":" "-" "," "?"] @d"#, "font-lock-delimiter-face"),
        crate::Lang::Toml => (&TOML, r#""=" @d"#, "font-lock-delimiter-face"),
        crate::Lang::Python => (&PYTHON, "(interpolation) @d", "font-lock-string-face"),
        _ => return Vec::new(),
    };
    let Some(q) = cell
        .get_or_init(|| Query::new(&lang.grammar(), source).ok())
        .as_ref()
    else {
        return Vec::new();
    };
    let rope = text.rope();
    let len = rope.len();
    let source = |node: Node| {
        let r = node.byte_range();
        rope.slice(r.start.min(len)..r.end.min(len))
            .chunks()
            .map(str::as_bytes)
    };
    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(range.clone());
    let mut out: Vec<Span> = Vec::new();
    for root in crate::highlight::query_roots(tree, range) {
        let mut captures = cursor.captures(q, root, source);
        while let Some((m, i)) = captures.next() {
            let r = m.captures()[*i].node.byte_range();
            let r = r.start.max(range.start)..r.end.min(range.end);
            if !r.is_empty() {
                out.push(Span {
                    range: r,
                    face,
                    under: Vec::new(),
                });
            }
        }
    }
    // Sorted, with nested ones (an f-string in an interpolation) merged.
    out.sort_by_key(|s| s.range.start);
    let mut merged: Vec<Span> = Vec::with_capacity(out.len());
    for s in out {
        match merged.last_mut() {
            Some(last) if s.range.start < last.range.end => {
                last.range.end = last.range.end.max(s.range.end);
            }
            _ => merged.push(s),
        }
    }
    merged
}

fn fenced_code<'t>(node: Node<'t>, text: &Text) -> Option<(crate::Lang, Node<'t>)> {
    let mut cursor = node.walk();
    let info = node
        .children(&mut cursor)
        .find(|n| n.kind() == "info_string")?;
    let tag = info
        .children(&mut cursor)
        .find(|n| n.kind() == "language")?;
    let lang = fence_lang(&text.slice_string(tag.byte_range()))?;
    let code = node
        .children(&mut cursor)
        .find(|n| n.kind() == "code_fence_content")?;
    Some((lang, code))
}

/// An embedded parser used by indentation commands. Its range includes
/// leading whitespace, which the first node of the parsed tree may not.
pub struct IndentBlock {
    pub lang: crate::Lang,
    pub range: Range<usize>,
    pub tree: Tree,
}

/// A recognized fence installs tree-sitter indentation for the document,
/// leaving lines outside those parsers alone. Parse only the blocks the
/// command visits, once even when it visits every line.
pub fn indent_blocks(
    state: &SyntaxState,
    text: &Text,
    range: Range<usize>,
) -> Option<Vec<IndentBlock>> {
    let tree = state.tree_for(text)?;
    let layers = Some(&state.layers);
    let blocks = code_blocks(tree, text, &(0..text.len()));
    if blocks.is_empty() {
        return None;
    }
    Some(
        blocks
            .into_iter()
            .filter_map(|(lang, node)| {
                if node.start_byte() >= range.end || node.end_byte() <= range.start {
                    return None;
                }
                Some(IndentBlock {
                    lang,
                    range: node.byte_range(),
                    tree: parse_local(layers, text, node, lang.grammar())?,
                })
            })
            .collect(),
    )
}

/// The fenced blocks that `range` overlaps with a language noel
/// highlights, and the node of their code. A block in a block quote is
/// left to the quote's face, as Emacs leaves it.
fn code_blocks<'t>(
    tree: &'t Tree,
    text: &Text,
    range: &Range<usize>,
) -> Vec<(crate::Lang, Node<'t>)> {
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        let r = n.byte_range();
        if r.end <= range.start || r.start >= range.end || n.kind() == "block_quote" {
            continue;
        }
        if n.kind() == "fenced_code_block" {
            out.extend(fenced_code(n, text));
            continue;
        }
        let mut c = n.walk();
        let children: Vec<Node> = n.children(&mut c).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

/// The `inline` nodes of the block tree that `range` overlaps.
fn inline_nodes<'t>(tree: &'t Tree, range: &Range<usize>) -> Vec<Node<'t>> {
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        let r = n.byte_range();
        if r.end < range.start || r.start > range.end {
            continue;
        }
        if n.kind() == "inline" {
            if r.end > range.start && r.start < range.end {
                out.push(n);
            }
            continue;
        }
        // A fence can have thousands of punctuation children. Its
        // contents are opaque to the Markdown block grammar.
        if n.kind() == "fenced_code_block" {
            continue;
        }
        let mut c = n.walk();
        let children: Vec<Node> = n.children(&mut c).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::Lang;

    fn spans(src: &str) -> (Text, Vec<Span>) {
        let text = Text::from_str(src);
        let mut state = SyntaxState::new(Lang::Markdown);
        state.update(&text, Duration::from_secs(10));
        let spans = highlight(&state, &text, 0..text.len());
        (text, spans)
    }

    fn face_of(text: &Text, spans: &[Span], word: &str) -> Option<&'static str> {
        let at = text.slice_string(0..text.len()).find(word).unwrap();
        spans.iter().find(|s| s.range.contains(&at)).map(|s| s.face)
    }

    /// The inline grammar takes time quadratic in the length of a run of
    /// emphasis marks, in Emacs too, and would take a minute over this
    /// one. Its parse is given up, and not tried again while the text is
    /// as it was; the paragraph after it has its faces. No oracle can
    /// cover this: what counts is the time.
    #[test]
    fn inline_text_too_slow_to_parse_goes_without_faces() {
        let src = format!("{}yes *more*\n\nSome *text*.\n", "_".repeat(30_000));
        let mut text = Text::from_str(&src);
        let mut state = SyntaxState::new(Lang::Markdown);
        state.update(&text, Duration::from_secs(10));
        let started = std::time::Instant::now();
        let spans = highlight(&state, &text, 0..text.len());
        assert_eq!(ranked::slow_texts(), 1);
        assert_eq!(highlight(&state, &text, 0..text.len()), spans);
        assert_eq!(ranked::slow_texts(), 1);
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(face_of(&text, &spans, "more"), None);
        assert_eq!(face_of(&text, &spans, "text"), Some("markdown-ts-emphasis"));

        // Changed, it is tried again.
        text.replace(0..29_990, "").unwrap();
        state.update(&text, Duration::from_secs(10));
        let spans = highlight(&state, &text, 0..text.len());
        assert_eq!(face_of(&text, &spans, "more"), Some("markdown-ts-emphasis"));
    }

    #[test]
    fn fence_tags_name_languages_ignoring_case() {
        assert_eq!(fence_lang("rust"), Some(Lang::Rust));
        assert_eq!(fence_lang("RS"), Some(Lang::Rust));
        assert_eq!(fence_lang("Python"), Some(Lang::Python));
        assert_eq!(fence_lang("yml"), Some(Lang::Yaml));
        assert_eq!(fence_lang("sh"), Some(Lang::Bash));
        assert_eq!(fence_lang("Java"), Some(Lang::Java));
        assert_eq!(fence_lang("cpp"), Some(Lang::Cpp));
        assert_eq!(fence_lang("C++"), Some(Lang::Cpp));
        assert_eq!(fence_lang("zig"), Some(Lang::Zig));
        assert_eq!(fence_lang("kotlin"), Some(Lang::Kotlin));
        assert_eq!(fence_lang("kt"), Some(Lang::Kotlin));
        assert_eq!(fence_lang("kts"), Some(Lang::Kotlin));
        assert_eq!(fence_lang("Kotlin"), Some(Lang::Kotlin));
        assert_eq!(fence_lang("Swift"), Some(Lang::Swift));
        assert_eq!(fence_lang("rb"), Some(Lang::Ruby));
        assert_eq!(fence_lang("PHP"), Some(Lang::Php));
        assert_eq!(fence_lang("exs"), Some(Lang::Elixir));
        assert_eq!(fence_lang("HEEx"), Some(Lang::Heex));
        assert_eq!(fence_lang("CMake"), Some(Lang::Cmake));
        assert_eq!(fence_lang("lua"), Some(Lang::Lua));
        assert_eq!(fence_lang("C#"), Some(Lang::CSharp));
        assert_eq!(fence_lang("csharp"), Some(Lang::CSharp));
        assert_eq!(fence_lang("css"), Some(Lang::Css));
        assert_eq!(fence_lang("HTML"), Some(Lang::Html));
        assert_eq!(fence_lang("cs"), None);
        assert_eq!(fence_lang("gowork"), Some(Lang::GoWork));
        // Emacs fontifies these with a mode's own rules, or not at all.
        for tag in ["sql", "diff", "makefile", "proto", "text", ""] {
            assert_eq!(fence_lang(tag), None, "{tag}");
        }
    }

    #[test]
    fn php_fences_with_and_without_opening_tags() {
        for prefix in ["<?php ", "  "] {
            let (text, spans) = spans(&format!("```php\n{prefix}function speak() {{}}\n```\n"));
            assert_eq!(
                face_of(&text, &spans, "speak"),
                Some("font-lock-function-name-face")
            );
        }
    }

    // Each checked against what markdown-ts-mode shows for the same text.
    #[test]
    fn fenced_code_is_highlighted_as_its_language() {
        let (text, spans) = spans(
            "Text.\n\n```rust,ignore\nfn main() {}\n```\n\n- item\n\n  ```go\n  func f() {}\n  ```\n\n> ```py\n> def g(): pass\n> ```\n",
        );
        assert_eq!(face_of(&text, &spans, "fn"), Some("font-lock-keyword-face"));
        assert_eq!(
            face_of(&text, &spans, "main"),
            Some("font-lock-function-name-face")
        );
        // In a list item too, but not in a block quote.
        assert_eq!(
            face_of(&text, &spans, "func"),
            Some("font-lock-keyword-face")
        );
        assert_ne!(
            face_of(&text, &spans, "def"),
            Some("font-lock-keyword-face")
        );
        for w in spans.windows(2) {
            assert!(w[0].range.end <= w[1].range.start, "{spans:?}");
        }
    }

    #[test]
    fn nested_interpolations_make_one_string() {
        let (text, spans) = spans("```python\nx = f\"{f'{y}'}\"\n```\n");
        assert_eq!(face_of(&text, &spans, "{f'"), Some("font-lock-string-face"));
        assert_eq!(face_of(&text, &spans, "y}"), Some("font-lock-string-face"));
        for w in spans.windows(2) {
            assert!(w[0].range.end <= w[1].range.start, "{spans:?}");
        }
    }
}
