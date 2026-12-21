//! TOML indentation (2-space `taplo` / Cargo manifest conventions).

use super::rules::{
    self, Anchor, Comments, Matcher, Offset, Rule, Site, Table, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if cx.opts.major_mode {
        // toml-ts-mode has no indentation rule for a table or a pair.
        // Splitting either leaves the whitespace on the new line intact.
        let site = Site::new(cx, &[]);
        if site.node.is_some_and(|node| node.kind().contains(']')) {
            return Indentation::Column(cx.bol_column(site.parent.start_byte()));
        }
        return match site.parent.kind() {
            "array" | "table_array_element" | "string" => {
                Indentation::Column(cx.bol_column(site.parent.start_byte()) + cx.opts.offset)
            }
            _ => Indentation::Keep,
        };
    }
    if generic::inside(cx, TABLE.keep).is_some() {
        return Indentation::Keep;
    }
    // In broken TOML (e.g. an unclosed `[` or `{`), recover from brackets
    // alone so a dangling `key =` doesn't indent the following key.
    if let Some(col) = generic::recover_by_brackets(cx) {
        return Indentation::Column(col);
    }
    let site = Site::new(cx, TABLE.transparent);
    Indentation::Column(rules::column(cx, &TABLE, &site).unwrap_or(0))
}

static TABLE: Table = Table {
    rules: RULES,
    transparent: &[],
    keep: &["string"],
    comments: Comments::Stars,
    align_in_parens: false,
};

const RULES: &[Rule] = &[
    // Closing array or inline-table brackets align with their opening line.
    rule(node_is(&["]", "}"]), Anchor::ParentBol, Offset::Lvl(0)),
    // Top-level entries and keys under `[table]` / `[[array_of_tables]]` sit
    // at column 0.
    rule(
        parent_is(&["document", "table", "table_array_element"]),
        Anchor::Column0,
        Offset::Lvl(0),
    ),
    // Elements of multi-line arrays and inline tables indent one level in.
    rule(
        parent_is(&["array", "inline_table"]),
        Anchor::ParentBol,
        Offset::Lvl(1),
    ),
    // Continuation of a `pair` (e.g. a value on the next line) aligns with
    // the enclosing container.
    rule(parent_is(&["pair"]), Anchor::ParentBol, Offset::Lvl(0)),
    rule(Matcher::Always, Anchor::Column0, Offset::Lvl(0)),
];
