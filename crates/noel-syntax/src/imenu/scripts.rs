//! Ruby's flat, qualified names and the grouped PHP and Elixir indexes.

use tree_sitter::Node;

use super::Entry;
use super::treesit::{self, DEPTH, Setting, always, field, index, sparse};
use crate::{Lang, Structure};

/// An instance method has a # between its owner and its name. A
/// singleton method has a dot and a nested class has two colons.
pub fn ruby(s: &Structure) -> Vec<Entry> {
    let Some(tree) = s.tree else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut pending = sparse(tree.root_node(), Lang::Ruby.info().defuns, DEPTH);
    pending.reverse();
    while let Some(item) = pending.pop() {
        let n = item.node;
        let mut names = crate::up::ancestors(tree.root_node(), n)
            .filter(|p| matches!(p.kind(), "module" | "class" | "singleton_class"))
            .map(|p| field(s, p, "name").unwrap_or_default())
            .collect::<Vec<_>>();
        names.reverse();
        let mut name = names.join("::");
        if let Some(local) = field(s, n, "name") {
            if !name.is_empty() {
                name.push_str(match n.kind() {
                    "method" => "#",
                    "singleton_method" => ".",
                    _ => "::",
                });
            }
            name.push_str(&local);
        }
        if !name.is_empty() {
            out.push(Entry::Item(name, n.start_byte()));
        }
        pending.extend(item.children.into_iter().rev());
    }
    out
}

fn php_name(s: &Structure, n: Node) -> Option<String> {
    let local = match n.kind() {
        "variable_name" => s.text.slice_string(n.byte_range()),
        "const_element" => s.text.slice_string(n.named_child(0)?.byte_range()),
        _ => field(s, n, "name")?,
    };
    let mut name = String::new();
    for owner in crate::up::ancestors(s.tree?.root_node(), n)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let suffix = match owner.kind() {
            "class_declaration" | "enum_declaration" | "trait_declaration" => "::",
            "interface_declaration" => "\\",
            "method_declaration" | "function_definition" => "()::",
            _ => continue,
        };
        if let Some(part) = field(s, owner, "name") {
            name.push_str(&part);
            name.push_str(suffix);
        }
    }
    name.push_str(&local);
    Some(name)
}

/// Like MHTML, each parser has an index. Omit empty menus.
pub fn php(s: &Structure) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut items = Vec::new();
    for (title, kinds) in [
        ("Class", &["class_declaration"][..]),
        ("Enum", &["enum_declaration"]),
        ("Function", &["function_definition"]),
        ("Interface", &["interface_declaration"]),
        ("Method", &["method_declaration"]),
        ("Namespace", &["namespace_definition"]),
        ("Trait", &["trait_declaration"]),
        ("Variable", &["variable_name"]),
        ("Constant", &["const_element"]),
    ] {
        items.extend(index(
            s,
            &[Setting {
                title: Some(title),
                types: kinds,
                keep: always,
                name: php_name,
            }],
        ));
    }
    if !items.is_empty() {
        out.push(Entry::Menu("PHP".into(), items));
    }
    if let Some(page) = s.mhtml
        && let Some(html) = &page.html
    {
        let web = Structure::new(s.text, Some(html), Some(Lang::Mhtml)).with_mhtml(Some(page));
        out.extend(treesit::mhtml(&web));
    }
    out
}

pub fn elixir(s: &Structure) -> Vec<Entry> {
    let Some(tree) = s.tree else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let keep = |n: Node<'_>| crate::language::elixir_definition(s.text, n);
    for t in sparse(tree.root_node(), &["call"], DEPTH) {
        out.extend(treesit::entry_of(s, &t, &keep, elixir_name));
    }
    out
}

/// The first argument to def/defmodule names the definition. A guard
/// wraps the head of a function in a binary operator.
fn elixir_name(s: &Structure, n: Node) -> Option<String> {
    let mut head = n
        .named_children(&mut n.walk())
        .find(|c| c.kind() == "arguments")?
        .named_child(0)?;
    if head.kind() == "binary_operator" {
        head = head.child_by_field_name("left")?;
    }
    if head.kind() == "call" {
        head = head.child_by_field_name("target")?;
    }
    matches!(head.kind(), "identifier" | "alias" | "atom" | "dot")
        .then(|| s.text.slice_string(head.byte_range()))
}

pub const HEEX: &[Setting] = &[
    Setting {
        title: Some("Component"),
        types: &["component"],
        keep: always,
        name: heex_name,
    },
    Setting {
        title: Some("Slot"),
        types: &["slot"],
        keep: always,
        name: heex_name,
    },
    Setting {
        title: Some("Tag"),
        types: &["tag"],
        keep: always,
        name: heex_name,
    },
];

fn heex_name(s: &Structure, n: Node) -> Option<String> {
    let name = n.named_child(0)?.named_child(0)?;
    Some(s.text.slice_string(name.byte_range()))
}
