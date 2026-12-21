//! `go.mod` indentation (tab-indented `go mod edit -fmt` / `go-mod-ts-mode` conventions).

use tree_sitter::Tree;

use super::rules::{
    self, Anchor, Comments, Matcher, Offset, Rule, Site, Table, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic};
use crate::Structure;

pub(crate) fn indent(cx: &Cx, tree: &Tree) -> Indentation {
    if cx.opts.major_mode {
        return mode_indent(cx, tree);
    }
    if generic::inside(cx, TABLE.keep).is_some() {
        return Indentation::Keep;
    }
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
}

/// go-mod-ts-mode indents directive children, leaving top-level
/// whitespace and the parts of a split specification where they are.
fn mode_indent(cx: &Cx, tree: &Tree) -> Indentation {
    const DIRECTIVES: &[&str] = &["exclude", "module", "replace", "require", "retract"];
    let site = Site::new(cx, &[]);
    // A broken directive may have an ERROR spanning a line whose
    // first token starts on the next one. The indentation cursor has
    // no node at the first nonblank in that gap.
    let at = cx.smallest_at(cx.bol);
    let gap = at.child(0).is_some_and(|first| first.start_byte() > cx.bol);
    let parent = if gap { at } else { site.parent };
    if site.node.is_some_and(|n| n.kind() == ")") {
        return Indentation::Column(cx.bol_column(parent.start_byte()));
    }
    if parent
        .kind()
        .strip_suffix("_directive")
        .is_some_and(|name| DIRECTIVES.contains(&name))
    {
        return Indentation::Column(cx.bol_column(parent.start_byte()) + cx.opts.offset);
    }
    if site.node.is_some() && !gap {
        return Indentation::Keep;
    }
    // The parser may not yet recognize an unfinished block. A new
    // entry in one indents a level beyond its own leading whitespace.
    let point = cx.text.point().clamp(cx.start, cx.text.line_end(cx.line));
    let st = Structure::new(cx.text, Some(tree), Some(cx.lang));
    match st.enclosing_list(point) {
        Ok(Some(open)) => {
            let first = cx.first_nonblank(cx.text.line_of(open));
            if DIRECTIVES.contains(&cx.smallest_at(first).kind()) {
                return Indentation::Column(cx.current() + cx.opts.offset);
            }
        }
        Err(error) => return Indentation::Error(error.message),
        Ok(None) => {}
    }
    Indentation::Keep
}

static TABLE: Table = Table {
    rules: RULES,
    transparent: &["\n"],
    keep: &["raw_string_literal"],
    comments: Comments::Stars,
    align_in_parens: false,
};

const RULES: &[Rule] = &[
    // Closing delimiter of a parenthesized directive block or retract interval.
    rule(node_is(&[")", "]"]), Anchor::ParentBol, Offset::Lvl(0)),
    // Top-level directives and comments sit at column 0.
    rule(parent_is(&["source_file"]), Anchor::Column0, Offset::Lvl(0)),
    // Entries and comments inside a parenthesized directive block indent one
    // tab past the directive's opening line.
    rule(
        parent_is(&[
            "module_directive",
            "godebug_directive",
            "tool_directive",
            "require_directive",
            "exclude_directive",
            "replace_directive",
            "retract_directive",
            "ignore_directive",
        ]),
        Anchor::ParentBol,
        Offset::Lvl(1),
    ),
    rule(Matcher::Always, Anchor::Column0, Offset::Lvl(0)),
];
