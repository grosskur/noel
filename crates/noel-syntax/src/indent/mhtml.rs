//! Multi-language HTML (`mhtml-ts-mode`) indentation: HTML outside embedded
//! blocks, CSS inside `<style>`, and JavaScript inside `<script>`.
//!
//! Top-level statements inside `<script>` (`program`) and `<style>`
//! (`stylesheet`) indent relative to their opening tag according to
//! `mhtml-ts-mode-tag-relative-indent` and `mhtml-ts-js-css-indent-offset`.
//! Below the top level, a `<style>`'s lines are indented as a CSS
//! buffer's are and a `<script>`'s as a JavaScript buffer's, by those
//! languages' `indent-offset`s, as Emacs's mode uses css-ts-mode's and
//! js-ts-mode's rules with `css-indent-offset` and `js-indent-level`. So
//! where noel's JavaScript has the formatters' shape and not js-ts-mode's
//! (design §15.5), a `<script>` has it too.

use tree_sitter::{Node, Tree};

use super::{Cx, Indentation, TagRelativeIndent, css, html, js};
use crate::Lang;
use crate::mhtml::{MhtmlTrees, parse_embedded, to_the_end};

/// The indentation of `cx`'s line. `embedded` has the buffer's embedded
/// trees; without them the embedded code is parsed for this one line,
/// which is for a caller with a line or two to indent, not a region.
pub(crate) fn indent(tree: &Tree, cx: &Cx, embedded: Option<&MhtmlTrees>) -> Indentation {
    let Some((kind, elem)) = embedded_element_at(cx.root, cx.bol) else {
        return html::indent(cx);
    };

    let top_col = match cx.opts.tag_relative_indent {
        TagRelativeIndent::True => cx.column(elem.start_byte()) + cx.opts.mhtml_js_css_offset,
        TagRelativeIndent::Nil => cx.column(elem.start_byte()),
        TagRelativeIndent::Ignore => 0,
    };

    let parsed;
    let embedded = match embedded {
        Some(m) => m,
        None => match parse_embedded(tree, cx.text.rope(), None, &mut to_the_end) {
            Some(m) => {
                parsed = m;
                &parsed
            }
            None => return html::indent(cx),
        },
    };
    let (lang, sub_tree, offset) = match kind {
        EmbeddedKind::Css => (Lang::Css, &embedded.css, cx.opts.css_offset),
        EmbeddedKind::Js => (Lang::JavaScript, &embedded.js, cx.opts.js_offset),
    };
    let Some(sub_tree) = sub_tree else {
        return html::indent(cx);
    };
    let mut opts = cx.opts;
    opts.offset = offset;
    let mut sub = Cx::new(lang, sub_tree, cx.text, cx.line, opts);
    sub.batch = cx.batch;
    match kind {
        EmbeddedKind::Css => css::indent_in_mhtml(&sub, top_col),
        EmbeddedKind::Js => js::indent_in_mhtml(&sub, top_col),
    }
}

#[derive(Clone, Copy)]
enum EmbeddedKind {
    Css,
    Js,
}

/// If `pos` is strictly inside a `<script>` or `<style>` `raw_text` child
/// (with a `start_tag` containing a `tag_name`), returns the embedded
/// language kind and the enclosing element node.
fn embedded_element_at<'a>(root: Node<'a>, pos: usize) -> Option<(EmbeddedKind, Node<'a>)> {
    let mut node = root.descendant_for_byte_range(pos, pos)?;
    loop {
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
