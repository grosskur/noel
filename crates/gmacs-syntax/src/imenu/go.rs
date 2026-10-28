//! Go, as go-mode indexes it: a `func` menu with an item for each line
//! that starts with `func`, named by what follows up to the line's last
//! ` {` (a method's receiver, the name and the signature), and a `type`
//! menu with the top-level types.
//!
//! go-mode names a type by the word after `type`, which cuts a generic
//! type's name at its first space (`pair[K`) and names a group of types
//! `(`; gmacs names each type by its name alone.

use crate::Structure;

use super::Entry;
use super::generic::{Menus, code_lines};

const TYPE: usize = 0;
const FUNC: usize = 1;

pub fn index(s: &Structure) -> Vec<Entry> {
    let mut menus = Menus::new(&[Some("type"), Some("func")]);
    for (start, line) in code_lines(s) {
        let Some(rest) = line.strip_prefix("func") else {
            continue;
        };
        let rest = rest.trim_start_matches(' ');
        if let Some(end) = rest.rfind(" {") {
            menus.add(s, FUNC, rest[..end].to_string(), start);
        }
    }
    if let Some(tree) = s.tree {
        let root = tree.root_node();
        let mut cur = root.walk();
        for decl in root.children(&mut cur) {
            if decl.kind() != "type_declaration"
                || s.text.bol(decl.start_byte()) != decl.start_byte()
            {
                continue;
            }
            let mut c2 = decl.walk();
            for spec in decl.named_children(&mut c2) {
                if let Some(name) = spec.child_by_field_name("name") {
                    let n = s.text.slice_string(name.byte_range());
                    menus.add(s, TYPE, n, spec.start_byte());
                }
            }
        }
    }
    menus.finish()
}
