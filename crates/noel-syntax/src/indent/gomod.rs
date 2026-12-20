//! `go.mod` indentation (tab-indented `go mod edit -fmt` / `go-mod-ts-mode` conventions).

use super::rules::{
    self, Anchor, Comments, Matcher, Offset, Rule, Table, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if generic::inside(cx, TABLE.keep).is_some() {
        return Indentation::Keep;
    }
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    rules::indent_or_keep(cx, &TABLE)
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
