//! HCL and Terraform indentation (2-space `terraform fmt` / `hclfmt` conventions).

use tree_sitter::{Node, Tree};

use super::rules::{
    self, Anchor, Comments, Matcher, Offset, Rule, Site, Table, and, node_is, parent_is, rule,
};
use super::{Bracket, Cx, Indentation, bracket, children};

pub(crate) fn indent(cx: &Cx, tree: &Tree) -> Indentation {
    if !cx.opts.major_mode {
        return rules::indent_or_keep(cx, &TABLE);
    }
    // The editor follows hcl-mode, including on incomplete input.
    // The native formatter below follows terraform fmt, whose
    // continuation and closing delimiter rules are different.
    let st = crate::Structure::new(cx.text, Some(tree), Some(cx.lang));
    let pos = cx.bol;
    if st.context_at(pos) != crate::Context::Code {
        return Indentation::Keep;
    }
    if let Ok(open) = st.up_list(pos, -1)
        && open >= cx.text.point_min()
        && open < cx.start
    {
        let base = cx.line_indent(cx.text.line_of(open));
        let closing = matches!(cx.text.char_at(pos), Some('}' | ']'));
        return Indentation::Column(if closing { base } else { base + cx.opts.offset });
    }
    let first = cx.text.line_of(cx.text.point_min());
    let previous = (first..cx.line).rev().find(|&line| {
        !cx.is_blank_line(line) && st.context_at(cx.text.line_start(line)) == crate::Context::Code
    });
    // Searching back over blank lines stops at the first line.
    // Its leading blanks still supply a column for the next line.
    Indentation::Column(previous.map_or_else(
        || {
            if first < cx.line {
                cx.line_indent(first)
            } else {
                0
            }
        },
        |line| cx.line_indent(line),
    ))
}

static TABLE: Table = Table {
    rules: RULES,
    transparent: &["body", "function_arguments"],
    keep: &["heredoc_template", "quoted_template", "comment"],
    comments: Comments::Stars,
    align_in_parens: false,
};

const RULES: &[Rule] = &[
    // Closing delimiters align with their opener's line, or one level
    // inside an outer delimiter opened on the same line that stays open
    // past the current line (`terraform fmt` style for `merge({ ... \n  },)`
    // and `optional(object({ ... \n  })\n)`).
    rule(
        node_is(&["block_end", "object_end", "tuple_end", "}", "]", ")"]),
        Anchor::Fn(close_anchor),
        Offset::Cols(0),
    ),
    // Top-level items sit at column 0.
    rule(
        parent_is(&["config_file", "ERROR"]),
        Anchor::Column0,
        Offset::Lvl(0),
    ),
    // Comments inside blocks, collections, and calls indent one level in.
    rule(
        and(&[
            node_is(&["comment"]),
            parent_is(&[
                "block",
                "object",
                "for_object_expr",
                "tuple",
                "for_tuple_expr",
                "function_call",
                "parenthesized_expression",
            ]),
        ]),
        Anchor::ParentBol,
        Offset::Lvl(1),
    ),
    // Blocks, objects, tuples, for-expressions, calls, and parenthesized
    // expressions indent their contents one level past the opening line.
    rule(
        parent_is(&[
            "block",
            "object",
            "for_object_expr",
            "tuple",
            "for_tuple_expr",
            "function_call",
            "parenthesized_expression",
            "index",
            "legacy_index",
        ]),
        Anchor::ParentBol,
        Offset::Lvl(1),
    ),
    // Wrapper expression nodes inherit their enclosing continuation or block.
    rule(
        parent_is(&["collection_value", "for_expr"]),
        Anchor::ParentBol,
        Offset::Lvl(0),
    ),
    // Continuation lines of attributes, conditionals, binary/unary
    // operations, and attribute/splat chains indent one level in.
    rule(
        parent_is(&[
            "attribute",
            "object_elem",
            "conditional",
            "binary_operation",
            "unary_operation",
            "operation",
            "expression",
            "for_intro",
            "for_cond",
        ]),
        Anchor::StandaloneParent,
        Offset::Lvl(1),
    ),
    rule(Matcher::Always, Anchor::ParentBol, Offset::Lvl(1)),
];

/// Anchor for a closing delimiter in HCL/Terraform.
///
/// Normally a closing `}`, `]`, or `)` aligns with the start line of the
/// construct it closes. When that construct opened on the same line as an
/// enclosing delimiter (such as `merge({ ...` or `optional(object({ ...`)
/// whose own closer appears on a *later* line, `terraform fmt` keeps the
/// inner closer indented one level inside the still-open outer delimiter.
fn close_anchor(site: &Site, cx: &Cx) -> Option<usize> {
    let parent = site.parent;
    let open_row = parent.start_position().row;
    let base = cx.bol_column(parent.start_byte());
    let mut anc = parent.parent();
    while let Some(a) = anc {
        if a.start_position().row != open_row {
            break;
        }
        if is_delimited(a) && closer_row(a).is_some_and(|r| r > cx.line) {
            return Some(base + cx.opts.offset);
        }
        anc = a.parent();
    }
    Some(base)
}

fn is_delimited(node: Node) -> bool {
    matches!(
        node.kind(),
        "block"
            | "object"
            | "for_object_expr"
            | "tuple"
            | "for_tuple_expr"
            | "function_call"
            | "parenthesized_expression"
            | "index"
            | "legacy_index"
    )
}

/// The 0-based row of `node`'s closing delimiter token, if present.
fn closer_row(node: Node) -> Option<usize> {
    let last = children(node).next_back()?;
    let is_close = matches!(last.kind(), "block_end" | "object_end" | "tuple_end")
        || bracket(last) == Some(Bracket::Close);
    is_close.then(|| last.start_position().row)
}
