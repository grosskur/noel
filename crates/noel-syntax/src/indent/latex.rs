//! LaTeX indentation (2-space AUCTeX / standard LaTeX conventions).
//!
//! Environments (`\begin{env}...\end{env}`) indent their bodies one level,
//! except `\begin{document}` whose body stays flush with `\begin{document}`.
//! Raw/verbatim environments keep their interior lines untouched.

use tree_sitter::Node;

use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Site, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

const RAW_ENVS: &[&str] = &[
    "verbatim_environment",
    "listing_environment",
    "minted_environment",
    "comment_environment",
    "pycode_environment",
    "luacode_environment",
    "asy_environment",
    "asydef_environment",
    "sageblock_environment",
    "sagesilent_environment",
    "block_comment",
];

const GROUPS: &[&str] = &[
    "curly_group",
    "curly_group_text",
    "curly_group_text_list",
    "curly_group_path",
    "curly_group_path_list",
    "curly_group_label",
    "curly_group_label_list",
    "curly_group_key_value",
    "curly_group_author_list",
    "curly_group_impl",
    "curly_group_value",
    "brack_group",
    "brack_group_text",
    "brack_group_key_value",
    "brack_group_word",
    "displayed_equation",
];

pub(crate) static TABLE: Table = Table {
    transparent: &[
        "part",
        "chapter",
        "section",
        "subsection",
        "subsubsection",
        "paragraph",
        "subparagraph",
    ],
    keep: &["source_code", "comment"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(parent_is(&["source_file"]), Column0, Lvl(0)),
        // `\end{...}` and `\fi` align with their `\begin{...}` / `\iffalse`.
        rule(node_is(&["end", "\\fi"]), ParentBol, Lvl(0)),
        // Closing braces, brackets, and display-math delimiters align with their opener.
        rule(node_is(&["}", "]", "\\]", "$$"]), ParentBol, Lvl(0)),
        // `\begin{document}...\end{document}` does not indent its body.
        rule(
            and(&[parent_is(&["generic_environment"]), Pred(is_document_env)]),
            ParentBol,
            Lvl(0),
        ),
        // Regular and math environments indent their body one level.
        rule(
            parent_is(&["generic_environment", "math_environment"]),
            ParentBol,
            Lvl(1),
        ),
        // Continuation lines inside an `\item` align with `\item` (or stay at env body).
        rule(parent_is(&["enum_item"]), ParentBol, Lvl(0)),
        // Multi-line groups and displayed equations indent one level.
        rule(parent_is(GROUPS), ParentBol, Lvl(1)),
        rule(NoNode, ParentBol, Lvl(1)),
    ],
};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    let site = Site::new(cx, TABLE.transparent);
    // Keep interior lines of verbatim/minted/listing/comment environments untouched,
    // while still aligning their `\end{...}` / `\fi` line.
    if !site
        .node
        .is_some_and(|n| matches!(n.kind(), "end" | "\\fi"))
        && inside_raw_env(site.parent)
    {
        return Indentation::Keep;
    }
    if let Some(i) = rules::keep(cx, &TABLE) {
        return i;
    }
    if cx.blank
        && let Some(t) = generic::last_token_before(cx, cx.root, cx.start)
    {
        if let Some(begin) = enclosing_begin(t)
            && !begin_is_document(begin, cx)
        {
            return Indentation::Column(cx.bol_column(begin.start_byte()) + cx.opts.offset);
        }
        if matches!(t.kind(), "{" | "[" | "\\[") {
            return Indentation::Column(cx.bol_column(t.start_byte()) + cx.opts.offset);
        }
    }
    rules::indent_or_keep(cx, &TABLE)
}

fn inside_raw_env(mut node: Node) -> bool {
    loop {
        if RAW_ENVS.contains(&node.kind()) {
            return true;
        }
        let Some(p) = node.parent() else {
            return false;
        };
        node = p;
    }
}

fn is_document_env(s: &Site, cx: &Cx) -> bool {
    s.parent
        .child_by_field_name("begin")
        .is_some_and(|b| begin_is_document(b, cx))
}

fn begin_is_document(begin: Node, cx: &Cx) -> bool {
    let Some(name) = begin.child_by_field_name("name") else {
        return false;
    };
    let text = cx.text.slice_string(name.byte_range());
    text.trim() == "{document}"
}

fn enclosing_begin(node: Node) -> Option<Node> {
    let mut cur = Some(node);
    while let Some(n) = cur {
        if n.kind() == "begin" {
            return Some(n);
        }
        cur = n.parent();
    }
    None
}
