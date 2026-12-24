//! Highlighting (design §15.4): run a language's highlight query over a
//! byte range of the tree and turn the captures into face spans.

use std::ops::Range;

use noel_text::Text;
use streaming_iterator::StreamingIterator;
use tree_sitter::{Node, QueryCursor, Tree};

use crate::parse::SyntaxState;
use crate::queries::{HighlightQuery, highlight_query};
use crate::{Lang, mhtml, ranked};

/// A node with as many children as this is looked over for a run of
/// [`RUN`] that aren't named.
const WIDE: u32 = 4096;
const RUN: usize = 1024;

/// The nodes to run a highlight query from for the text in `range`: the
/// root, in all but one case. At each node it visits, tree-sitter's query
/// cursor looks through the siblings after it for a named one, so a node
/// with a long run of children that aren't named, a hundred thousand `{`
/// that the parser could make nothing of, takes it time by the square of
/// their number, and drawing a screen minutes. For a node like that on
/// the way to `range`, the query is run from each of its children there
/// instead, which have no siblings to the cursor. A pattern that reaches
/// from such a node into its children finds nothing then, where there was
/// little to find.
pub(crate) fn query_roots<'t>(tree: &'t Tree, range: &Range<usize>) -> Vec<Node<'t>> {
    query_roots_for(tree, range, false)
}

pub(crate) fn query_roots_for<'t>(
    tree: &'t Tree,
    range: &Range<usize>,
    per_item: bool,
) -> Vec<Node<'t>> {
    let mut roots = Vec::new();
    // The nodes still to look at, the next one last.
    let mut pending = vec![tree.root_node()];
    while let Some(node) = pending.pop() {
        // A query cursor still visits the root's other children on
        // its way to the requested bytes. For item-local patterns, seek
        // straight to the first visible item in a large source file.
        let split = per_item
            && matches!(node.kind(), "source_file" | "program" | "translation_unit")
            && node.child_count() >= 256;
        if !split && (node.child_count() < WIDE || !long_unnamed_run(node)) {
            roots.push(node);
            continue;
        }
        let at = pending.len();
        let mut c = node.walk();
        if c.goto_first_child_for_byte(range.start).is_some() {
            loop {
                let child = c.node();
                if child.start_byte() >= range.end {
                    break;
                }
                if child.end_byte() > range.start {
                    pending.push(child);
                }
                if !c.goto_next_sibling() {
                    break;
                }
            }
        }
        pending[at..].reverse();
    }
    roots
}

/// Whether [`RUN`] of `node`'s children in a row aren't named.
fn long_unnamed_run(node: Node) -> bool {
    let mut c = node.walk();
    if !c.goto_first_child() {
        return false;
    }
    let mut run = 0;
    loop {
        if c.node().is_named() {
            run = 0;
        } else {
            run += 1;
            if run >= RUN {
                return true;
            }
        }
        if !c.goto_next_sibling() {
            return false;
        }
    }
}

/// Bytes of the text shown in a face.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub face: &'static str,
    /// Faces under `face`, highest first, whose attributes show where it
    /// has none, as when Emacs merges a list of faces (Markdown's).
    pub under: Vec<&'static str>,
}

/// Something shown over a range of bytes, a part of which is shown the
/// same way: a [`Span`], or a range and what the editor draws it with.
pub trait Ranged: Clone {
    fn range(&self) -> &Range<usize>;
    fn range_mut(&mut self) -> &mut Range<usize>;
}

impl Ranged for Span {
    fn range(&self) -> &Range<usize> {
        &self.range
    }

    fn range_mut(&mut self) -> &mut Range<usize> {
        &mut self.range
    }
}

impl<T: Clone> Ranged for (Range<usize>, T) {
    fn range(&self) -> &Range<usize> {
        &self.0
    }

    fn range_mut(&mut self) -> &mut Range<usize> {
        &mut self.0
    }
}

/// `base` with `top` over it: where `top` has something, it replaces
/// what `base` has. Both are sorted and don't overlap, and so is the
/// result.
pub fn overlay<T: Ranged>(base: Vec<T>, top: Vec<T>) -> Vec<T> {
    if top.is_empty() {
        return base;
    }
    let part = |b: &T, r: Range<usize>| {
        let mut b = b.clone();
        *b.range_mut() = r;
        b
    };
    let mut out = Vec::with_capacity(base.len() + top.len());
    let mut ti = 0;
    for b in base {
        let end = b.range().end;
        let mut start = b.range().start;
        while start < end {
            while ti < top.len() && top[ti].range().end <= start {
                ti += 1;
            }
            let Some(t) = top.get(ti).map(Ranged::range).filter(|t| t.start < end) else {
                out.push(part(&b, start..end));
                break;
            };
            if t.start > start {
                out.push(part(&b, start..t.start));
            }
            start = t.end.max(start);
        }
    }
    out.extend(top);
    out.sort_by_key(|s| s.range().start);
    out
}

/// Capture names and their faces, aiming to look like the author's
/// Emacs. `None` means no face, and stops the fallback to a shorter name.
const FACES: &[(&str, Option<&str>)] = &[
    ("comment", Some("font-lock-comment-face")),
    ("comment.documentation", Some("font-lock-doc-face")),
    ("string", Some("font-lock-string-face")),
    ("string.special", Some("font-lock-string-face")),
    ("string.escape", Some("font-lock-escape-face")),
    ("string.regexp", Some("font-lock-regexp-face")),
    ("keyword", Some("font-lock-keyword-face")),
    ("function", Some("font-lock-function-name-face")),
    // Emacs's modes mostly leave calls alone.
    ("function.call", None),
    ("function.method.call", None),
    ("function.builtin", Some("font-lock-builtin-face")),
    // Beyond §15.4: macros, as rust-mode and c-mode show them.
    ("function.macro", Some("font-lock-preprocessor-face")),
    ("type", Some("font-lock-type-face")),
    ("type.builtin", Some("font-lock-type-face")),
    ("constant", Some("font-lock-constant-face")),
    ("constant.builtin", Some("font-lock-constant-face")),
    ("boolean", Some("font-lock-constant-face")),
    ("number", Some("font-lock-number-face")),
    ("variable", None),
    ("variable.parameter", Some("font-lock-variable-name-face")),
    // Also beyond §15.4, as above.
    ("variable.definition", Some("font-lock-variable-name-face")),
    ("variable.member", None),
    ("property", None),
    ("attribute", Some("font-lock-preprocessor-face")),
    // Beyond design §15.4, as the author's modes show them: namespaces
    // (rust-mode, protobuf-mode), interpolations in strings (hcl-mode,
    // sh-mode), and names where they are declared.
    ("module", Some("font-lock-constant-face")),
    ("embedded", Some("font-lock-variable-name-face")),
    ("operator", None),
    ("punctuation", None),
    ("tag", Some("font-lock-function-name-face")),
    ("error", None),
];

/// The face for a capture name: the table's entry for the name, or else
/// for its longest dotted prefix that has one (`function.method.call`,
/// `function.method`, `function`). `None` if there is no entry at all.
pub fn face_for_capture(name: &str) -> Option<&'static str> {
    let mut name = name;
    loop {
        if let Some(&(_, face)) = FACES.iter().find(|(n, _)| *n == name) {
            return face;
        }
        name = &name[..name.rfind('.')?];
    }
}

/// One capture of a node.
struct Hit<'tree> {
    node: Node<'tree>,
    start: usize,
    end: usize,
    pattern: usize,
    /// The capture's position in its match, so that `@a @b` on one node
    /// gives `b`.
    position: usize,
    face: Option<&'static str>,
}

/// Face spans for the bytes in `range`: sorted, not overlapping, and
/// within `range`. Bytes without a face have no span.
///
/// For one node, the capture from the last pattern wins, as in
/// tree-sitter's own highlighter since 0.22, which the vendored queries
/// are written for. A capture with no face shows the faces of the nodes
/// around it. Between nested nodes, the inner one wins.
pub fn highlight(state: &SyntaxState, text: &Text, range: Range<usize>) -> Vec<Span> {
    if state.lang() == crate::Lang::Markdown {
        return crate::markdown::highlight(state, text, range);
    }
    if state.lang() == crate::Lang::Mhtml {
        return crate::mhtml::highlight(state, text, range);
    }
    let Some(tree) = state.tree() else {
        return Vec::new();
    };
    state
        .items
        .highlight(state, state.lang(), text, tree, range, |part| {
            highlight_layers(
                &state.layers,
                state.lang(),
                tree,
                state.mhtml_trees(),
                text,
                part,
            )
        })
}

/// Paint the host, then any included HTML, then the embedded languages.
/// Clipping each layer keeps a string crossing a template tag from
/// covering the tag or the code inside it.
pub(crate) fn highlight_layers(
    layers: &crate::layers::Layers,
    lang: Lang,
    tree: &Tree,
    page: Option<&mhtml::MhtmlTrees>,
    text: &Text,
    range: Range<usize>,
) -> Vec<Span> {
    let mut base = highlight_tree(layers, lang, tree, text, range.clone());
    let Some(page) = page else {
        return base;
    };
    if let Some(html) = &page.html {
        let html = mhtml::page_spans(layers, html, None, text, range.clone());
        base = overlay(base, mhtml::clip_to_ranges(html, &page.html_ranges));
    }
    if matches!(lang, Lang::Vue | Lang::Svelte | Lang::Astro | Lang::Heex) {
        let expressions = template_spans(layers, lang, tree, text, &range, Some(page));
        base = overlay(base, expressions);
    }
    overlay(base, mhtml::embedded_spans(layers, page, text, range))
}

/// [`highlight`] for `tree`, a parse of `text` (or of a part of it, as
/// Markdown's fenced code) in `lang`, which isn't Markdown.
pub(crate) fn highlight_tree(
    layers: &crate::layers::Layers,
    lang: crate::Lang,
    tree: &Tree,
    text: &Text,
    range: Range<usize>,
) -> Vec<Span> {
    // The PHP-only grammar has different symbol IDs for the same
    // syntax, so it needs a separately compiled copy of the query.
    let q = if lang == Lang::Php && *tree.language() == tree_sitter_php::LANGUAGE_PHP_ONLY.into() {
        crate::queries::php_only_query()
    } else {
        highlight_query(lang)
    };
    if q.ranks.is_some() {
        let range = range.start.min(text.len())..range.end.min(text.len());
        let mut apps = Vec::new();
        crate::ranked::collect(&q, tree, text, &range, &mut apps);
        if lang == crate::Lang::JavaScript {
            crate::ranked::collect_jsdoc(layers, tree, text, &range, &mut apps);
        }
        let spans = crate::ranked::spans(apps, &range, false);
        let spans = crate::sql_strings::highlight(layers, lang, tree, text, spans);
        if matches!(lang, Lang::Elixir | Lang::Php) {
            return overlay(
                spans,
                template_spans(layers, lang, tree, text, &range, None),
            );
        }
        return spans;
    }
    highlight_with(&q, tree, text, range)
}

/// Each PHPDoc comment, ~H sigil and HEEx expression has its own
/// delimiters and scope. Parse only visible ones. An Elixir expression
/// inside HEEx is the innermost layer, even in a malformed template.
fn template_spans(
    layers: &crate::layers::Layers,
    lang: Lang,
    tree: &Tree,
    text: &Text,
    range: &Range<usize>,
    page: Option<&mhtml::MhtmlTrees>,
) -> Vec<Span> {
    let (grammar, q) = match lang {
        Lang::Php => (
            tree_sitter_phpdoc::LANGUAGE.into(),
            crate::queries::phpdoc_query(),
        ),
        Lang::Elixir => (Lang::Heex.grammar(), highlight_query(Lang::Heex)),
        Lang::Heex => (Lang::Elixir.grammar(), highlight_query(Lang::Elixir)),
        Lang::Vue | Lang::Svelte => {
            let script = page.map_or(Lang::JavaScript, mhtml::MhtmlTrees::script_lang);
            (script.grammar(), highlight_query(script))
        }
        Lang::Astro => (
            Lang::TypeScript.grammar(),
            highlight_query(Lang::TypeScript),
        ),
        _ => return Vec::new(),
    };
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&grammar).is_err() {
        return Vec::new();
    }
    let mut stack = query_roots_for(tree, range, true);
    let mut spans = Vec::new();
    while let Some(n) = stack.pop() {
        let r = n.byte_range();
        if r.end <= range.start || r.start >= range.end || r.is_empty() {
            continue;
        }
        let embed = match (lang, n.kind()) {
            (Lang::Vue | Lang::Svelte | Lang::Astro, _) => mhtml::is_expression(lang, n),
            (Lang::Php, "comment") => r.len() >= 3 && text.starts_with_at(r.start, "/**"),
            (Lang::Elixir, "quoted_content") => n
                .parent()
                .is_some_and(|p| p.kind() == "sigil" && text.starts_with_at(p.start_byte(), "~H")),
            (
                Lang::Heex,
                "expression_value" | "partial_expression_value" | "ending_expression_value",
            ) => page.is_none_or(|p| p.embedded_at(r.start).is_none()),
            _ => false,
        };
        if !embed {
            stack.extend(n.named_children(&mut n.walk()));
            continue;
        }
        let page_lang = (lang == Lang::Elixir).then_some(Lang::Heex);
        layers.with_tree(&mut parser, text, n.range(), page_lang, |t, page| {
            let part = r.start.max(range.start)..r.end.min(range.end);
            let mut embedded = if q.ranks.is_some() {
                let mut apps = Vec::new();
                ranked::collect(&q, t, text, &part, &mut apps);
                ranked::spans(apps, &part, false)
            } else {
                highlight_with(&q, t, text, part.clone())
            };
            if lang == Lang::Elixir {
                embedded = overlay(
                    embedded,
                    template_spans(layers, Lang::Heex, t, text, &part, page),
                );
                if let Some(page) = page {
                    embedded = overlay(embedded, mhtml::embedded_spans(layers, page, text, part));
                }
            }
            spans.extend(embedded);
        });
    }
    spans.sort_by_key(|s| s.range.start);
    spans
}

/// [`highlight`] with a given query and tree.
pub fn highlight_with(
    q: &HighlightQuery,
    tree: &Tree,
    text: &Text,
    range: Range<usize>,
) -> Vec<Span> {
    let range = range.start.min(text.len())..range.end.min(text.len());
    if range.is_empty() {
        return Vec::new();
    }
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
    let mut hits = Vec::new();
    for root in query_roots(tree, &range) {
        let mut captures = cursor.captures(&q.query, root, source);
        while let Some((m, i)) = captures.next() {
            let c = m.captures()[*i];
            if q.hidden[c.index as usize] {
                continue;
            }
            let (start, end) = (c.node.start_byte(), c.node.end_byte());
            if start >= end || end <= range.start || start >= range.end {
                continue;
            }
            hits.push(Hit {
                node: c.node,
                start,
                end,
                pattern: m.pattern_index,
                position: *i,
                face: q.faces[c.index as usize],
            });
        }
    }

    // Outer nodes first, and each node's captures together, in pattern
    // order.
    hits.sort_unstable_by(|a, b| {
        (a.start, b.end, a.node.id(), a.pattern, a.position).cmp(&(
            b.start,
            a.end,
            b.node.id(),
            b.pattern,
            b.position,
        ))
    });
    let mut winners: Vec<Hit> = Vec::with_capacity(hits.len());
    for h in hits {
        match winners.last_mut() {
            Some(last) if last.node.id() == h.node.id() => *last = h,
            _ => winners.push(h),
        }
    }
    // A node whose capture has no face shows the faces around it.
    winners.retain(|w| w.face.is_some());
    order_equal_ranges(&mut winners);

    let mut spans: Vec<Span> = Vec::new();
    let mut emit = |from: usize, to: usize, face: &'static str| {
        let (from, to) = (from.max(range.start), to.min(range.end));
        if from >= to {
            return;
        }
        match spans.last_mut() {
            Some(last) if last.range.end == from && last.face == face => last.range.end = to,
            _ => spans.push(Span {
                range: from..to,
                face,
                under: Vec::new(),
            }),
        }
    };
    // The faced nodes enclosing `pos`, innermost last.
    let mut stack: Vec<(usize, &'static str)> = Vec::new();
    let mut pos = range.start;
    for w in &winners {
        let Some(face) = w.face else {
            continue;
        };
        while let Some(&(end, outer)) = stack.last() {
            if end > w.start {
                break;
            }
            emit(pos, end, outer);
            pos = pos.max(end);
            stack.pop();
        }
        let mut end = w.end;
        if let Some(&(outer_end, outer)) = stack.last() {
            emit(pos, w.start, outer);
            end = end.min(outer_end);
        }
        pos = pos.max(w.start);
        stack.push((end, face));
    }
    while let Some((end, face)) = stack.pop() {
        emit(pos, end, face);
        pos = pos.max(end);
    }
    spans
}

/// Puts an ancestor before its descendants among nodes with the same
/// range, which sort in no particular order.
fn order_equal_ranges(winners: &mut [Hit]) {
    let mut i = 0;
    while i < winners.len() {
        let mut j = i + 1;
        while j < winners.len()
            && (winners[j].start, winners[j].end) == (winners[i].start, winners[i].end)
        {
            j += 1;
        }
        if j - i > 1 {
            winners[i..j].sort_by_cached_key(|h| depth(h.node));
        }
        i = j;
    }
}

fn depth(mut node: Node) -> usize {
    let mut d = 0;
    while let Some(p) = node.parent() {
        d += 1;
        node = p;
    }
    d
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use super::*;
    use crate::language::Lang;

    #[test]
    fn visible_items_have_the_same_faces_as_a_whole_file_query() {
        for (lang, item) in [
            (
                Lang::Rust,
                "/// A method.\nfn run(x: u32) -> u32 { x + 1 }\n",
            ),
            (
                Lang::Go,
                "// A method.\nfunc run(x int) int { return x + 1 }\n",
            ),
            (
                Lang::JavaScript,
                "/** A method. */\nfunction run(x) { return x + 1; }\n",
            ),
            (
                Lang::TypeScript,
                "export const run = (x: number) => x + 1;\n",
            ),
            (
                Lang::Tsx,
                "export function Run() { return <span id=\"run\">Hi</span>; }\n",
            ),
            (
                Lang::C,
                "/* A method. */\nint run(int x) { return x + 1; }\n",
            ),
            (
                Lang::Cpp,
                "/// A method.\nclass C { public: int run(int x); };\n",
            ),
        ] {
            let text = Text::from_str(&item.repeat(300));
            let mut s = SyntaxState::new(lang);
            s.update(&text, Duration::from_secs(5));
            let tree = s.tree().unwrap();
            assert!(tree.root_node().child_count() >= 256);
            let (mut q, _) = HighlightQuery::new(
                lang,
                crate::queries::embedded_query(lang),
                Path::new("test.scm"),
            )
            .unwrap();
            for start in [0, item.len() * 174 + 18, text.len() - 57] {
                let range = start..(start + 193).min(text.len());
                let faces = |q: &HighlightQuery| {
                    let mut apps = Vec::new();
                    crate::ranked::collect(q, tree, &text, &range, &mut apps);
                    crate::ranked::spans(apps, &range, false)
                };
                q.per_item = false;
                let expected = faces(&q);
                assert!(!expected.is_empty());
                q.per_item = true;
                assert_eq!(faces(&q), expected);
            }
        }
    }

    #[test]
    fn faces_fall_back_to_the_longest_prefix() {
        assert_eq!(face_for_capture("comment"), Some("font-lock-comment-face"));
        assert_eq!(
            face_for_capture("keyword.control.repeat"),
            Some("font-lock-keyword-face")
        );
        assert_eq!(
            face_for_capture("function.method"),
            Some("font-lock-function-name-face")
        );
        assert_eq!(face_for_capture("function.method.call"), None);
        assert_eq!(face_for_capture("function.call.special"), None);
        assert_eq!(
            face_for_capture("string.special.key"),
            Some("font-lock-string-face")
        );
        assert_eq!(face_for_capture("variable.builtin"), None);
        assert_eq!(face_for_capture("spell"), None);
        assert_eq!(face_for_capture(""), None);
    }

    /// The spans for `src` highlighted with `query`, as text and face.
    fn spans(lang: Lang, query: &str, src: &str) -> Vec<(String, &'static str)> {
        let (q, _) = HighlightQuery::new(lang, query, Path::new("test.scm")).unwrap();
        let text = Text::from_str(src);
        let mut s = SyntaxState::new(lang);
        s.update(&text, Duration::from_secs(5));
        highlight_with(&q, s.tree().unwrap(), &text, 0..text.len())
            .into_iter()
            .map(|sp| (src[sp.range].to_string(), sp.face))
            .collect()
    }

    const COMMENT: &str = "font-lock-comment-face";
    const FUNCTION: &str = "font-lock-function-name-face";
    const STRING: &str = "font-lock-string-face";

    #[test]
    fn the_last_pattern_wins_for_a_node() {
        let src = "package p\n\nfunc f() { g() }\n";
        let q = "(identifier) @function
                 (call_expression function: (identifier) @function.call)
                 ((identifier) @_name (#eq? @_name \"f\"))";
        // `@_name` only feeds the predicate.
        assert_eq!(spans(Lang::Go, q, src), [("f".into(), FUNCTION)]);
    }

    #[test]
    fn inner_nodes_win_and_faceless_captures_show_through() {
        let src = "package p\n\nvar x = g(1)\n";
        let q = "(call_expression) @string
                 (argument_list) @comment
                 (int_literal) @variable";
        assert_eq!(
            spans(Lang::Go, q, src),
            [("g".into(), STRING), ("(1)".into(), COMMENT)]
        );
    }

    #[test]
    fn the_descendant_wins_between_nodes_with_the_same_range() {
        // The call is the statement's only child.
        let src = "package p\n\nfunc f() {\n\tg()\n}\n";
        for q in [
            "(call_expression) @string (expression_statement) @comment",
            "(expression_statement) @comment (call_expression) @string",
        ] {
            assert_eq!(spans(Lang::Go, q, src), [("g()".into(), STRING)], "{q}");
        }
    }

    #[test]
    fn spans_are_clipped_to_the_range() {
        let src = "// one\n// two\nfn main() {}\n";
        let text = Text::from_str(src);
        let mut s = SyntaxState::new(Lang::Rust);
        s.update(&text, Duration::from_secs(5));
        let got = highlight(&s, &text, 3..10);
        assert_eq!(
            got,
            [
                Span {
                    range: 3..6,
                    face: "font-lock-comment-face",
                    under: Vec::new(),
                },
                Span {
                    range: 7..10,
                    face: "font-lock-comment-face",
                    under: Vec::new(),
                },
            ]
        );
        assert!(highlight(&s, &text, 6..6).is_empty());
        assert!(highlight(&s, &text, 100..200).is_empty());
    }
}
