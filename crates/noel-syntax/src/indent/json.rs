//! JSON: a member or element is one level in from the line where its
//! object or array starts, and the closing bracket lines up with that line.
//! Lines no rule reaches (such as inside a broken string) are left alone,
//! matching Emacs's `json-ts-mode`.

use super::rules::{self, Anchor::*, Comments, Offset::*, Site, Table, node_is, parent_is, rule};
use super::{Cx, Indentation};

static TABLE: Table = Table {
    transparent: &[],
    keep: &["comment"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(node_is(&["}", ")", "]"]), ParentBol, Lvl(0)),
        rule(parent_is(&["object", "array"]), ParentBol, Lvl(1)),
    ],
};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if let Some(i) = rules::keep(cx, &TABLE) {
        return i;
    }
    let site = Site::new(cx, TABLE.transparent);
    match rules::column(cx, &TABLE, &site) {
        Some(col) => Indentation::Column(col),
        None => Indentation::Keep,
    }
}
