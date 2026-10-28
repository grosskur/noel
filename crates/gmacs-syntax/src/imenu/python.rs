//! Python, as python-mode indexes it: an item for each `def` and `class`,
//! labeled `NAME (def)`, `NAME (async def)` or `NAME (class)`, at the start
//! of its line. A definition with definitions inside is a submenu with the
//! same label, whose first item, `*class definition*` or `*function
//! definition*`, is the definition itself.

use tree_sitter::Node;

use crate::Structure;

use super::Entry;

pub fn index(s: &Structure) -> Vec<Entry> {
    let Some(tree) = s.tree else {
        return Vec::new();
    };
    entries(s, tree.root_node())
}

/// The entries for the definitions under `node`, not inside another.
fn entries(s: &Structure, node: Node) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut cur = node.walk();
    for child in node.named_children(&mut cur) {
        match definition(s, child) {
            Some((kind, name)) => {
                let label = format!("{name} ({kind})");
                let pos = s.text.bol(child.start_byte());
                let inner = child
                    .child_by_field_name("body")
                    .map(|b| entries(s, b))
                    .unwrap_or_default();
                if inner.is_empty() {
                    out.push(Entry::Item(label, pos));
                } else {
                    let jump = if kind == "class" {
                        "*class definition*"
                    } else {
                        "*function definition*"
                    };
                    let mut items = vec![Entry::Item(jump.to_string(), pos)];
                    items.extend(inner);
                    out.push(Entry::Menu(label, items));
                }
            }
            None => out.extend(entries(s, child)),
        }
    }
    out
}

/// The kind (`def`, `async def`, `class`) and name of a definition node.
fn definition(s: &Structure, node: Node) -> Option<(&'static str, String)> {
    let kind = match node.kind() {
        "class_definition" => "class",
        "function_definition" => {
            let first = node.child(0)?;
            if first.kind() == "async" {
                "async def"
            } else {
                "def"
            }
        }
        _ => return None,
    };
    let name = node.child_by_field_name("name")?;
    Some((kind, s.text.slice_string(name.byte_range())))
}
