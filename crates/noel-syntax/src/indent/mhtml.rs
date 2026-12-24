//! Multi-language HTML (`mhtml-ts-mode`) indentation: HTML outside embedded
//! blocks, CSS inside `<style>`, and JavaScript inside `<script>`.
//!
//! Top-level statements inside `<script>` (`program`) and `<style>`
//! (`stylesheet`) indent relative to their opening tag according to
//! `mhtml-ts-mode-tag-relative-indent` and `mhtml-ts-js-css-indent-offset`.
//! Below the top level, a `<style>`'s lines are indented as a CSS
//! buffer's are and a `<script>`'s as a JavaScript buffer's, by those
//! languages' `indent-offset`s, as Emacs's mode uses css-ts-mode's and
//! js-ts-mode's rules with `css-indent-offset` and `js-indent-level`.
//! Interactive indentation uses the embedded mode's anchors, including
//! the variable name for a continued JavaScript declaration.

use tree_sitter::{Node, Tree};

use super::{Cx, Indentation, TagRelativeIndent, css, html, js, scss};
use crate::Lang;
use crate::mhtml::{MhtmlTrees, parse_page, to_the_end};

/// The indentation of `cx`'s line. `embedded` has the buffer's embedded
/// trees; without them the embedded code is parsed for this one line,
/// which is for a caller with a line or two to indent, not a region.
pub(crate) fn indent(tree: &Tree, cx: &Cx, embedded: Option<&MhtmlTrees>) -> Indentation {
    let Some((kind, elem)) = embedded_element_at(cx.root, cx.bol) else {
        return html::indent(cx);
    };

    let interactive = cx.lang == Lang::Mhtml && cx.opts.major_mode;
    let anchor = if interactive {
        tag_column(cx, elem)
    } else {
        Some(cx.column(elem.start_byte()))
    };
    let top_col = match kind {
        EmbeddedKind::Frontmatter => 0,
        EmbeddedKind::Css | EmbeddedKind::Js => match cx.opts.tag_relative_indent {
            TagRelativeIndent::True => anchor.map_or_else(
                || cx.line_indent(cx.line),
                |col| col + cx.opts.mhtml_js_css_offset,
            ),
            TagRelativeIndent::Nil => anchor.unwrap_or_else(|| cx.line_indent(cx.line)),
            TagRelativeIndent::Ignore => 0,
        },
    };

    let parsed;
    let embedded = match embedded {
        Some(m) => m,
        None => match parse_page(cx.lang, tree, cx.text.rope(), None, &mut to_the_end) {
            Some(m) => {
                parsed = m;
                &parsed
            }
            None => return html::indent(cx),
        },
    };
    let (lang, sub_tree, offset) = match kind {
        EmbeddedKind::Frontmatter => (
            Lang::TypeScript,
            &embedded.ts,
            Lang::TypeScript.info().indent_offset,
        ),
        EmbeddedKind::Css if matches!(embedded.embedded_at(cx.bol), Some((Lang::Scss, _))) => {
            (Lang::Scss, &embedded.scss, Lang::Scss.info().indent_offset)
        }
        EmbeddedKind::Css => (Lang::Css, &embedded.css, cx.opts.css_offset),
        EmbeddedKind::Js if matches!(embedded.embedded_at(cx.bol), Some((Lang::TypeScript, _))) => {
            (
                Lang::TypeScript,
                &embedded.ts,
                Lang::TypeScript.info().indent_offset,
            )
        }
        EmbeddedKind::Js => (Lang::JavaScript, &embedded.js, cx.opts.js_offset),
    };
    let Some(sub_tree) = sub_tree else {
        return html::indent(cx);
    };
    let mut opts = cx.opts;
    opts.offset = offset;

    let mut sub = Cx::new(lang, sub_tree, cx.text, cx.line, opts);
    sub.batch = cx.batch;
    match (kind, lang) {
        (EmbeddedKind::Css, Lang::Scss) => scss::indent_in_mhtml(&sub, top_col),
        (EmbeddedKind::Css, _) => {
            // Without a complete opening tag the top-level rule
            // leaves both indentation and point alone.
            let top = (anchor.is_some()
                || matches!(cx.opts.tag_relative_indent, TagRelativeIndent::Ignore))
            .then_some(top_col);
            css::indent_in_mhtml(&sub, top, interactive)
        }
        (EmbeddedKind::Js | EmbeddedKind::Frontmatter, _) => {
            js::indent_in_mhtml(&sub, top_col, interactive)
        }
    }
}

/// Interactive indentation anchors at the nearest complete opening
/// tag on one line. With point in HTML on the same line (for example,
/// in the end tag) the line start itself is the anchor.
fn tag_column(cx: &Cx, elem: Node) -> Option<usize> {
    let raw = elem.child(1)?;
    if matches!(cx.batch, super::Batch::Moved(_))
        && cx.text.point() >= raw.end_byte()
        && cx.text.point() <= cx.text.line_end(cx.line)
    {
        return Some(0);
    }
    if cx.text.line_of(elem.start_byte()) == cx.text.line_of(raw.start_byte()) {
        return Some(cx.column(elem.start_byte()));
    }
    // A split tag has no anchor of its own.
    for line in (0..cx.text.line_of(elem.start_byte())).rev() {
        let start = cx.text.line_start(line);
        let s = cx.text.slice_string(start..cx.text.line_end(line));
        if let Some(i) = s.rfind('>')
            && let Some(at) = ["<script", "<style"]
                .into_iter()
                .filter_map(|name| s[..i].rfind(name))
                .max()
        {
            return Some(cx.column(start + at));
        }
    }
    None
}

#[derive(Clone, Copy)]
enum EmbeddedKind {
    Css,
    Js,
    Frontmatter,
}

/// If `pos` is strictly inside a `<script>` / `<style>` `raw_text` child
/// (with a `start_tag` containing a `tag_name`) or an Astro `frontmatter_js_block`,
/// returns the embedded language kind and the enclosing element node.
fn embedded_element_at<'a>(root: Node<'a>, pos: usize) -> Option<(EmbeddedKind, Node<'a>)> {
    let mut node = root.descendant_for_byte_range(pos, pos)?;
    loop {
        if node.kind() == "frontmatter_js_block" {
            let r = node.byte_range();
            if r.start <= pos && pos < r.end {
                let elem = node.parent()?;
                return (elem.kind() == "frontmatter").then_some((EmbeddedKind::Frontmatter, elem));
            }
            return None;
        }
        if node.kind() == "raw_text" {
            let r = node.byte_range();
            if r.start <= pos && pos < r.end {
                let elem = node.parent()?;
                let kind = match elem.kind() {
                    "script_element" => EmbeddedKind::Js,
                    "style_element" => EmbeddedKind::Css,
                    _ => return None,
                };
                let mut c = elem.walk();
                let has_tag = elem.children(&mut c).any(|ch| {
                    ch.kind() == "start_tag" && {
                        let mut sc = ch.walk();
                        ch.children(&mut sc).any(|k| k.kind() == "tag_name")
                    }
                });
                return has_tag.then_some((kind, elem));
            }
            return None;
        }
        node = node.parent()?;
    }
}

/// HTML and Ruby may be nested in either order. Both parsers can see
/// across the gaps between their ranges. The deeper indentation wins.
pub(crate) fn erb(tree: &Tree, cx: &Cx, page: Option<&MhtmlTrees>) -> Indentation {
    let parsed;
    let page = match page {
        Some(p) => p,
        None => {
            parsed = parse_page(Lang::Erb, tree, cx.text.rope(), None, &mut to_the_end);
            let Some(p) = &parsed else {
                return Indentation::Keep;
            };
            p
        }
    };
    let mut col = 0;
    if let Some(html) = &page.html {
        let mut sub = Cx::new(Lang::Mhtml, html, cx.text, cx.line, cx.opts);
        sub.batch = cx.batch;
        if let Indentation::Column(c) = indent(html, &sub, Some(page)) {
            col = c;
        }
    }
    if let Some(ruby) = &page.ruby {
        let mut sub = Cx::new(Lang::Ruby, ruby, cx.text, cx.line, cx.opts);
        sub.batch = cx.batch;
        // On a directive line, look at the keyword past the opening
        // delimiter. On a markup line the enclosing Ruby block spans
        // the gap between directives.
        let first_token = |pos| {
            let tag = cx.smallest_at(pos).parent()?;
            if !matches!(tag.kind(), "directive" | "output_directive") || tag.start_byte() != pos {
                return None;
            }
            let code = tag.named_child(0).filter(|n| n.kind() == "code")?;
            Some(super::skip_blanks(cx.text, code.start_byte()).min(code.end_byte()))
        };
        if let Some(start) = first_token(cx.bol) {
            sub.bol = start;
        }
        if cx.blank
            && let Some(prev) = cx.prev_nonblank_line()
            && let Some(start) = first_token(cx.first_nonblank(prev))
            && let Some(c) = super::scripts::after_opener(&sub, prev, start)
        {
            return Indentation::Column(col.max(c));
        }
        if let Indentation::Column(c) = super::scripts::indent(&sub) {
            col = col.max(c);
        }
    }
    Indentation::Column(col)
}

/// Template fragments have their own syntax. Keep the tag or expression
/// opener as the anchor when the embedded parser reaches its top level.
pub(super) fn template_indent(
    tree: &Tree,
    cx: &Cx,
    page: Option<&MhtmlTrees>,
) -> Option<Indentation> {
    let parsed;
    let page = match page {
        Some(p) => p,
        None => {
            parsed = parse_page(cx.lang, tree, cx.text.rope(), None, &mut to_the_end)?;
            &parsed
        }
    };
    if cx.lang == Lang::Heex
        && let Some((lang, body)) = page.embedded_at(cx.bol)
    {
        let ranges = match lang {
            Lang::Css => &page.css_ranges,
            Lang::Scss => &page.scss_ranges,
            Lang::TypeScript => &page.ts_ranges,
            _ => &page.js_ranges,
        };
        let range = ranges.get(ranges.partition_point(|r| r.end <= cx.bol))?;
        let top = cx.bol_column(range.start) + cx.opts.offset;
        let mut sub = Cx::new(lang, body, cx.text, cx.line, cx.opts);
        sub.batch = cx.batch;
        return Some(match lang {
            Lang::Css => css::indent_in_mhtml(&sub, Some(top), false),
            Lang::Scss => scss::indent_in_mhtml(&sub, top),
            _ => js::indent_in_mhtml(&sub, top, false),
        });
    }
    let (lang, node) = crate::mhtml::expression_at(cx.lang, tree, Some(page), cx.bol)?;
    if node.start_byte() >= cx.start {
        return None;
    }
    // An HEEx block directive shares an Elixir parse with its closing
    // directive. The code can reach the top level of that parse even
    // inside a nested tag. Only local expressions use the tag as a
    // minimum indentation below.
    if cx.lang == Lang::Heex
        && cx.opts.major_mode
        && matches!(
            node.kind(),
            "partial_expression_value" | "ending_expression_value"
        )
        && let Some(body) = &page.elixir
    {
        let mut sub = Cx::new(lang, body, cx.text, cx.line, cx.opts);
        sub.batch = cx.batch;
        return Some(super::scripts::heex_directive(&sub));
    }
    // In Astro, a `permissible_text` fragment after a nested element inside
    // `{...}` (e.g. the closing `)}`) starts with the newline after the element.
    // Let `html::indent` align lines whose own non-blank text begins here.
    if cx.lang == Lang::Astro
        && node.kind() == "permissible_text"
        && (super::skip_blanks(cx.text, node.start_byte()) >= cx.start
            || cx.starts_with(")}")
            || cx.starts_with("]}")
            || cx.starts_with("}"))
    {
        return None;
    }
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&lang.grammar()).ok()?;
    let body = crate::ranked::parse_node(&mut parser, cx.text, node)?;
    let mut sub = Cx::new(lang, &body, cx.text, cx.line, cx.opts);
    sub.batch = cx.batch;
    // The local parser supplies a minimum indentation only while
    // point is within its range, excluding the closing brace.
    let top = if cx.opts.major_mode && lang == Lang::Elixir && cx.text.point() == node.end_byte() {
        0
    } else {
        cx.bol_column(node.start_byte()) + cx.opts.offset
    };
    Some(if lang == Lang::Elixir {
        match super::scripts::indent(&sub) {
            Indentation::Column(c) => Indentation::Column(c.max(top)),
            i => i,
        }
    } else {
        js::indent_in_mhtml(&sub, top, false)
    })
}
