//! Justfiles: a recipe's lines are shell, or another language after a
//! shebang, so they keep their indentation. A blank line after a recipe's
//! header goes one level in, and one after a line of the recipe lines up
//! with it, for what is typed next. Everything else is at column 0.

use super::{Cx, Indentation};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if !cx.blank {
        return if in_kind(cx, cx.bol, "recipe_body") {
            Indentation::Keep
        } else {
            Indentation::Column(0)
        };
    }
    let Some(prev) = cx.prev_nonblank_line() else {
        return Indentation::Column(0);
    };
    let first = cx.first_nonblank(prev);
    if in_kind(cx, first, "recipe_body") {
        Indentation::Column(cx.line_indent(prev))
    } else if in_kind(cx, first, "recipe_header") {
        Indentation::Column(cx.line_indent(prev) + cx.opts.offset)
    } else {
        Indentation::Column(0)
    }
}

/// Whether `pos` is inside a node of `kind`.
fn in_kind(cx: &Cx, pos: usize, kind: &str) -> bool {
    let mut n = Some(cx.smallest_at(pos));
    while let Some(node) = n {
        if node.kind() == kind {
            return true;
        }
        n = node.parent();
    }
    false
}
