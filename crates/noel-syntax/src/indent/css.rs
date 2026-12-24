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
//! A rule still being typed uses its open braces (design §15.5).
//! Elsewhere the editor follows the recovered tree. A selector's
//! operator at the end of a line is not a continuation.

use super::rules::Site;
use super::{Cx, Indentation, generic};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    indent_with_top(cx, None, cx.opts.major_mode)
}

pub(crate) fn indent_in_mhtml(cx: &Cx, top_col: Option<usize>, interactive: bool) -> Indentation {
    indent_with_top(cx, top_col, interactive)
}

fn indent_with_top(cx: &Cx, top_col: Option<usize>, interactive: bool) -> Indentation {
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
        // An unfinished declaration belongs to the enclosing
        // stylesheet. A stray selector still has no anchor.
        if site.parent == cx.root {
            return top_col.map_or(Indentation::Keep, Indentation::Column);
        }
        return Indentation::Keep;
    }
    // When typing a rule at the end of the buffer, keep the level
    // of its open brace even if the parser already inserted a missing
    // closer. In existing code, a broken selector or media query has
    // no reason to shift a sibling declaration or the rest of the file.
    if !interactive {
        if let Some(col) = generic::recover_by_brackets(cx) {
            return Indentation::Column(col);
        }
    } else if top_col.is_none()
        && cx.blank
        && cx.start == cx.bol
        && cx.line > 0
        && !cx.is_blank_line(cx.line - 1)
        && cx.line + 2 >= cx.text.line_count()
        && let Some(open) = generic::unclosed(cx)
        && open.kind() == "{"
    {
        let base = cx.bol_column(open.start_byte());
        // A closing brace at the same level has already ended the
        // current rule, even when a damaged header confused the tree.
        let prev = cx.first_nonblank(cx.line - 1);
        if cx.text.byte_at(prev) != Some(b'}')
            || (cx.column(prev) > base && open.parent().is_some_and(|p| !p.is_error()))
        {
            return Indentation::Column(base + cx.opts.offset);
        }
    }
    match column(&site, cx, top_col, interactive) {
        Some(col) => Indentation::Column(col),
        None => Indentation::Keep,
    }
}

fn column(s: &Site, cx: &Cx, top_col: Option<usize>, interactive: bool) -> Option<usize> {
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
        // A dimension's only leaf starts at the unit, after the
        // digits. Interactive css-ts-mode has no node to indent
        // there, even if the value starts a new declaration line.
        if interactive
            && cx
                .smallest_at(cx.bol)
                .child(0)
                .is_some_and(|leaf| leaf.start_byte() > cx.bol)
        {
            return None;
        }
    }

    if pkind.contains("block") || pkind.contains("arguments") {
        return Some(cx.bol_column(parent.start_byte()) + cx.opts.offset);
    }

    if pkind.contains("declaration") {
        // A broken property name before the colon is not a wrapped value.
        if s.node.is_some_and(|n| n.is_error())
            && (!cx.opts.major_mode
                || top_col.is_some()
                || s.node.is_some_and(|n| n.child_count() == 0))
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
