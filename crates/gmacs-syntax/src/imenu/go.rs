//! Go, as go-mode indexes it: a `func` menu with an item for each line
//! that starts with `func`, named by what follows up to the line's last
//! ` {` (a method's receiver, the name and the signature), and a `type`
//! menu with an item for each line that starts with `type`.
//!
//! go-mode names a type by the word after `type `, which cuts a generic
//! type's name at its first space (`pair[K`), names a group of types `(`,
//! and leaves the name empty after a tab, or where there is none, as for
//! a `func` line with nothing before its ` {`. gmacs names each type by
//! its name alone, those of a group from the syntax tree, and leaves out
//! what has no name.

use crate::Structure;

use super::Entry;
use super::generic::{Menus, code_lines};

const TYPE: usize = 0;
const FUNC: usize = 1;

pub fn index(s: &Structure) -> Vec<Entry> {
    let mut menus = Menus::new(&[Some("type"), Some("func")]);
    let candidate = |l: &str| l.starts_with("func") || l.starts_with("type");
    for (start, line) in code_lines(s, candidate) {
        if let Some(rest) = line.strip_prefix("func") {
            let rest = rest.trim_start_matches(' ');
            if let Some(end) = rest.rfind(" {")
                && end > 0
            {
                menus.add(s, FUNC, rest[..end].to_string(), start);
            }
        } else if let Some(rest) = line.strip_prefix("type")
            && rest.starts_with([' ', '\t'])
        {
            let rest = rest.trim_start_matches([' ', '\t']);
            if rest.starts_with('(') {
                for (name, pos) in group(s, start) {
                    menus.add(s, TYPE, name, pos);
                }
            } else {
                let end = rest
                    .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .unwrap_or(rest.len());
                if end > 0 {
                    menus.add(s, TYPE, rest[..end].to_string(), start);
                }
            }
        }
    }
    menus.finish()
}

/// The types of the group `type (` declares at `start`, with where each
/// is, as the syntax tree has them, wherever its error recovery put the
/// declaration.
fn group(s: &Structure, start: usize) -> Vec<(String, usize)> {
    let Some(tree) = s.tree else {
        return Vec::new();
    };
    let mut node = tree.root_node().descendant_for_byte_range(start, start);
    while let Some(n) = node {
        if n.kind() == "type_declaration" && n.start_byte() == start {
            let mut cur = n.walk();
            return n
                .named_children(&mut cur)
                .filter_map(|spec| {
                    let name = spec.child_by_field_name("name")?;
                    Some((s.text.slice_string(name.byte_range()), spec.start_byte()))
                })
                .collect();
        }
        node = n.parent();
    }
    Vec::new()
}
