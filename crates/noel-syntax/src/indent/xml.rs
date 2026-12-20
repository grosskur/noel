//! XML and SVG indentation (2-space tag and attribute nesting).

use super::java::prev_adaptive_prefix;
use super::rules::{
    Anchor::*, Comments, Matcher::*, Offset::*, Table, and, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic, rules};

pub(crate) static TABLE: Table = Table {
    transparent: &["content", "prolog"],
    keep: &["CDSect", "AttValue", "PseudoAttValue", "EntityValue"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        // Top-level nodes (and empty/unfinished documents, whose root is `ERROR`)
        // stay at column 0.
        rule(parent_is(&["document"]), Column0, Lvl(0)),
        rule(
            and(&[
                parent_is(&["ERROR"]),
                Pred(|s, _| s.parent.parent().is_none_or(|p| p.kind() == "document")),
            ]),
            Column0,
            Lvl(0),
        ),
        // Closing tags and closing delimiters align with their opener's line.
        rule(node_is(&["ETag", ">", "/>", "]"]), ParentBol, Lvl(0)),
        // Multi-line comments follow their previous line's prefix.
        rule(parent_is(&["Comment"]), Fn(prev_adaptive_prefix), Lvl(0)),
        // Children of elements, multi-line tags, and internal DTD subsets indent one level.
        rule(
            parent_is(&[
                "element",
                "STag",
                "EmptyElemTag",
                "doctypedecl",
                "PI",
                "XMLDecl",
            ]),
            ParentBol,
            Lvl(1),
        ),
        // Wrapped attribute / DTD lists.
        rule(
            and(&[
                node_is(&[")"]),
                parent_is(&["children", "Mixed", "Enumeration"]),
            ]),
            ParentBol,
            Lvl(0),
        ),
        rule(
            parent_is(&["children", "Mixed", "Enumeration"]),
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
    // Pressing RET right after an unclosed start tag `<foo>` before `</foo>` is typed.
    if cx.blank
        && let Some(last) = generic::last_token_before(cx, cx.root, cx.start)
        && let Some(open) = last.parent()
        && open.kind() == "STag"
        && last.kind() == ">"
    {
        return Indentation::Column(cx.bol_column(open.start_byte()) + cx.opts.offset);
    }
    rules::indent_or_keep(cx, &TABLE)
}
