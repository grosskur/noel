//! Clojure indentation (`cljfmt` / `clojure-mode` conventions).

use tree_sitter::Node;

use super::rules::{Comments, Table, keep};
use super::{Cx, Indentation};

static TABLE: Table = Table {
    transparent: &[],
    keep: &["str_lit", "regex_lit"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[],
};

/// Forms whose body indents 2 spaces from the opening `(` regardless of
/// whether arguments appear on the opening line.
fn is_body_form(head: &str) -> bool {
    let name = head.rsplit('/').next().unwrap_or(head);
    if name.starts_with("def") || name.starts_with("with-") {
        return true;
    }
    matches!(
        name,
        "ns" | "fn"
            | "let"
            | "letfn"
            | "binding"
            | "if"
            | "if-not"
            | "if-let"
            | "if-some"
            | "when"
            | "when-not"
            | "when-let"
            | "when-first"
            | "when-some"
            | "cond"
            | "condp"
            | "cond->"
            | "cond->>"
            | "some->"
            | "some->>"
            | "as->"
            | "case"
            | "do"
            | "doseq"
            | "dotimes"
            | "for"
            | "loop"
            | "try"
            | "catch"
            | "finally"
            | "reify"
            | "proxy"
            | "extend-type"
            | "extend-protocol"
            | "doto"
            | "locking"
            | "comment"
            | "delay"
            | "future"
            | "lazy-seq"
            | "while"
            | "testing"
            | "use-fixtures"
            | "are"
            | "match"
            | "go"
            | "go-loop"
            | "alt!"
            | "alt!!"
    )
}

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if let Some(i) = keep(cx, &TABLE) {
        return i;
    }
    // Find the innermost enclosing delimited form whose opening bracket starts
    // strictly before this line (or before a closing bracket on this line).
    let probe = if cx.blank { cx.start } else { cx.bol };
    let node = cx.smallest_at(probe);
    let is_close =
        !cx.blank && node.start_byte() == cx.bol && matches!(node.kind(), ")" | "]" | "}");

    // Walk up to find the enclosing collection or list.
    let mut cur = Some(node);
    let mut container = None;
    while let Some(n) = cur {
        if is_delimited(n) {
            let open_start = open_byte(n);
            if open_start < cx.bol || (cx.blank && open_start < cx.start) {
                container = Some(n);
                break;
            }
        }
        cur = n.parent();
    }

    // Fallback for broken/unclosed code while typing: find the last unclosed
    // opening bracket before this line.
    let Some(container) = container else {
        return unclosed_fallback(cx, is_close);
    };

    let open = open_token(container);
    let open_start = open.map_or(container.start_byte(), |t| t.start_byte());
    let open_col = cx.column(open_start);

    if is_close && open_start < cx.bol {
        // Closing delimiter aligns with its opening delimiter (or the start of
        // `#(` / `#{`? In cljfmt/clojure-mode, `)` aligns with `(`).
        return Indentation::Column(open_col);
    }

    match container.kind() {
        "vec_lit"
        | "map_lit"
        | "set_lit"
        | "ns_map_lit"
        | "read_cond_lit"
        | "splicing_read_cond_lit" => {
            // Align right after the opening bracket (`[` / `{` / `(`), or with
            // the first element on the opening line.
            let open_end = open.map_or(open_start + 1, |t| t.end_byte());
            Indentation::Column(cx.column(open_end))
        }
        "anon_fn_lit" | "list_lit" => list_indent(cx, container, open_col),
        _ => Indentation::Column(0),
    }
}

fn is_delimited(n: Node) -> bool {
    matches!(
        n.kind(),
        "list_lit"
            | "vec_lit"
            | "map_lit"
            | "set_lit"
            | "anon_fn_lit"
            | "ns_map_lit"
            | "read_cond_lit"
            | "splicing_read_cond_lit"
    )
}

fn open_token(n: Node) -> Option<Node> {
    n.child_by_field_name("open")
}

fn open_byte(n: Node) -> usize {
    open_token(n).map_or(n.start_byte(), |t| t.start_byte())
}

fn list_indent(cx: &Cx, list: Node, open_col: usize) -> Indentation {
    let mut c = list.walk();
    let values: Vec<Node> = list.children_by_field_name("value", &mut c).collect();
    let Some(&head) = values.first() else {
        return Indentation::Column(open_col + 1);
    };
    let open_line = cx.text.line_of(open_byte(list));
    if head.kind() == "sym_lit" {
        let head_text = cx.text.slice_string(head.byte_range());
        if is_body_form(&head_text) {
            return Indentation::Column(open_col + cx.opts.offset);
        }
    }
    // Function/keyword call (e.g. `(foo a\n     b)` or `(:require [a]\n          [b])`):
    // if the first argument is on the same line as the head, align subsequent
    // arguments under that first argument.
    if matches!(head.kind(), "sym_lit" | "kwd_lit")
        && let Some(&first_arg) = values.get(1)
        && cx.text.line_of(first_arg.start_byte()) == open_line
        && first_arg.start_byte() < cx.bol
    {
        return Indentation::Column(cx.column(first_arg.start_byte()));
    }
    // Otherwise (first argument on its own line, or non-symbol head):
    // align under the head (`open_col + 1`), matching `cljfmt` / `clojure-mode`.
    Indentation::Column(open_col + 1)
}

fn unclosed_fallback(cx: &Cx, is_close: bool) -> Indentation {
    let Some(open) = super::generic::unclosed(cx) else {
        return Indentation::Column(0);
    };
    let open_col = cx.column(open.start_byte());
    if is_close {
        return Indentation::Column(open_col);
    }
    match open.kind() {
        "[" | "{" => Indentation::Column(open_col + 1),
        "(" => {
            // Check if there's a head symbol and a first arg on the opening line.
            let line_end = cx.text.eol(open.end_byte());
            let rest = cx.text.slice_string(open.end_byte()..line_end);
            let mut parts = rest.split_whitespace();
            let Some(head) = parts.next() else {
                return Indentation::Column(open_col + 1);
            };
            if is_body_form(head) {
                return Indentation::Column(open_col + cx.opts.offset);
            }
            if let Some(arg) = parts.next()
                && let Some(pos) = rest.find(head).and_then(|h| {
                    rest[h + head.len()..]
                        .find(arg)
                        .map(|a| open.end_byte() + h + head.len() + a)
                })
            {
                return Indentation::Column(cx.column(pos));
            }
            Indentation::Column(open_col + 1)
        }
        _ => Indentation::Column(open_col + cx.opts.offset),
    }
}
