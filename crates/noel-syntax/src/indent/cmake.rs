//! CMake, as the oracle Emacs's cmake-ts-mode indents it: a block's
//! commands and a command's arguments on lines of their own are a level
//! in, and what closes them lines up with what opened them. A line its
//! rules don't reach is left alone, as there: a command outside any
//! block, a comment that starts a `while`, a `macro` or a `block`, and
//! an argument with text before a variable.

use super::rules::{self, Anchor::*, Comments, Offset::*, Site, Table, node_is, parent_is, rule};
use super::{Cx, Indentation, generic};

/// The commands that end a block or start its next part.
const CLOSERS: &[&str] = &[
    "elseif_command",
    "else_command",
    "endif_command",
    "endforeach_command",
    "endwhile_command",
    "endfunction_command",
    "endmacro_command",
    "endblock_command",
];

static TABLE: Table = Table {
    transparent: &[],
    // The lines of a quoted or bracket argument, and of a bracket
    // comment, are its text.
    keep: &["quoted_argument", "bracket_argument", "bracket_comment"],
    comments: Comments::Stars,
    align_in_parens: false,
    rules: &[
        rule(node_is(&[")"]), ParentBol, Lvl(0)),
        rule(node_is(CLOSERS), ParentBol, Lvl(0)),
        rule(parent_is(&["body"]), GrandParentBol, Lvl(1)),
        rule(parent_is(&["argument_list"]), ParentBol, Lvl(1)),
        // A comment a block starts with is where the block's body
        // starts, so the body is the line's node, and a blank line
        // before it is in no body. cmake-ts-mode's rules reach both in
        // these blocks, and not in a `while`, a `macro` or a `block`.
        rule(
            parent_is(&["if_condition", "foreach_loop", "function_def"]),
            ParentBol,
            Lvl(1),
        ),
    ],
};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if let Some(i) = rules::keep(cx, &TABLE) {
        return i;
    }
    if let Some(col) = generic::recover(cx, false) {
        return Indentation::Column(col);
    }
    let site = Site::new(cx, TABLE.transparent);
    // treesit looks for the line's node from its first leaf, which for
    // an argument such as `-DX=${x}` is the `$` further along: it finds
    // no node that starts the line, and no rule for it.
    if starts_with_text(&site) {
        return Indentation::Keep;
    }
    // With no rule, the line stays as it is, and so does point.
    match rules::column(cx, &TABLE, &site) {
        Some(col) => Indentation::Column(col),
        None => Indentation::Keep,
    }
}

/// Whether the line's node starts with text of its own before its first
/// child, so that the leaf treesit finds for the line starts after it.
fn starts_with_text(s: &Site) -> bool {
    let Some(mut n) = s.node else {
        return false;
    };
    let pos = n.start_byte();
    loop {
        let mut cursor = n.walk();
        let Some(child) = n.children(&mut cursor).find(|c| c.end_byte() > pos) else {
            return n.start_byte() != pos;
        };
        n = child;
    }
}
