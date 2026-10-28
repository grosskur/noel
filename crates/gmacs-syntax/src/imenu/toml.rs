//! TOML, as conf-mode indexes it: a `Parameters` menu with each line that
//! assigns a key, named by what's before its `=`, and an item at the top
//! for each line that starts a table, named by what's between its outer
//! brackets (so `[[bin]]` is `[bin]`).
//!
//! conf-mode also takes a line inside an array that starts with `[` for a
//! table, keeps the spaces before the closing bracket and a comment with
//! a bracket in it in a table's name, and takes a line followed by one
//! that starts with `{` for a section, as in other configuration files.
//! gmacs doesn't.

use crate::Structure;

use super::Entry;
use super::generic::{Menus, code_lines};

const PARAMETER: usize = 0;
const TABLE: usize = 1;

pub fn index(s: &Structure) -> Vec<Entry> {
    let mut menus = Menus::new(&[Some("Parameters"), None]);
    let candidate = |l: &str| l.contains('=') || l.trim_start().starts_with('[');
    for (start, line) in code_lines(s, candidate) {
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
        if let Some(name) = table(body)
            && !in_array(s, start + line.len() - body.len())
        {
            menus.add(s, TABLE, name.to_string(), start);
        }
    }
    menus.finish()
}

/// The name of the table a line (without its indentation) starts: what's
/// between its first bracket and its last, before any comment.
fn table(body: &str) -> Option<&str> {
    let inner = body.strip_prefix('[')?;
    let mut quote = None;
    let mut end = inner.len();
    for (i, c) in inner.char_indices() {
        match (c, quote) {
            ('"' | '\'', None) => quote = Some(c),
            (c, Some(q)) if c == q => quote = None,
            ('#', None) => {
                end = i;
                break;
            }
            _ => {}
        }
    }
    let inner = &inner[..end];
    let close = inner.rfind(']')?;
    let name = inner[..close].trim_matches([' ', '\t']);
    (!name.is_empty()).then_some(name)
}

/// Whether `pos` is inside an array the syntax tree parsed without
/// errors, where a line starting with `[` is an element. An unfinished
/// array, being edited, doesn't take the tables after it.
fn in_array(s: &Structure, pos: usize) -> bool {
    let Some(tree) = s.tree else {
        return false;
    };
    let mut node = tree.root_node().descendant_for_byte_range(pos, pos);
    while let Some(n) = node {
        if n.kind() == "array" && n.start_byte() < pos {
            return !n.has_error();
        }
        node = n.parent();
    }
    false
}
