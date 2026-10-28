//! TOML, as conf-mode indexes it: a `Parameters` menu with each line that
//! assigns a key, named by what's before its `=`, and an item at the top
//! for each table, named by what's between its outer brackets (so
//! `[[bin]]` is `[bin]`). conf-mode also takes a line inside an array
//! that starts with `[` for a table; gmacs doesn't.

use tree_sitter::Node;

use crate::Structure;

use super::Entry;
use super::generic::{Menus, code_lines};

const PARAMETER: usize = 0;
const TABLE: usize = 1;

pub fn index(s: &Structure) -> Vec<Entry> {
    let mut menus = Menus::new(&[Some("Parameters"), None]);
    for (start, line) in code_lines(s) {
        let body = line.trim_start_matches([' ', '\t']);
        if let Some(eq) = body
            .char_indices()
            .skip(1)
            .find(|&(_, c)| c == '=')
            .map(|(i, _)| i)
        {
            let name = body[..eq].trim_end_matches([' ', '\t']);
            if !name.is_empty() {
                menus.add(s, PARAMETER, name.to_string(), start);
            }
        }
    }
    if let Some(tree) = s.tree {
        tables(s, tree.root_node(), &mut menus);
    }
    menus.finish()
}

fn tables(s: &Structure, node: Node, menus: &mut Menus) {
    let mut cur = node.walk();
    for child in node.named_children(&mut cur) {
        if matches!(child.kind(), "table" | "table_array_element") {
            let line = s
                .text
                .slice_string(child.start_byte()..s.text.eol(child.start_byte()));
            let body = line.trim_start_matches([' ', '\t']);
            if let Some(inner) = body.strip_prefix('[')
                && let Some(close) = inner.rfind(']')
            {
                let name = inner[..close].trim_start_matches([' ', '\t']);
                let name = name.trim_end_matches([' ', '\t']);
                menus.add(s, TABLE, name.to_string(), child.start_byte());
            }
        }
    }
}
