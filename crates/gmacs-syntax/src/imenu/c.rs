//! C, as CC Mode indexes it: an item at the top for each function
//! definition whose name starts a line, as at the left margin in GNU style
//! or after the return type on the same line, and a `Class` menu with the
//! structs whose definition starts a line with `struct NAME`.

use tree_sitter::Node;

use crate::Structure;

use super::Entry;
use super::generic::Menus;

const FUNCTION: usize = 0;
const CLASS: usize = 1;

pub fn index(s: &Structure) -> Vec<Entry> {
    let mut menus = Menus::new(&[None, Some("Class")]);
    if let Some(tree) = s.tree {
        visit(s, tree.root_node(), &mut menus);
    }
    menus.finish()
}

fn visit(s: &Structure, node: Node, menus: &mut Menus) {
    match node.kind() {
        "function_definition" => {
            if let Some(name) = function_name(node)
                && starts_line_with_word(s, name.start_byte())
            {
                let n = s.text.slice_string(name.byte_range());
                menus.add(s, FUNCTION, n, name.start_byte());
            }
            return;
        }
        "struct_specifier" if node.child_by_field_name("body").is_some() => {
            if let Some(name) = node.child_by_field_name("name")
                && s.text.bol(node.start_byte()) == node.start_byte()
            {
                let n = s.text.slice_string(name.byte_range());
                menus.add(s, CLASS, n, node.start_byte());
            }
        }
        _ => {}
    }
    let mut cur = node.walk();
    for child in node.named_children(&mut cur) {
        visit(s, child, menus);
    }
}

/// The identifier a function definition defines: inside its declarator,
/// through pointers, to the function declarator's own.
fn function_name(def: Node) -> Option<Node> {
    let mut d = def.child_by_field_name("declarator")?;
    loop {
        match d.kind() {
            "function_declarator" => {
                let inner = d.child_by_field_name("declarator")?;
                return (inner.kind() == "identifier").then_some(inner);
            }
            "pointer_declarator" | "parenthesized_declarator" => {
                d = d
                    .child_by_field_name("declarator")
                    .or_else(|| d.named_child(0))?;
            }
            _ => return None,
        }
    }
}

/// Whether the line `pos` is on starts with a word character, at the left
/// margin.
fn starts_line_with_word(s: &Structure, pos: usize) -> bool {
    let bol = s.text.bol(pos);
    s.text
        .char_at(bol)
        .is_some_and(|c| c.is_alphanumeric() || c == '_')
}
