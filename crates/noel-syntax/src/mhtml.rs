//! Embedded trees in HTML, PHP, ERB, Vue and Svelte. Script and style
//! parsers share the page's byte offsets, as in Emacs's mhtml-ts-mode.

use std::ops::{ControlFlow, Range};

use noel_text::{Rope, Text};
use tree_sitter::{InputEdit, ParseOptions, ParseState, Parser, Tree};

use crate::highlight::{Span, overlay};
use crate::parse::{SyntaxState, parse_rope};
use crate::queries::{highlight_query, mhtml_css_query, mhtml_js_query, mhtml_jsdoc_query};
use crate::{Lang, ranked};

/// The embedded language at a position in an `mhtml-ts-mode` buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MhtmlLang {
    Html,
    JavaScript,
    Css,
    JsDoc,
}

impl MhtmlLang {
    /// The language whose mode's commands work here: a JSDoc comment is
    /// JavaScript's to comment, fill and indent.
    pub fn lang(self) -> crate::Lang {
        match self {
            MhtmlLang::Html => crate::Lang::Html,
            MhtmlLang::JavaScript | MhtmlLang::JsDoc => crate::Lang::JavaScript,
            MhtmlLang::Css => crate::Lang::Css,
        }
    }
}

/// One embedded syntax tree for each language in a page. Every parser
/// uses byte offsets in the original document, even across template tags.
#[derive(Clone, Debug, Default)]
pub struct MhtmlTrees {
    /// PHP's and ERB's HTML regions. In MHTML the primary tree is already HTML.
    pub html: Option<Tree>,
    pub html_ranges: Vec<Range<usize>>,
    pub ruby: Option<Tree>,
    pub ruby_ranges: Vec<Range<usize>>,
    /// HEEx blocks split across <% ... %> directives share a parser.
    pub(crate) elixir: Option<Tree>,
    pub ts: Option<Tree>,
    pub ts_ranges: Vec<Range<usize>>,
    pub js: Option<Tree>,
    pub css: Option<Tree>,
    pub scss: Option<Tree>,
    /// The `raw_text` of each `<script>`, in order.
    pub js_ranges: Vec<Range<usize>>,
    /// The `raw_text` of each `<style>`, in order.
    pub css_ranges: Vec<Range<usize>>,
    /// The `raw_text` of each `<style lang="scss">`, in order.
    pub scss_ranges: Vec<Range<usize>>,
    /// An embedded parser's temporary restriction after counting
    /// sentences inside a script or style, until the next edit.
    pub(crate) narrowed: Option<(Range<usize>, Tree)>,
    /// A syntax scan can leave properties on the unchanged prefix
    /// of a raw-text block, even if its closing tag is later removed.
    pub(crate) scanned: Option<(Range<usize>, Lang)>,
    /// What the edits since the trees were parsed cover, where the next
    /// parse looks for the elements again.
    dirty: Option<Range<usize>>,
}

/// Component grammars leave expressions as raw text. Vue also evaluates
/// directive values, but a plain quoted attribute is just text.
pub(crate) fn is_expression(lang: Lang, n: tree_sitter::Node) -> bool {
    match (lang, n.kind()) {
        (Lang::Svelte, "svelte_raw_text")
        | (Lang::Vue, "dynamic_directive_inner_value")
        | (Lang::Astro, "attribute_js_expr" | "permissible_text") => true,
        (Lang::Vue, "raw_text") => n.parent().is_some_and(|p| p.kind() == "interpolation"),
        (Lang::Vue, "attribute_value") => n
            .parent()
            .and_then(|p| {
                if p.kind() == "quoted_attribute_value" {
                    p.parent()
                } else {
                    Some(p)
                }
            })
            .is_some_and(|p| p.kind() == "directive_attribute"),
        _ => false,
    }
}

/// The expression at point. HEEx parses JavaScript braces as expressions
/// too, so check the page's script and style ranges first.
pub(crate) fn expression_at<'t>(
    host: Lang,
    tree: &'t Tree,
    page: Option<&MhtmlTrees>,
    pos: usize,
) -> Option<(Lang, tree_sitter::Node<'t>)> {
    if !matches!(host, Lang::Heex | Lang::Vue | Lang::Svelte | Lang::Astro)
        || page.is_some_and(|m| m.embedded_at(pos).is_some())
    {
        return None;
    }
    let root = tree.root_node();
    let leaf = root.descendant_for_byte_range(pos, pos)?;
    for node in crate::up::chain(root, leaf) {
        if !node.byte_range().contains(&pos) {
            continue;
        }
        if host == Lang::Heex
            && matches!(
                node.kind(),
                "expression_value" | "partial_expression_value" | "ending_expression_value"
            )
        {
            return Some((Lang::Elixir, node));
        }
        if is_expression(host, node) {
            let expr_lang = if host == Lang::Astro {
                Lang::TypeScript
            } else {
                page.map_or(Lang::JavaScript, MhtmlTrees::script_lang)
            };
            return Some((expr_lang, node));
        }
    }
    None
}

impl MhtmlTrees {
    pub(crate) fn script_lang(&self) -> Lang {
        if self.ts.is_some() {
            Lang::TypeScript
        } else {
            Lang::JavaScript
        }
    }

    /// Moves the trees and the ranges along with an edit of the text, as
    /// `Tree::edit` does the HTML tree, so that their positions stay
    /// right until the next parse.
    pub(crate) fn edit(&mut self, e: &InputEdit) {
        self.narrowed = None;
        if let Some((r, _)) = &mut self.scanned {
            r.end = r.end.min(e.start_byte);
            if r.start >= r.end {
                self.scanned = None;
            }
        }
        if let Some(tree) = &mut self.elixir {
            tree.edit(e);
        }
        for (tree, ranges) in [
            (&mut self.html, &mut self.html_ranges),
            (&mut self.ruby, &mut self.ruby_ranges),
            (&mut self.ts, &mut self.ts_ranges),
            (&mut self.js, &mut self.js_ranges),
            (&mut self.css, &mut self.css_ranges),
            (&mut self.scss, &mut self.scss_ranges),
        ] {
            if let Some(tree) = tree {
                tree.edit(e);
                *ranges = byte_ranges(&tree.included_ranges());
            }
        }
        let moved = |p: usize| {
            if p >= e.old_end_byte {
                p - e.old_end_byte + e.new_end_byte
            } else {
                p.min(e.start_byte)
            }
        };
        self.dirty = Some(match &self.dirty {
            Some(d) => moved(d.start).min(e.start_byte)..moved(d.end).max(e.new_end_byte),
            None => e.start_byte..e.new_end_byte,
        });
    }

    /// The most specific embedded tree covering this byte. PHP and ERB tags
    /// interrupt HTML, even inside a script, style or quoted attribute.
    pub fn embedded_at(&self, pos: usize) -> Option<(Lang, &Tree)> {
        if in_ranges(&self.ruby_ranges, pos) {
            return Some((Lang::Ruby, self.ruby.as_ref()?));
        }
        if in_ranges(&self.ts_ranges, pos) {
            return Some((Lang::TypeScript, self.ts.as_ref()?));
        }
        if in_ranges(&self.scss_ranges, pos) {
            return Some((Lang::Scss, self.scss.as_ref()?));
        }
        if let Some(r) = self.block_range_at(pos) {
            return Some(match r.0 {
                MhtmlLang::Css => (Lang::Css, self.css.as_ref()?),
                _ => (Lang::JavaScript, self.js.as_ref()?),
            });
        }
        if in_ranges(&self.html_ranges, pos) {
            return Some((Lang::Html, self.html.as_ref()?));
        }
        None
    }

    /// The language at `pos`, as Emacs's `treesit-language-at` reports it.
    pub fn language_at(&self, text: &Text, pos: usize) -> MhtmlLang {
        if in_ranges(&self.css_ranges, pos) {
            return MhtmlLang::Css;
        }
        if in_ranges(&self.js_ranges, pos) {
            if let Some(js) = &self.js
                && in_jsdoc(js, text, pos)
            {
                return MhtmlLang::JsDoc;
            }
            return MhtmlLang::JavaScript;
        }
        MhtmlLang::Html
    }

    /// The language at `pos` for editing operations (treating JSDoc as
    /// JavaScript, since comments/filling/indentation inside a JSDoc
    /// comment belong to JavaScript).
    pub fn edit_lang_at(&self, pos: usize) -> MhtmlLang {
        if in_ranges(&self.css_ranges, pos) {
            MhtmlLang::Css
        } else if in_ranges(&self.js_ranges, pos) {
            MhtmlLang::JavaScript
        } else {
            MhtmlLang::Html
        }
    }

    /// The byte range of the `<script>` or `<style>` `raw_text` block
    /// containing `pos`, if any.
    pub fn block_range_at(&self, pos: usize) -> Option<(MhtmlLang, Range<usize>)> {
        if let Some(r) = find_range(&self.css_ranges, pos) {
            return Some((MhtmlLang::Css, r));
        }
        if let Some(r) = find_range(&self.js_ranges, pos) {
            return Some((MhtmlLang::JavaScript, r));
        }
        None
    }
}

fn in_ranges(ranges: &[Range<usize>], pos: usize) -> bool {
    find_range(ranges, pos).is_some()
}

fn find_range(ranges: &[Range<usize>], pos: usize) -> Option<Range<usize>> {
    let idx = ranges.partition_point(|r| r.end <= pos);
    ranges
        .get(idx)
        .filter(|r| r.start <= pos && pos < r.end)
        .cloned()
}

fn in_jsdoc(js_tree: &Tree, text: &Text, pos: usize) -> bool {
    let Some(mut n) = js_tree.root_node().descendant_for_byte_range(pos, pos) else {
        return false;
    };
    loop {
        if n.kind() == "comment" {
            let r = n.byte_range();
            return r.start <= pos
                && pos < r.end
                && r.len() >= 3
                && text.starts_with_at(r.start, "/**");
        }
        match n.parent() {
            Some(p) => n = p,
            None => return false,
        }
    }
}

fn byte_ranges(ranges: &[tree_sitter::Range]) -> Vec<Range<usize>> {
    ranges.iter().map(|r| r.start_byte..r.end_byte).collect()
}

/// Whether two ranges overlap or meet.
fn touch(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start <= b.end && b.start <= a.end
}

/// A parse's progress callback: `Break` stops it.
pub(crate) type Progress<'a> = &'a mut dyn FnMut(&ParseState) -> ControlFlow<()>;

/// A progress callback that lets a parse finish.
pub(crate) fn to_the_end(_: &ParseState) -> ControlFlow<()> {
    ControlFlow::Continue(())
}

/// Why an embedded parse has no tree to give.
enum Failed {
    /// The progress callback stopped it.
    Stopped,
    /// The parser wouldn't take the ranges: they overlap or are out of
    /// order.
    Ranges,
}

/// Parse a page, keeping the positions of the primary tree throughout.
/// PHP's `text` and ERB's `content` nodes are pieces of one HTML document.
pub(crate) fn parse_page(
    lang: Lang,
    tree: &Tree,
    rope: &Rope,
    old: Option<(&Tree, &MhtmlTrees)>,
    progress: Progress,
) -> Option<MhtmlTrees> {
    if lang == Lang::Mhtml {
        return parse_embedded(tree, rope, old, progress);
    }
    let old = old.map(|(_, m)| m);
    if matches!(lang, Lang::Vue | Lang::Svelte | Lang::Astro | Lang::Heex) {
        let found = if lang == Lang::Heex {
            heex_elements(tree, rope)
        } else {
            find_elements(tree, None, Some((lang, rope)))
        };
        let mut page = parse_both(&found.js, &found.css, rope, old, progress).ok()?;
        page.elixir = parse_ranges(
            Lang::Elixir,
            &found.directives,
            rope,
            old.and_then(|m| m.elixir.as_ref()),
            progress,
        )
        .ok()?;
        page.ts = parse_ranges(
            Lang::TypeScript,
            &found.ts,
            rope,
            old.and_then(|m| m.ts.as_ref()),
            progress,
        )
        .ok()?;
        page.ts_ranges = byte_ranges(&found.ts);
        page.scss = parse_ranges(
            Lang::Scss,
            &found.scss,
            rope,
            old.and_then(|m| m.scss.as_ref()),
            progress,
        )
        .ok()?;
        page.scss_ranges = byte_ranges(&found.scss);
        return Some(page);
    }
    let mut ruby = Vec::new();
    let mut ranges = Vec::new();
    let mut cursor = tree.walk();
    loop {
        let n = cursor.node();
        // php-ts-mode injects only top-level text and interpolations.
        // In particular, a bare text child of an ERROR does not start
        // an HTML element around subsequent PHP blocks.
        let markup = match (lang, n.kind()) {
            (Lang::Php, "text") => n
                .parent()
                .is_some_and(|p| matches!(p.kind(), "program" | "text_interpolation")),
            (Lang::Erb, "content") => true,
            _ => false,
        };
        if markup && n.start_byte() < n.end_byte() {
            ranges.push(n.range());
        } else if lang == Lang::Erb && n.kind() == "code" && n.start_byte() < n.end_byte() {
            ruby.push(n.range());
        } else if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                let mut page = parse_markup(&ranges, rope, old, progress)?;
                page.ruby = parse_ranges(
                    Lang::Ruby,
                    &ruby,
                    rope,
                    old.and_then(|m| m.ruby.as_ref()),
                    progress,
                )
                .ok()?;
                page.ruby_ranges = byte_ranges(&ruby);
                return Some(page);
            }
        }
    }
}

fn parse_markup(
    ranges: &[tree_sitter::Range],
    rope: &Rope,
    old: Option<&MhtmlTrees>,
    progress: Progress,
) -> Option<MhtmlTrees> {
    if ranges.is_empty() {
        return Some(MhtmlTrees::default());
    }
    let html = parse_ranges(
        Lang::Html,
        ranges,
        rope,
        old.and_then(|m| m.html.as_ref()),
        progress,
    )
    .ok()??;
    let found = find_elements(&html, None, None);
    // A single raw_text node can span several PHP tags. Intersect its
    // range with the HTML parser's ranges before parsing CSS or JS.
    let inside = |blocks: Vec<tree_sitter::Range>| {
        let mut out = Vec::new();
        for block in blocks {
            let start = ranges.partition_point(|r| r.end_byte <= block.start_byte);
            for r in &ranges[start..] {
                if r.start_byte >= block.end_byte {
                    break;
                }
                out.push(tree_sitter::Range {
                    start_byte: r.start_byte.max(block.start_byte),
                    end_byte: r.end_byte.min(block.end_byte),
                    start_point: r.start_point.max(block.start_point),
                    end_point: r.end_point.min(block.end_point),
                });
            }
        }
        out
    };
    let mut page = parse_both(&inside(found.js), &inside(found.css), rope, old, progress).ok()?;
    page.html = Some(html);
    page.html_ranges = byte_ranges(ranges);
    Some(page)
}

/// The embedded trees for `html`, a parse of `rope`, or `None` if
/// `progress` stops a parse.
///
/// `old` has the tree `html` was parsed from and that tree's embedded
/// ones, all edited to match `rope`. With it, only what changed is done
/// again: the elements are looked for where `html` differs from the old
/// tree and where the text was edited, and their text is parsed
/// incrementally. So a key typed into a page with a long script costs
/// about what it does in a JavaScript file.
pub(crate) fn parse_embedded(
    html: &Tree,
    rope: &Rope,
    old: Option<(&Tree, &MhtmlTrees)>,
    progress: Progress,
) -> Option<MhtmlTrees> {
    if let Some((old_html, old)) = old {
        let mut zone = byte_ranges(&old_html.changed_ranges(html).collect::<Vec<_>>());
        zone.extend(old.dirty.clone());
        let found = find_elements(html, Some(&zone), None);
        // The ranges away from the changes are as they were.
        let with_kept = |mut new: Vec<tree_sitter::Range>, tree: &Option<Tree>| {
            let was = tree.as_ref().map(Tree::included_ranges).unwrap_or_default();
            new.extend(was.into_iter().filter(|r| {
                let r = r.start_byte..r.end_byte;
                !zone.iter().chain(&found.elements).any(|z| touch(z, &r))
            }));
            new.sort_by_key(|r| r.start_byte);
            new
        };
        let js = with_kept(found.js, &old.js);
        let css = with_kept(found.css, &old.css);
        match parse_both(&js, &css, rope, Some(old), progress) {
            Ok(mut trees) => {
                trees.scanned = old.scanned.clone();
                return Some(trees);
            }
            Err(Failed::Stopped) => return None,
            // An element was missed: look for them all.
            Err(Failed::Ranges) => {}
        }
    }
    let found = find_elements(html, None, None);
    parse_both(&found.js, &found.css, rope, None, progress).ok()
}

fn parse_both(
    js: &[tree_sitter::Range],
    css: &[tree_sitter::Range],
    rope: &Rope,
    old: Option<&MhtmlTrees>,
    progress: Progress,
) -> Result<MhtmlTrees, Failed> {
    let (old_js, old_css) = (
        old.and_then(|o| o.js.as_ref()),
        old.and_then(|o| o.css.as_ref()),
    );
    Ok(MhtmlTrees {
        js: parse_ranges(crate::Lang::JavaScript, js, rope, old_js, progress)?,
        css: parse_ranges(crate::Lang::Css, css, rope, old_css, progress)?,
        js_ranges: byte_ranges(js),
        css_ranges: byte_ranges(css),
        ..MhtmlTrees::default()
    })
}

/// Inspect only the lang attribute of a start tag. A string like
/// `data-name='lang="ts"'` elsewhere in a start tag does not match.
fn tag_lang_attr(tag: tree_sitter::Node, rope: &Rope) -> Option<String> {
    let mut cursor = tag.walk();
    tag.named_children(&mut cursor).find_map(|a| {
        if a.kind() != "attribute" {
            return None;
        }
        let (Some(name), Some(value)) = (a.named_child(0), a.named_child(1)) else {
            return None;
        };
        let value = value.named_child(0).unwrap_or(value);
        if name.byte_range().len() == 4
            && rope.slice(name.byte_range()) == "lang"
            && value.byte_range().len() <= 16
        {
            Some(rope.slice(value.byte_range()).to_string())
        } else {
            None
        }
    })
}

fn typescript_tag(tag: tree_sitter::Node, rope: &Rope) -> bool {
    matches!(
        tag_lang_attr(tag, rope).as_deref(),
        Some("ts" | "typescript")
    )
}

fn scss_tag(tag: tree_sitter::Node, rope: &Rope) -> bool {
    matches!(tag_lang_attr(tag, rope).as_deref(), Some("scss"))
}

/// The `<script>`, `<style>`, and Astro frontmatter blocks of a tree, or of a part of it.
#[derive(Default)]
struct Found {
    directives: Vec<tree_sitter::Range>,
    /// The `raw_text` of each `<script>`, in order.
    js: Vec<tree_sitter::Range>,
    ts: Vec<tree_sitter::Range>,
    /// The `raw_text` of each `<style>`, in order.
    css: Vec<tree_sitter::Range>,
    /// The `raw_text` of each `<style lang="scss">`, in order.
    scss: Vec<tree_sitter::Range>,
    /// The elements themselves, with or without text.
    elements: Vec<Range<usize>>,
}

/// HEEx exposes tags and expressions instead of raw_text. Use the whole
/// body between a matching pair of tags, including any nested braces.
fn heex_elements(tree: &Tree, rope: &Rope) -> Found {
    let mut found = Found::default();
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        let mut descend = true;
        if matches!(
            node.kind(),
            "partial_expression_value" | "ending_expression_value"
        ) && node.start_byte() < node.end_byte()
            && node.parent().is_some_and(|p| p.kind() == "directive")
        {
            found.directives.push(node.range());
            descend = false;
        }
        if node.kind() == "tag"
            && let Some(open) = node.named_child(0)
            && open.kind() == "start_tag"
            && let Some(name) = open.named_child(0)
            && name.kind() == "tag_name"
            && let Some(close) = node.named_child(node.named_child_count().saturating_sub(1) as u32)
            && close.kind() == "end_tag"
            && open.end_byte() < close.start_byte()
        {
            let tag = rope.slice(name.byte_range());
            let body = tree_sitter::Range {
                start_byte: open.end_byte(),
                start_point: open.end_position(),
                end_byte: close.start_byte(),
                end_point: close.start_position(),
            };
            if tag == "script" {
                if typescript_tag(open, rope) {
                    found.ts.push(body);
                } else {
                    found.js.push(body);
                }
                descend = false;
            } else if tag == "style" {
                if scss_tag(open, rope) {
                    found.scss.push(body);
                } else {
                    found.css.push(body);
                }
                descend = false;
            }
        }
        if descend && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return found;
            }
        }
    }
}

/// A command operating on a temporary tree has no cached page.
pub(crate) fn heex_directives(tree: &Tree, rope: &Rope) -> Option<Tree> {
    let found = heex_elements(tree, rope);
    parse_ranges(Lang::Elixir, &found.directives, rope, None, &mut to_the_end).ok()?
}

/// The `<script>`, `<style>`, and Astro frontmatter blocks of `html`: all
/// of them, or those that overlap or meet a range of `zone`. An element
/// counts if its start tag has a name and it has text (`mhtml-ts-mode`'s
/// range rules).
fn find_elements(
    html: &Tree,
    zone: Option<&[Range<usize>]>,
    component: Option<(Lang, &Rope)>,
) -> Found {
    let mut found = Found::default();
    // Nothing before `lo` or after `hi` is looked at.
    let (lo, hi) = match zone {
        None => (0, usize::MAX),
        Some([]) => return found,
        Some(z) => (
            z.iter().map(|r| r.start).min().unwrap_or(0),
            z.iter().map(|r| r.end).max().unwrap_or(0),
        ),
    };
    let wanted = |r: &Range<usize>| zone.is_none_or(|z| z.iter().any(|z| touch(z, r)));
    let mut c = html.walk();
    loop {
        let n = c.node();
        let mut down = false;
        if wanted(&n.byte_range()) {
            match n.kind() {
                "frontmatter" if matches!(component, Some((Lang::Astro, _))) => {
                    found.elements.push(n.byte_range());
                    let mut cc = n.walk();
                    for child in n.children(&mut cc) {
                        if child.kind() == "frontmatter_js_block"
                            && child.start_byte() < child.end_byte()
                        {
                            found.ts.push(child.range());
                        }
                    }
                }
                "script_element" | "style_element" => {
                    found.elements.push(n.byte_range());
                    let mut named = false;
                    let mut typed = matches!(component, Some((Lang::Astro, _)));
                    let mut is_scss = false;
                    let mut raw = None;
                    let mut cc = n.walk();
                    for child in n.children(&mut cc) {
                        if child.kind() == "start_tag" {
                            let mut sc = child.walk();
                            named |= child.children(&mut sc).any(|k| k.kind() == "tag_name");
                            if let Some((host, rope)) = component {
                                if host == Lang::Astro {
                                    // Astro `<script>` supports TypeScript by default unless
                                    // explicitly marked `lang="js"`.
                                    typed = !matches!(
                                        tag_lang_attr(child, rope).as_deref(),
                                        Some("js" | "javascript")
                                    );
                                } else {
                                    typed = typescript_tag(child, rope);
                                }
                                is_scss = scss_tag(child, rope);
                            }
                        } else if child.kind() == "raw_text" {
                            raw = Some(child.range()).filter(|r| r.start_byte < r.end_byte);
                        }
                    }
                    if named && let Some(r) = raw {
                        if n.kind() == "style_element" {
                            if is_scss {
                                found.scss.push(r);
                            } else {
                                found.css.push(r);
                            }
                        } else if typed {
                            found.ts.push(r);
                        } else {
                            found.js.push(r);
                        }
                    }
                }
                // What has no element in it.
                "start_tag" | "end_tag" | "self_closing_tag" | "erroneous_end_tag" | "doctype"
                | "comment" | "text" | "entity" | "raw_text" => {}
                _ => down = true,
            }
        }
        let went_down = down
            && if zone.is_some() {
                c.goto_first_child_for_byte(lo.saturating_sub(1)).is_some()
            } else {
                c.goto_first_child()
            };
        if went_down {
            continue;
        }
        // On to the next node: a sibling, or a parent's. The siblings
        // of a node past `hi` are all past it.
        loop {
            if c.node().start_byte() <= hi && c.goto_next_sibling() {
                break;
            }
            if !c.goto_parent() {
                return found;
            }
        }
    }
}

/// A parse of `ranges` of `rope` in `lang`, from `old` if there is one,
/// which was edited to match `rope`. No tree if there are no ranges.
fn parse_ranges(
    lang: crate::Lang,
    ranges: &[tree_sitter::Range],
    rope: &Rope,
    old: Option<&Tree>,
    progress: Progress,
) -> Result<Option<Tree>, Failed> {
    if ranges.is_empty() {
        return Ok(None);
    }
    #[cfg(test)]
    if old.is_none() {
        tests::FROM_NOTHING.with(|n| n.set(n.get() + 1));
    }
    let mut parser = Parser::new();
    parser
        .set_language(&lang.grammar())
        .expect("every grammar works with this tree-sitter");
    parser
        .set_included_ranges(ranges)
        .map_err(|_| Failed::Ranges)?;
    let mut progress = |state: &ParseState| progress(state);
    parse_rope(
        &mut parser,
        rope,
        old,
        Some(ParseOptions::new().progress_callback(&mut progress)),
    )
    .map(Some)
    .ok_or(Failed::Stopped)
}

/// Highlight `range` of an `mhtml-ts-mode` buffer.
pub(crate) fn highlight(state: &SyntaxState, text: &Text, range: Range<usize>) -> Vec<Span> {
    let Some(tree) = state.tree() else {
        return Vec::new();
    };
    page_spans(tree, state.mhtml_trees(), text, range)
}

pub(crate) fn page_spans(
    tree: &Tree,
    embedded: Option<&MhtmlTrees>,
    text: &Text,
    range: Range<usize>,
) -> Vec<Span> {
    let range = range.start.min(text.len())..range.end.min(text.len());
    if range.is_empty() {
        return Vec::new();
    }
    let html_q = highlight_query(crate::Lang::Html);
    let mut html_apps = Vec::new();
    ranked::collect(&html_q, tree, text, &range, &mut html_apps);
    let base = ranked::spans(html_apps, &range, false);
    // The state has them whenever it has a tree.
    let Some(embedded) = embedded else {
        return base;
    };

    overlay(base, embedded_spans(embedded, text, range))
}

pub(crate) fn embedded_spans(embedded: &MhtmlTrees, text: &Text, range: Range<usize>) -> Vec<Span> {
    let mut top = Vec::new();
    for (lang, tree, ranges) in [
        (Lang::TypeScript, &embedded.ts, &embedded.ts_ranges),
        (Lang::Scss, &embedded.scss, &embedded.scss_ranges),
        (Lang::Ruby, &embedded.ruby, &embedded.ruby_ranges),
    ] {
        if let Some(tree) = tree
            && overlaps_any(ranges, &range)
        {
            let spans = crate::highlight::highlight_tree(lang, tree, text, range.clone());
            top.extend(clip_to_ranges(spans, ranges));
        }
    }
    if let Some(css_tree) = &embedded.css
        && overlaps_any(&embedded.css_ranges, &range)
    {
        let css_q = mhtml_css_query();
        let mut apps = Vec::new();
        ranked::collect(&css_q, css_tree, text, &range, &mut apps);
        let css_spans = ranked::spans(apps, &range, false);
        top.extend(clip_to_ranges(css_spans, &embedded.css_ranges));
    }

    if let Some(js_tree) = &embedded.js
        && overlaps_any(&embedded.js_ranges, &range)
    {
        let js_q = mhtml_js_query();
        let mut apps = Vec::new();
        ranked::collect(&js_q, js_tree, text, &range, &mut apps);
        collect_mhtml_jsdoc(js_tree, text, &range, &mut apps);
        let js_spans = ranked::spans(apps, &range, false);
        top.extend(clip_to_ranges(js_spans, &embedded.js_ranges));
    }

    top.sort_by_key(|s| s.range.start);
    top
}

fn overlaps_any(ranges: &[Range<usize>], range: &Range<usize>) -> bool {
    ranges
        .iter()
        .any(|r| r.end > range.start && r.start < range.end)
}

/// Intersect `spans` with sorted, disjoint `allowed` byte ranges so parse
/// errors in a multi-range embedded tree cannot spill into host HTML.
pub(crate) fn clip_to_ranges(spans: Vec<Span>, allowed: &[Range<usize>]) -> Vec<Span> {
    let mut out = Vec::with_capacity(spans.len());
    for sp in spans {
        let first = allowed.partition_point(|r| r.end <= sp.range.start);
        for r in &allowed[first..] {
            if r.start >= sp.range.end {
                break;
            }
            let s = sp.range.start.max(r.start);
            let e = sp.range.end.min(r.end);
            if s < e {
                out.push(Span {
                    range: s..e,
                    face: sp.face,
                    under: sp.under.clone(),
                });
            }
        }
    }
    out
}

/// JSDoc comments in `mhtml-ts-mode`'s embedded JavaScript (`/** ... */`).
fn collect_mhtml_jsdoc(
    js_tree: &Tree,
    text: &Text,
    range: &Range<usize>,
    out: &mut Vec<ranked::Application>,
) {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_jsdoc::LANGUAGE.into())
        .is_err()
    {
        return;
    }
    let q = mhtml_jsdoc_query();
    let mut stack = vec![js_tree.root_node()];
    while let Some(n) = stack.pop() {
        let r = n.byte_range();
        if r.end <= range.start || r.start >= range.end {
            continue;
        }
        if n.kind() == "comment" {
            if r.len() >= 3
                && text.starts_with_at(r.start, "/**")
                && let Some(t) = ranked::parse_node(&mut parser, text, n)
            {
                ranked::collect(&q, &t, text, range, out);
            }
            continue;
        }
        let mut c = n.walk();
        stack.extend(n.children(&mut c));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Duration;

    use super::*;
    use crate::{IndentOptions, Lang, indent_line_in_region};

    thread_local! {
        /// How many embedded parses this thread has started with no old
        /// tree to go from.
        pub(super) static FROM_NOTHING: Cell<usize> = const { Cell::new(0) };
    }

    const PAGE: &str = include_str!("../../../tests/highlight/samples/app.html");
    const LONG: Duration = Duration::from_secs(30);

    fn state(text: &Text) -> SyntaxState {
        let mut state = SyntaxState::new(Lang::Mhtml);
        state.update(text, LONG);
        assert!(state.is_current());
        state
    }

    #[test]
    fn php_islands_interrupt_the_embedded_language_after_edits() {
        let mut text =
            Text::from_str("<p>é</p><script>let x = 1;</script><style>p { color: red; }</style>");
        let mut st = SyntaxState::new(Lang::Php);
        st.update(&text, LONG);
        let php = "<?= $value ?>";
        let start = "<p>é</p><script>let x = ".len();
        text.replace(start..start + 1, php).unwrap();
        st.update(&text, LONG);
        let page = st.mhtml_trees_for(&text).unwrap();
        assert_eq!(page.embedded_at(1).unwrap().0, Lang::Html);
        assert_eq!(page.embedded_at(start - 2).unwrap().0, Lang::JavaScript);
        assert!(page.embedded_at(start + 5).is_none());
        assert_eq!(
            page.embedded_at(start + php.len()).unwrap().0,
            Lang::JavaScript
        );
        assert_eq!(page.embedded_at(text.len() - 13).unwrap().0, Lang::Css);
        let faces = |state: &SyntaxState, t: &Text| crate::highlight(state, t, 0..t.len());
        let spans = faces(&st, &text);
        assert!(spans.iter().any(|s| s.range.contains(&(start + 6)) && s.face == "font-lock-variable-name-face"));
        let mut fresh = SyntaxState::new(Lang::Php);
        fresh.update(&text, LONG);
        assert_eq!(spans, faces(&fresh, &text));
        text.replace(start..start + php.len(), "true").unwrap();
        st.update(&text, LONG);
        assert_eq!(
            st.mhtml_trees_for(&text)
                .unwrap()
                .embedded_at(start)
                .unwrap()
                .0,
            Lang::JavaScript
        );
    }

    #[test]
    fn editing_script_attributes_switches_grammars() {
        for lang in [Lang::Vue, Lang::Svelte] {
            let src = "<!-- é -->\n<script data-test='lang=ts' lang=\"js\">const n = 42;</script>\n<style>p {color:red}</style>";
            let mut text = Text::from_str(src);
            let mut st = SyntaxState::new(lang);
            let at = src.find("js").unwrap();
            for (value, expected) in [
                ("js", Lang::JavaScript),
                ("ts", Lang::TypeScript),
                ("js", Lang::JavaScript),
            ] {
                text.replace(at..at + 2, value).unwrap();
                st.update(&text, LONG);
                let page = st.mhtml_trees_for(&text).unwrap();
                assert_eq!(
                    page.embedded_at(src.find("const").unwrap()).unwrap().0,
                    expected
                );
                assert_eq!(
                    page.embedded_at(src.find("color").unwrap()).unwrap().0,
                    Lang::Css
                );
                let mut fresh = SyntaxState::new(lang);
                fresh.update(&text, LONG);
                let faces = |s| crate::highlight(s, &text, 0..text.len());
                assert_eq!(faces(&st), faces(&fresh));
            }
        }
    }

    #[test]
    fn erb_directives_interrupt_html_and_scripts() {
        let src = "<main>é</main>\n<script>let n = 1;</script>";
        let mut text = Text::from_str(src);
        let mut st = SyntaxState::new(Lang::Erb);
        st.update(&text, LONG);
        let at = src.find('1').unwrap();
        let code = "<%= @n %>";
        text.replace(at..at + 1, code).unwrap();
        st.update(&text, LONG);
        let page = st.mhtml_trees_for(&text).unwrap();
        assert_eq!(page.embedded_at(1).unwrap().0, Lang::Html);
        assert!(page.embedded_at(at).is_none());
        assert_eq!(page.embedded_at(at + 4).unwrap().0, Lang::Ruby);
        assert_eq!(
            page.embedded_at(at + code.len()).unwrap().0,
            Lang::JavaScript
        );
        text.replace(at..at + code.len(), "1").unwrap();
        st.update(&text, LONG);
        let page = st.mhtml_trees_for(&text).unwrap();
        assert!(page.ruby.is_none());
        assert_eq!(page.embedded_at(at).unwrap().0, Lang::JavaScript);
    }

    /// A tiny deterministic PRNG.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }

    const SNIPPETS: &[&str] = &[
        "x",
        " ",
        "\n",
        "<",
        ">",
        "/",
        "{",
        "}",
        "(",
        ")",
        ";",
        "\"",
        "é",
        "<p>",
        "</p>",
        "<script>",
        "</script>",
        "<style>",
        "</style>",
        "<script src=\"a.js\">",
        "<!--",
        "-->",
        "<script>let a = 1;</script>",
        "<style>a { color: red; }</style>",
        "/* c */",
        "// c\n",
    ];

    /// The state's ranges are those of its HTML tree, and its embedded
    /// trees those of a parse of the ranges from nothing, whatever the
    /// edits were and however many came between two updates.
    #[test]
    fn incremental_embedded_parses_match_fresh_ones() {
        let mut text = Text::from_str(PAGE);
        let mut st = state(&text);
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut undo: Vec<(Range<usize>, String)> = Vec::new();
        let (mut compared, mut with_both) = (0, 0);
        for round in 0..600 {
            for _ in 0..1 + rng.below(3) {
                let rope = text.rope();
                let start = rope.floor_char_boundary(rng.below(text.len() + 1));
                let end = rope.floor_char_boundary((start + rng.below(12)).min(text.len()));
                let (end, new) = match rng.below(3) {
                    0 => (start, SNIPPETS[rng.below(SNIPPETS.len())]),
                    1 => (end, ""),
                    _ => (end, SNIPPETS[rng.below(SNIPPETS.len())]),
                };
                undo.push((start..start + new.len(), text.slice_string(start..end)));
                text.replace(start..end, new).unwrap();
            }
            st.update(&text, LONG);
            assert!(st.is_current());
            let m = st.mhtml_trees().unwrap();
            let all = find_elements(st.tree().unwrap(), None, None);
            assert_eq!(m.js_ranges, byte_ranges(&all.js), "round {round}");
            assert_eq!(m.css_ranges, byte_ranges(&all.css), "round {round}");
            assert!(m.dirty.is_none());
            for (lang, tree, ranges) in [
                (Lang::JavaScript, &m.js, &all.js),
                (Lang::Css, &m.css, &all.css),
            ] {
                let fresh = parse_ranges(lang, ranges, text.rope(), None, &mut to_the_end)
                    .ok()
                    .unwrap();
                assert_eq!(tree.is_some(), fresh.is_some(), "round {round}");
                // Error recovery may differ between an incremental and
                // a fresh parse.
                if let (Some(tree), Some(fresh)) = (tree, fresh)
                    && !fresh.root_node().has_error()
                {
                    assert_eq!(
                        tree.root_node().to_sexp(),
                        fresh.root_node().to_sexp(),
                        "round {round}"
                    );
                    assert_eq!(byte_ranges(&tree.included_ranges()), byte_ranges(ranges));
                    compared += 1;
                }
            }
            with_both += usize::from(m.js.is_some() && m.css.is_some());
            // Now and then, undo everything: the page is whole again.
            if rng.below(3) == 0 {
                while let Some((range, old)) = undo.pop() {
                    text.replace(range, &old).unwrap();
                }
            }
        }
        assert!(compared > 200, "only {compared} comparisons");
        assert!(
            with_both > 200,
            "only {with_both} rounds with both languages"
        );
    }

    /// A key typed anywhere parses the embedded code from its old trees,
    /// and a line is indented from the state's, with no parse at all.
    #[test]
    fn edits_and_indentation_parse_nothing_from_nothing() {
        let mut text = Text::from_str(PAGE);
        let mut st = state(&text);
        let before = FROM_NOTHING.with(Cell::get);
        for at in ["<main", "const", "margin", "</html>"] {
            let pos = text.slice_string(0..text.len()).find(at).unwrap();
            text.replace(pos..pos, " ").unwrap();
            st.update(&text, LONG);
            assert!(st.is_current());
        }
        let opts = IndentOptions::new(Lang::Mhtml, 8);
        for line in 0..text.line_count() {
            indent_line_in_region(
                Lang::Mhtml,
                st.tree().unwrap(),
                st.mhtml_trees(),
                &text,
                line,
                &opts,
                crate::Batch::Moved(&[]),
            );
        }
        assert_eq!(FROM_NOTHING.with(Cell::get), before);
    }

    /// The embedded parses are within the update's budget: one that
    /// can't finish in it goes to the worker, HTML and all, and until
    /// then the old trees go on, moved along with the edits.
    #[test]
    fn a_long_script_is_parsed_in_the_background() {
        let script = "function f(a, b) {\n  return a + b;\n}\n".repeat(20_000);
        let mut text = Text::from_str(&format!("<p>Hi.</p>\n<script>\n{script}</script>\n"));
        let mut st = SyntaxState::new(Lang::Mhtml);
        st.update(&text, Duration::ZERO);
        assert!(!st.is_current() && st.is_parsing());
        while !st.poll(&text) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(st.is_current());
        let was = st.mhtml_trees().unwrap().js_ranges.clone();
        // An edit before the script, with no time to parse in.
        text.replace(3..3, "Oh. ").unwrap();
        st.update(&text, Duration::ZERO);
        assert!(!st.is_current());
        let m = st.mhtml_trees_for(&text).unwrap();
        assert_eq!(m.js_ranges, vec![was[0].start + 4..was[0].end + 4]);
        assert_eq!(
            m.language_at(&text, was[0].start + 10),
            MhtmlLang::JavaScript
        );
        assert_eq!(m.language_at(&text, 5), MhtmlLang::Html);
    }
}
