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
