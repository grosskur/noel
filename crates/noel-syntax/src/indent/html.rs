//! HTML indentation, as Emacs's `html-ts-mode` indents it.
//!
//! Closing tag delimiters (`/>`, `>`) and `end_tag` align with their parent's
//! line; lines inside a multi-line `comment` follow `prev-adaptive-prefix`;
//! children of elements (`element`, `script_element`, `style_element`) and
//! multi-line opening tags (`start_tag`, `self_closing_tag`) indent one level
//! (`html-ts-indent-offset`, 2) past their parent's line. Lines not matched
//! by any rule keep their existing indentation.

use super::java::prev_adaptive_prefix;
use super::rules::Site;
use super::{Cx, Indentation};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    let site = Site::new(cx, &[]);
    match column(&site, cx) {
        Some(col) => Indentation::Column(col),
        None => Indentation::Keep,
    }
}

fn column(s: &Site, cx: &Cx) -> Option<usize> {
    let parent = s.parent;
    let pkind = parent.kind();

    // Before the matching end tag is typed there is no enclosing
    // element or Svelte statement yet. The start tag is already there.
    if cx.blank
        && matches!(
            cx.lang,
            crate::Lang::Vue | crate::Lang::Svelte | crate::Lang::Astro
        )
        && let Some(last) = super::generic::last_token_before(cx, cx.root, cx.start)
        && let Some(open) = last.parent()
        && (open.kind() == "start_tag" || open.kind().ends_with("_start"))
    {
        return Some(cx.bol_column(open.start_byte()) + cx.opts.offset);
    }
    if matches!(
        cx.lang,
        crate::Lang::Vue | crate::Lang::Svelte | crate::Lang::Astro
    ) && pkind == "document"
        && !cx.blank
    {
        return Some(0);
    }
    if cx.lang == crate::Lang::Astro {
        if pkind == "frontmatter" {
            return Some(0);
        }
        let interp = if matches!(pkind, "html_interpolation" | "attribute_interpolation") {
            Some(parent)
        } else if pkind == "permissible_text"
            && parent
                .parent()
                .is_some_and(|p| p.kind() == "html_interpolation")
        {
            parent.parent()
        } else {
            None
        };
        if let Some(interp) = interp {
            let col = cx.bol_column(interp.start_byte());
            return Some(
                if s.node.is_some_and(|n| n.kind() == "}")
                    || cx.starts_with("}")
                    || cx.starts_with(")}")
                    || cx.starts_with("]}")
                {
                    col
                } else {
                    col + cx.opts.offset
                },
            );
        }
    }
    if cx.lang == crate::Lang::Svelte
        && (pkind.ends_with("_statement") || pkind.ends_with("_block"))
    {
        let col = cx.bol_column(parent.start_byte());
        return Some(if cx.starts_with("{/") || cx.starts_with("{:") {
            col
        } else {
            col + cx.opts.offset
        });
    }
    if pkind.contains("fragment") {
        return Some(0);
    }

    if let Some(node) = s.node {
        let nkind = node.kind();
        if nkind.contains("/>") || nkind.contains('>') || nkind.contains("end_tag") {
            return Some(cx.bol_column(parent.start_byte()));
        }
    }

    if pkind.contains("comment") {
        return prev_adaptive_prefix(s, cx);
    }

    if pkind.contains("element")
        || pkind.contains("start_tag")
        || pkind.contains("self_closing_tag")
    {
        return Some(cx.bol_column(parent.start_byte()) + cx.opts.offset);
    }

    None
}
