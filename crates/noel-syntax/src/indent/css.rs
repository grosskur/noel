//! CSS indentation, as Emacs's `css-ts-mode` indents it.
//!
//! Closing brackets (`}`, `)`, `]`) align with their parent's line; items
//! inside blocks (`block`, `keyframe_block_list`, `keyframe_block`) and
//! `arguments` indent one level (`css-indent-offset`, 4) past their parent's
//! line; wrapped `declaration` values indent one level for children 0..=3
//! and align with child 2 (the first value) for later children. Lines not
//! matched by any rule keep their existing indentation (except top-level
//! `stylesheet` lines inside `mhtml-ts-mode`'s `<style>` blocks, which
//! indent relative to the `<style>` tag).
//!
//! In code that doesn't parse the brackets around the line decide (design
//! §15.5), and nothing else: no operator that ends a line continues it
//! on the next, as a `.`, a `+` or a `*` there is a selector's.

use super::rules::Site;
use super::{Cx, Indentation, generic};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    indent_with_top(cx, None)
}

pub(crate) fn indent_in_mhtml(cx: &Cx, top_col: usize) -> Indentation {
    indent_with_top(cx, Some(top_col))
}

fn indent_with_top(cx: &Cx, top_col: Option<usize>) -> Indentation {
    let site = Site::new(cx, &[]);
    // An unmatched parenthesis in a preceding at-rule does not
    // enclose a separate top-level rule.
    if site.parent.kind() == "stylesheet" && site.node.is_some_and(|n| n.kind() == "rule_set") {
        return top_col.map_or(Indentation::Keep, Indentation::Column);
    }
    // A blank line after an error has no declaration or rule to
    // anchor it. Braces in the discarded syntax can be misleading.
    if cx.blank
        && cx.root.has_error()
        && (site.parent.is_error() || site.parent == cx.root)
        && let Some(line) = cx.prev_nonblank_line()
        && (cx.has_at(cx.first_nonblank(line), "/*")
            || generic::last_token_before(cx, cx.root, cx.start)
                .is_some_and(|token| !matches!(token.kind(), "{" | "}" | ";" | "(")))
    {
        return Indentation::Keep;
    }
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    match column(&site, cx, top_col) {
        Some(col) => Indentation::Column(col),
        None => Indentation::Keep,
    }
}

fn column(s: &Site, cx: &Cx, top_col: Option<usize>) -> Option<usize> {
    let parent = s.parent;
    let pkind = parent.kind();

    if let Some(top) = top_col
        && pkind.contains("stylesheet")
    {
        return Some(top);
    }

    if let Some(node) = s.node {
        let nkind = node.kind();
        if nkind.contains('}') || nkind.contains(')') || nkind.contains(']') {
            return Some(cx.bol_column(parent.start_byte()));
        }
    }

    if pkind.contains("block") || pkind.contains("arguments") {
        return Some(cx.bol_column(parent.start_byte()) + cx.opts.offset);
    }

    if pkind.contains("declaration") {
        // A broken property name before the colon is not a wrapped value.
        if s.node.is_some_and(|n| n.is_error())
            && super::children(parent).any(|n| n.kind() == ":" && n.start_byte() >= cx.bol)
        {
            return None;
        }
        // Emacs's `(treesit-node-index nil)` evaluates to 0 on blank lines.
        let idx = s.index().unwrap_or(0);
        if idx <= 3 {
            return Some(cx.bol_column(parent.start_byte()) + cx.opts.offset);
        }
        let first_val = parent.child(2)?;
        return Some(cx.column(first_val.start_byte()));
    }

    None
}
