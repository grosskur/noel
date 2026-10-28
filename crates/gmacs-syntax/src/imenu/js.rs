//! JavaScript, as js-mode indexes it, outside function bodies:
//!
//! - a function declaration, by its name;
//! - a `function` expression (not an arrow function), by its own name, or
//!   the variable or property it's assigned to, or the parts of a dotted
//!   name assigned to (`a.b = function` is `b` in a menu `a`), or else
//!   `[unknown N]`, numbered from the last one;
//! - the property functions of `X.prototype = {...}`, in a menu `X` with
//!   the function `X` itself.
//!
//! Classes, methods and arrow functions aren't indexed, nor are functions
//! assigned to `X.prototype.m`. js-mode names a function assigned with
//! `let` or `const` `[unknown N]`; gmacs names it as it does with `var`.

use tree_sitter::Node;

use crate::Structure;

use super::Entry;

/// A function found: its name, as the parts of a dotted name, where it is,
/// and, for an anonymous one, `None` until it is numbered.
struct Found {
    path: Vec<String>,
    pos: usize,
}

pub fn index(s: &Structure) -> Vec<Entry> {
    let Some(tree) = s.tree else {
        return Vec::new();
    };
    let mut found = Vec::new();
    visit(s, tree.root_node(), &mut found);
    // `X.prototype = {...}` puts the function `X` in the menu `X`.
    let classes: Vec<String> = found
        .iter()
        .filter(|f| f.path.len() == 2)
        .map(|f| f.path[0].clone())
        .collect();
    for f in &mut found {
        if f.path.len() == 1 && classes.contains(&f.path[0]) {
            let name = f.path[0].clone();
            f.path.insert(0, name);
        }
    }
    found.sort_by_key(|f| f.pos);
    let unknowns = found.iter().filter(|f| f.path.is_empty()).count();
    let mut n = unknowns;
    let mut out: Vec<Entry> = Vec::new();
    for f in found {
        let path = if f.path.is_empty() {
            n -= 1;
            vec![format!("[unknown {n}]")]
        } else {
            f.path
        };
        insert(&mut out, &path, f.pos);
    }
    out
}

/// Adds an item named by `path`'s last part, in the menus its other parts
/// name, made if need be.
fn insert(entries: &mut Vec<Entry>, path: &[String], pos: usize) {
    match path {
        [name] => entries.push(Entry::Item(name.clone(), pos)),
        [menu, rest @ ..] => {
            let i = match entries
                .iter()
                .position(|e| matches!(e, Entry::Menu(n, _) if n == menu))
            {
                Some(i) => i,
                None => {
                    entries.push(Entry::Menu(menu.clone(), Vec::new()));
                    entries.len() - 1
                }
            };
            if let Entry::Menu(_, items) = &mut entries[i] {
                insert(items, rest, pos);
            }
        }
        [] => {}
    }
}

fn text(s: &Structure, n: Node) -> String {
    s.text.slice_string(n.byte_range())
}

fn visit(s: &Structure, node: Node, found: &mut Vec<Found>) {
    match node.kind() {
        "function_declaration" | "generator_function_declaration" => {
            if let Some(name) = node.child_by_field_name("name") {
                found.push(Found {
                    path: vec![text(s, name)],
                    pos: node.start_byte(),
                });
            }
            return;
        }
        "function_expression" | "function" | "generator_function" => {
            found.extend(function_expression(s, node));
            return;
        }
        "arrow_function" | "method_definition" | "class_body" => return,
        _ => {}
    }
    let mut cur = node.walk();
    for child in node.named_children(&mut cur) {
        visit(s, child, found);
    }
}

/// How js-mode names a function expression.
fn function_expression(s: &Structure, f: Node) -> Option<Found> {
    if let Some(name) = f.child_by_field_name("name") {
        return Some(Found {
            path: vec![text(s, name)],
            pos: f.start_byte(),
        });
    }
    let parent = f.parent()?;
    match parent.kind() {
        "variable_declarator" if parent.child_by_field_name("value") == Some(f) => {
            let name = parent.child_by_field_name("name")?;
            if name.kind() == "identifier" {
                return Some(Found {
                    path: vec![text(s, name)],
                    pos: name.start_byte(),
                });
            }
        }
        "assignment_expression" if parent.child_by_field_name("right") == Some(f) => {
            let left = parent.child_by_field_name("left")?;
            let path = dotted(s, left)?;
            // `X.prototype.m = function` isn't indexed.
            if path.len() > 2 && path[path.len() - 2] == "prototype" {
                return None;
            }
            return Some(Found {
                path,
                pos: left.start_byte(),
            });
        }
        "pair" if parent.child_by_field_name("value") == Some(f) => {
            let key = parent.child_by_field_name("key")?;
            let object = parent.parent()?;
            let holder = object.parent();
            // In the object of `X.prototype = {...}`: a method of `X`.
            if let Some(h) = holder
                && h.kind() == "assignment_expression"
                && let Some(left) = h.child_by_field_name("left")
                && let Some(path) = dotted(s, left)
                && path.len() == 2
                && path[1] == "prototype"
            {
                return Some(Found {
                    path: vec![path[0].clone(), key_name(s, key)],
                    pos: parent.start_byte(),
                });
            }
            // In an object that is a `prototype` property's value: unknown.
            let under_prototype = holder.is_some_and(|h| {
                h.kind() == "pair"
                    && h.child_by_field_name("key")
                        .is_some_and(|k| key_name(s, k) == "prototype")
            });
            if !under_prototype {
                return Some(Found {
                    path: vec![key_name(s, key)],
                    pos: parent.start_byte(),
                });
            }
        }
        _ => {}
    }
    Some(Found {
        path: Vec::new(),
        pos: f.start_byte(),
    })
}

/// A property key without its quotes.
fn key_name(s: &Structure, key: Node) -> String {
    let t = text(s, key);
    t.trim_matches(|c| c == '"' || c == '\'').to_string()
}

/// The parts of a dotted name: `a.b.c`, or an identifier.
fn dotted(s: &Structure, n: Node) -> Option<Vec<String>> {
    match n.kind() {
        "identifier" => Some(vec![text(s, n)]),
        "member_expression" => {
            let mut path = dotted(s, n.child_by_field_name("object")?)?;
            path.push(text(s, n.child_by_field_name("property")?));
            Some(path)
        }
        _ => None,
    }
}
