//! Makefiles: a recipe line starts with a tab, which `TAB` inserts;
//! elsewhere, generic nesting.

use super::{Cx, Indentation, generic};
use crate::Lang;

pub(crate) fn indent(cx: &Cx) -> Indentation {
    // makefile-mode uses indent-to-left-margin. Interactive TAB is
    // handled separately and inserts a literal tab.
    if cx.opts.major_mode {
        return Indentation::Column(0);
    }
    if recipe_line(cx, cx.line)
        || (cx.blank && cx.line > 0 && (recipe_line(cx, cx.line - 1) || rule_line(cx, cx.line - 1)))
    {
        return Indentation::Tab;
    }
    generic::indent(cx, generic::nesting_for(Lang::Make))
}

/// Whether `line` is a line of a rule's recipe: it starts with a tab in a
/// recipe.
fn recipe_line(cx: &Cx, line: usize) -> bool {
    let start = cx.text.line_start(line);
    if cx.text.byte_at(start) != Some(b'\t') || cx.is_blank_line(line) {
        return false;
    }
    let mut n = Some(cx.smallest_at(start));
    while let Some(node) = n {
        if node.kind() == "recipe" {
            return true;
        }
        n = node.parent();
    }
    false
}

/// Whether `line` is a rule's first line, `target: prerequisites`.
fn rule_line(cx: &Cx, line: usize) -> bool {
    let start = cx.text.line_start(line);
    let mut n = Some(cx.smallest_at(start));
    while let Some(node) = n {
        if node.start_byte() != start {
            return false;
        }
        if node.kind() == "rule" {
            return true;
        }
        n = node.parent();
    }
    false
}
