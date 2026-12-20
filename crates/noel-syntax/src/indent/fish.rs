//! Fish shell indentation (4-space `fish_indent` conventions).

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &[],
    keep: &["double_quote_string", "single_quote_string"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["program"]), Column0, Lvl(0)),
        // `end`, `else`, `else_if_clause`, `else_clause` align with their block opener.
        rule(
            node_is(&[
                "end",
                "else",
                "else_clause",
                "else_if_clause",
                ")",
                "]",
                "}",
            ]),
            ParentBol,
            Lvl(0),
        ),
        // `case_clause` indents 1 level inside `switch_statement`.
        rule(
            and(&[node_is(&["case_clause"]), parent_is(&["switch_statement"])]),
            ParentBol,
            Lvl(1),
        ),
        // Line continuations after `\` or pipeline/logical operators.
        rule(
            and(&[
                parent_is(&[
                    "command",
                    "pipeline",
                    "conditional_execution",
                    "list_element_access",
                    "brace_expansion",
                    "command_substitution",
                    "function_definition",
                    "if_statement",
                    "else_if_clause",
                    "else_clause",
                    "for_statement",
                    "while_statement",
                    "switch_statement",
                    "case_clause",
                    "begin_statement",
                ]),
                Pred(not_at_parent_line),
            ]),
            ParentBol,
            Lvl(1),
        ),
        rule(NoNode, ParentBol, Lvl(1)),
    ],
};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if let Some(i) = rules::keep(cx, &TABLE) {
        return i;
    }
    if (cx.blank || cx.root.has_error())
        && let Some(col) = recover_fish_block(cx)
    {
        return Indentation::Column(col);
    }
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

fn not_at_parent_line(s: &Site, cx: &Cx) -> bool {
    cx.text.line_of(s.parent.start_byte()) < cx.line
}

/// Recover block indentation while typing before `end` has been entered:
/// scan preceding non-blank, non-comment lines to find the innermost open
/// `function`/`if`/`for`/`while`/`switch`/`begin`/`case` header.
fn recover_fish_block(cx: &Cx) -> Option<usize> {
    let cur_first = if cx.blank {
        ""
    } else {
        let le = cx.text.eol(cx.bol);
        let raw = cx.text.slice_string(cx.bol..le);
        let t = raw.trim();
        if t.starts_with("end") && first_word(t) == "end" {
            "end"
        } else if t.starts_with("else") && first_word(t) == "else" {
            "else"
        } else if t.starts_with("case") && first_word(t) == "case" {
            "case"
        } else {
            ""
        }
    };
    let dedent = matches!(cur_first, "end" | "else");
    let mut prev_line = cx.line;
    let mut depth: isize = 0;
    while prev_line > 0 {
        prev_line -= 1;
        let ls = cx.text.line_start(prev_line);
        let le = cx.text.eol(ls);
        let raw = cx.text.slice_string(ls..le);
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let first = first_word(trimmed);
        let col = cx.bol_column(ls);
        if depth == 0 && trimmed.ends_with('\\') {
            return Some(col + cx.opts.offset);
        }
        if first == "end" {
            depth += 1;
            continue;
        }
        if matches!(first, "else" | "case") && depth == 0 {
            return Some(if dedent || cur_first == "case" {
                col
            } else {
                col + cx.opts.offset
            });
        }
        if is_block_opener(first, trimmed) {
            if depth == 0 {
                return Some(if dedent { col } else { col + cx.opts.offset });
            }
            depth -= 1;
            continue;
        }
        if depth == 0 && !cx.root.has_error() {
            return None;
        }
        if depth == 0 {
            return Some(if dedent {
                col.saturating_sub(cx.opts.offset)
            } else {
                col
            });
        }
    }
    None
}

fn first_word(s: &str) -> &str {
    s.split(|c: char| c.is_whitespace() || c == ';')
        .next()
        .unwrap_or("")
}

fn is_block_opener(first: &str, trimmed: &str) -> bool {
    if matches!(
        first,
        "function" | "if" | "for" | "while" | "switch" | "begin"
    ) {
        // Ignore single-line blocks like `if test -f x; echo ok; end`.
        return !trimmed.ends_with("; end") && !trimmed.ends_with(" end");
    }
    false
}
