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

use crate::highlight::Span;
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
    if parser.set_language(&inline_language()).is_ok() {
        for node in inline_nodes(tree, &range) {
            if let Some(t) = ranked::parse_node(&mut parser, text, node) {
                ranked::collect(&inline, &t, text, &range, &mut apps);
            }
        }
    }
    let spans = ranked::spans(apps, &range, true);
    let mut code = Vec::new();
    for (lang, node) in code_blocks(tree, text, &range) {
        let mut parser = Parser::new();
        if parser.set_language(&lang.grammar()).is_err() {
            continue;
        }
        if let Some(t) = ranked::parse_node(&mut parser, text, node) {
            let r = node.start_byte().max(range.start)..node.end_byte().min(range.end);
            let spans = crate::highlight::highlight_tree(lang, &t, text, r.clone());
            code.extend(overlay(spans, fence_overrides(lang, &t, text, &r)));
        }
    }
    overlay(spans, code)
}

/// The leaf at `pos`, as Emacs's `treesit-node-at` finds it: down through
/// the first child that ends past `pos`; or if that is a leaf after
/// `pos`, a node ending at `pos` if there is one; past all the text, the
/// last leaf. On the empty line after a heading, it finds the heading.
pub fn node_at(root: Node<'_>, pos: usize) -> Node<'_> {
    let descend = |p: usize| {
        let mut node = root;
        while let Some(next) = node.first_child_for_byte(p) {
            node = next;
        }
        node
    };
    let node = descend(pos);
    if node.id() == root.id() {
        let mut node = root;
        while let Some(last) = node
            .child_count()
            .checked_sub(1)
            .and_then(|i| node.child(i as _))
        {
            node = last;
        }
        return node;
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

/// The emphasis, strong emphasis, strikethrough or code span around `pos`,
/// the outermost of those nested there, in the inline text of a Markdown
/// buffer whose block tree is `tree`: its range and kind.
pub fn emphasis_at(tree: &Tree, text: &Text, pos: usize) -> Option<(Range<usize>, &'static str)> {
    const KINDS: [&str; 4] = ["emphasis", "strong_emphasis", "strikethrough", "code_span"];
    let inline = inline_nodes(tree, &(pos.saturating_sub(1)..pos + 1))
        .into_iter()
        .find(|n| n.start_byte() <= pos && pos <= n.end_byte())?;
    let mut parser = Parser::new();
    parser.set_language(&inline_language()).ok()?;
    let t = ranked::parse_node(&mut parser, text, inline)?;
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
/// the mode's own rules (`diff`, `sql`, `makefile`), or not at all.
pub fn fence_lang(tag: &str) -> Option<crate::Lang> {
    use crate::Lang::*;
    Some(match tag.to_ascii_lowercase().as_str() {
        "bash" | "sh" | "shell" => Bash,
        "c" => C,
        "dockerfile" => Dockerfile,
        "go" | "golang" => Go,
        "gomod" | "go-mod" => GoMod,
        "javascript" | "js" => JavaScript,
        "json" => Json,
        "python" | "py" => Python,
        "rust" | "rs" => Rust,
        "toml" => Toml,
        "tsx" => Tsx,
        "typescript" | "ts" => TypeScript,
        "yaml" | "yml" => Yaml,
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
    let mut captures = cursor.captures(q, tree.root_node(), source);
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
            let mut c = n.walk();
            let children: Vec<Node> = n.children(&mut c).collect();
            let lang = children
                .iter()
                .find(|c| c.kind() == "info_string")
                .and_then(|i| {
                    (0..i.child_count())
                        .filter_map(|k| i.child(k as _))
                        .find(|c| c.kind() == "language")
                })
                .and_then(|l| fence_lang(&text.slice_string(l.byte_range())));
            let content = children.iter().find(|c| c.kind() == "code_fence_content");
            if let (Some(lang), Some(&content)) = (lang, content) {
                out.push((lang, content));
            }
            continue;
        }
        let mut c = n.walk();
        let children: Vec<Node> = n.children(&mut c).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

/// `base`'s spans with `top`'s over them: where a span of `top` is, its
/// face replaces `base`'s. Both are sorted and don't overlap.
fn overlay(base: Vec<Span>, top: Vec<Span>) -> Vec<Span> {
    if top.is_empty() {
        return base;
    }
    let mut out = Vec::with_capacity(base.len() + top.len());
    let mut ti = 0;
    for b in base {
        let mut start = b.range.start;
        while start < b.range.end {
            while ti < top.len() && top[ti].range.end <= start {
                ti += 1;
            }
            let Some(t) = top.get(ti).filter(|t| t.range.start < b.range.end) else {
                out.push(Span {
                    range: start..b.range.end,
                    ..b.clone()
                });
                break;
            };
            if t.range.start > start {
                out.push(Span {
                    range: start..t.range.start,
                    ..b.clone()
                });
            }
            start = t.range.end.max(start);
        }
    }
    out.extend(top);
    out.sort_by_key(|s| s.range.start);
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

    #[test]
    fn fence_tags_name_languages_ignoring_case() {
        assert_eq!(fence_lang("rust"), Some(Lang::Rust));
        assert_eq!(fence_lang("RS"), Some(Lang::Rust));
        assert_eq!(fence_lang("Python"), Some(Lang::Python));
        assert_eq!(fence_lang("yml"), Some(Lang::Yaml));
        assert_eq!(fence_lang("sh"), Some(Lang::Bash));
        // Emacs fontifies these with a mode's own rules, or not at all.
        for tag in ["sql", "diff", "makefile", "proto", "text", ""] {
            assert_eq!(fence_lang(tag), None, "{tag}");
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
