//! JSON: a member or element is one level in from the line where its
//! object or array starts, and the closing bracket lines up with that line.

use super::rules::{Anchor::*, Comments, Matcher::*, Offset::*, Table, node_is, parent_is, rule};

pub(crate) static TABLE: Table = Table {
    transparent: &[],
    keep: &["comment"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(node_is(&["}", "]"]), ParentBol, Lvl(0)),
        rule(parent_is(&["document"]), Column0, Lvl(0)),
        rule(Always, ParentBol, Lvl(1)),
    ],
};
