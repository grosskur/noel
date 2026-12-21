//! Interactive indentation in php-ts-mode. The grammatical relationship
//! of the token to its immediate parent matters when splitting an expression.

use super::rules::{Anchor, Site};
use super::{Cx, Indentation};
use crate::{Lang, MhtmlTrees};

pub(super) fn indent(cx: &Cx, page: Option<&MhtmlTrees>) -> Indentation {
    let site = Site::new(cx, &[]);
    column(cx, &site, page).map_or(Indentation::Keep, Indentation::Column)
}

fn column(cx: &Cx, site: &Site, page: Option<&MhtmlTrees>) -> Option<usize> {
    let parent = site.parent;
    let start = parent.start_byte();
    let base = cx.bol_column(start);
    let level = cx.opts.offset;
    let child = site.node.map_or("", |n| n.kind());
    // A blank line with no preceding named sibling uses the parent's
    // final named child. A raw delimiter alone is never an anchor.
    let previous = || {
        let prev = site.prev_child().and_then(|n| {
            if n.is_named() {
                Some(n)
            } else {
                n.prev_named_sibling()
            }
        });
        let i = parent.named_child_count().checked_sub(1)?;
        prev.or_else(|| parent.named_child(i as u32))
    };
    let standalone = || Anchor::StandaloneParent.column(site, cx);
    let col = match (parent.kind(), child) {
        ("program" | "text_interpolation", "") => cx.column(previous()?.start_byte()),
        ("program" | "text_interpolation", _) => return html_column(cx, page?),
        (_, "ERROR") if super::children(site.node?).any(|child| child.is_error()) => base,
        ("function_call_expression", _) => base + level,
        (
            _,
            ")" | "]" | "else_clause" | "else_if_clause" | "endif" | "endfor" | "endforeach"
            | "endwhile",
        )
        | ("expression_statement", ";")
        | ("do_statement", "while") => base,
        (
            _,
            "case_statement"
            | "default_statement"
            | "namespace_use_clause"
            | "class_interface_clause",
        ) => base + level,
        ("method_declaration" | "class_declaration" | "function_definition", _) => base,
        ("parenthesized_expression", _) => cx.column(start) + 1,
        ("binary_expression", _) => cx.column(start),
        ("scoped_property_access_expression", _) | ("scoped_call_expression", "name") => {
            cx.column(start) + level
        }
        ("comment", _) if cx.starts_with("*") => cx.column(start) + 1,
        ("comment" | "string_content", _) => return None,
        (_, "}") => standalone()?,
        ("declaration_list", "comment") => {
            let mut prev = previous()?;
            while cx.first_nonblank(prev.start_position().row) != prev.start_byte() {
                prev = prev.prev_sibling()?;
            }
            cx.column(prev.start_byte())
        }
        ("declaration_list", _) => level,
        ("compound_statement" | "colon_block", _) => {
            // The first statement follows the declaration, even if the
            // argument list put its opening brace on a continuation line.
            if site.node.is_none()
                || site
                    .prev_sibling()
                    .is_none_or(|prev| prev.start_position().row == parent.start_position().row)
            {
                standalone()? + level
            } else {
                base + level
            }
        }
        (_, "compound_statement" | "colon_block") => standalone()? + level,
        ("switch_block", _) => base,
        (
            "expression_statement"
            | "namespace_use_declaration"
            | "use_declaration"
            | "use_list"
            | "member_call_expression"
            | "assignment_expression"
            | "conditional_expression"
            | "array_creation_expression"
            | "attribute_group"
            | "arguments"
            | "formal_parameters"
            | "initializer_list"
            | "property_hook_list"
            | "match_block"
            | "if_statement"
            | "else_clause"
            | "for_statement"
            | "foreach_statement"
            | "while_statement"
            | "do_statement"
            | "switch_statement"
            | "case_statement"
            | "default_statement"
            | "empty_statement",
            _,
        ) => base + level,
        (_, "") => cx.column(previous()?.start_byte()),
        _ => return None,
    };
    Some(col)
}

/// An inline PHP island can continue inside a surrounding HTML element.
/// Find its margin from the last word of the preceding HTML fragment.
fn html_column(cx: &Cx, page: &MhtmlTrees) -> Option<usize> {
    let i = page.html_ranges.partition_point(|r| r.end <= cx.bol);
    let range = page.html_ranges.get(i.checked_sub(1)?)?;
    let last = cx
        .text
        .chars_before(range.end)
        .find(|&(_, c)| c.is_alphanumeric())
        .map_or(0, |(p, _)| p);
    let first = cx.first_nonblank(cx.text.line_of(last));
    let html = page.html.as_ref()?.root_node();
    // A plain line (notably a shebang) sets the margin directly.
    // At a split between included ranges the HTML cursor can skip
    // a text token ending exactly at the split and see the next tag.
    let pos = first.max(html.start_byte());
    let plain = html.descendant_for_byte_range(pos, pos).is_some_and(|n| {
        n.kind() == "text"
            && (first < pos || n.end_byte() < range.end || i == page.html_ranges.len())
    });
    let extra = if plain {
        0
    } else {
        Lang::Html.info().indent_offset
    };
    Some(cx.bol_column(first) + extra)
}
