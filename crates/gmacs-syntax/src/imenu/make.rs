//! Makefiles, as make-mode indexes them: a `Dependencies` menu with each
//! rule, named by what's before its colon, and a `Macro Assignment` menu
//! with each variable assigned. make-mode also takes the `.c` of a
//! substitution reference like `$(SRCS:.c=.o)` for a variable; gmacs
//! doesn't.

use tree_sitter::Node;

use crate::Structure;

use super::Entry;
use super::generic::Menus;

const RULE: usize = 0;
const VARIABLE: usize = 1;

pub fn index(s: &Structure) -> Vec<Entry> {
    let mut menus = Menus::new(&[Some("Dependencies"), Some("Macro Assignment")]);
    if let Some(tree) = s.tree {
        visit(s, tree.root_node(), &mut menus);
    }
    menus.finish()
}

fn visit(s: &Structure, node: Node, menus: &mut Menus) {
    match node.kind() {
        "rule" if s.text.bol(node.start_byte()) == node.start_byte() => {
            if let Some(targets) = node.named_child(0).filter(|t| t.kind() == "targets") {
                // The text up to the colon after the targets.
                let line_end = s.text.eol(node.start_byte());
                let tail = s.text.slice_string(targets.end_byte()..line_end);
                if let Some(colon) = tail.find(':') {
                    let end = targets.end_byte() + colon;
                    let name = s.text.slice_string(node.start_byte()..end);
                    menus.add(s, RULE, name, node.start_byte());
                }
            }
        }
        "variable_assignment" | "shell_assignment" => {
            if let Some(name) = node.child_by_field_name("name") {
                let n = s.text.slice_string(name.byte_range());
                menus.add(s, VARIABLE, n, name.start_byte());
            }
        }
        _ => {}
    }
    let mut cur = node.walk();
    for child in node.named_children(&mut cur) {
        visit(s, child, menus);
    }
}
