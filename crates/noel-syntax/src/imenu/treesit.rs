//! Indexes as the oracle Emacs's tree-sitter modes build them
//! (`treesit-simple-imenu`), for the languages whose author's mode builds
//! none: for each menu, the definitions of some node types, nested as they
//! are in the tree, each at its node's start. A definition with others
//! inside is a submenu, whose first item, named ` `, is the definition.

use tree_sitter::Node;

use crate::Structure;

use super::Entry;

/// One menu: its title, or none for items at the top; the node types it
/// lists; which of those it keeps; and how it names them.
pub struct Setting {
    pub title: Option<&'static str>,
    pub types: &'static [&'static str],
    pub keep: fn(Node) -> bool,
    pub name: fn(&Structure, Node) -> Option<String>,
}

pub fn always(_: Node) -> bool {
    true
}

/// The text of `node`'s `field` child.
pub fn field(s: &Structure, node: Node, field: &str) -> Option<String> {
    let n = node.child_by_field_name(field)?;
    Some(s.text.slice_string(n.byte_range()))
}

pub fn index(s: &Structure, settings: &[Setting]) -> Vec<Entry> {
    let Some(tree) = s.tree else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for set in settings {
        let mut entries = Vec::new();
        for t in sparse(tree.root_node(), set.types, DEPTH) {
            entries.extend(entry(s, set, &t));
        }
        if entries.is_empty() {
            continue;
        }
        match set.title {
            Some(title) => out.push(Entry::Menu(title.to_string(), entries)),
            None => out.extend(entries),
        }
    }
    out
}

/// A node of one of the types a menu lists, and those under it.
pub struct Sparse<'t> {
    pub node: Node<'t>,
    pub children: Vec<Sparse<'t>>,
}

/// How many levels under the root `sparse` looks, as Emacs's
/// `treesit-induce-sparse-tree` does (`TREESIT_RECURSION_LIMIT`).
pub const DEPTH: usize = 1000;

/// The nodes under `node` of the given types, nested as they are, down to
/// `depth` levels (`treesit-induce-sparse-tree`).
pub fn sparse<'t>(node: Node<'t>, types: &[&str], depth: usize) -> Vec<Sparse<'t>> {
    let mut out = Vec::new();
    if depth == 0 {
        return out;
    }
    let mut cur = node.walk();
    for child in node.named_children(&mut cur) {
        if types.contains(&child.kind()) {
            out.push(Sparse {
                node: child,
                children: sparse(child, types, depth - 1),
            });
        } else {
            out.extend(sparse(child, types, depth - 1));
        }
    }
    out
}

fn entry(s: &Structure, set: &Setting, t: &Sparse) -> Vec<Entry> {
    entry_of(s, t, &|n| (set.keep)(n), set.name)
}

/// The entries for `t` and what is under it, keeping the nodes `keep`
/// says and naming them with `name`.
pub(super) fn entry_of(
    s: &Structure,
    t: &Sparse,
    keep: &dyn Fn(Node) -> bool,
    name: fn(&Structure, Node) -> Option<String>,
) -> Vec<Entry> {
    let inner: Vec<Entry> = t
        .children
        .iter()
        .flat_map(|c| entry_of(s, c, keep, name))
        .collect();
    if !keep(t.node) {
        return inner;
    }
    let name = name(s, t.node).unwrap_or_else(|| "Anonymous".to_string());
    let pos = t.node.start_byte();
    if inner.is_empty() {
        return vec![Entry::Item(name, pos)];
    }
    let mut items = vec![Entry::Item(" ".to_string(), pos)];
    items.extend(inner);
    vec![Entry::Menu(name, items)]
}

// ----------------------------------------------------------------
// The languages.

/// Keep nested attribute sets as submenus, including dotted keys.
pub const NIX: &[Setting] = &[Setting {
    title: None,
    types: &["binding"],
    keep: always,
    name: |s, n| field(s, n, "attrpath"),
}];

pub const DART: &[Setting] = &[
    Setting {
        title: Some("Type"),
        types: &[
            "class_declaration",
            "enum_declaration",
            "mixin_declaration",
            "extension_declaration",
            "extension_type_declaration",
            "type_alias",
        ],
        keep: always,
        name: dart_type_name,
    },
    // Top-level functions and members have different declaration
    // wrappers. The signatures carry the names in both cases.
    Setting {
        title: Some("Function"),
        types: &[
            "function_signature",
            "getter_signature",
            "setter_signature",
            "constructor_signature",
            "constant_constructor_signature",
            "factory_constructor_signature",
            "redirecting_factory_constructor_signature",
            "primary_constructor",
        ],
        keep: always,
        name: name_field,
    },
];

fn dart_type_name(s: &Structure, node: Node) -> Option<String> {
    if let Some(n) = field(s, node, "name") {
        return Some(n);
    }
    let mut c = node.walk();
    node.named_children(&mut c)
        .find(|ch| ch.kind() == "type_identifier")
        .map(|ch| s.text.slice_string(ch.byte_range()))
}

pub const SCALA: &[Setting] = &[
    Setting {
        title: Some("Type"),
        types: &[
            "class_definition",
            "trait_definition",
            "enum_definition",
            "type_definition",
        ],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Object"),
        types: &["object_definition", "package_object"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Def"),
        types: &[
            "function_definition",
            "function_declaration",
            "given_definition",
        ],
        keep: always,
        name: name_field,
    },
];

/// TypeScript and TSX, as typescript-ts-mode and tsx-ts-mode index them:
/// namespaces, interfaces, classes, methods, functions, and the variables
/// of `const`, `let` and `var` declarations outside functions and
/// classes.
pub const TYPESCRIPT: &[Setting] = &[
    Setting {
        title: Some("Namespace"),
        types: &["internal_module"],
        keep: always,
        name: js_name,
    },
    Setting {
        title: Some("Interface"),
        types: &["interface_declaration"],
        keep: always,
        name: js_name,
    },
    Setting {
        title: Some("Class"),
        types: &["class_declaration"],
        keep: always,
        name: js_name,
    },
    Setting {
        title: Some("Method"),
        types: &["method_definition"],
        keep: always,
        name: js_name,
    },
    Setting {
        title: Some("Function"),
        types: &["function_declaration"],
        keep: always,
        name: js_name,
    },
    Setting {
        title: Some("Variable"),
        types: &["lexical_declaration", "variable_declaration"],
        keep: top_level,
        name: js_name,
    },
];

/// A declaration's name: a declaration's first variable's.
fn js_name(s: &Structure, node: Node) -> Option<String> {
    if matches!(node.kind(), "lexical_declaration" | "variable_declaration") {
        let mut cur = node.walk();
        let decl = node
            .named_children(&mut cur)
            .find(|c| c.kind() == "variable_declarator")?;
        return field(s, decl, "name");
    }
    field(s, node, "name")
}

/// Whether a node is outside functions and classes.
fn top_level(node: Node) -> bool {
    let mut p = node.parent();
    while let Some(n) = p {
        if matches!(
            n.kind(),
            "class_declaration"
                | "method_definition"
                | "function_declaration"
                | "function_expression"
        ) {
            return false;
        }
        p = n.parent();
    }
    true
}

/// Go, as go-ts-mode indexes it: functions, methods, and type
/// declarations by the kind of their first type, each named by that
/// type (a group of them only by its first).
pub const GO: &[Setting] = &[
    Setting {
        title: Some("Function"),
        types: &["function_declaration"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Method"),
        types: &["method_declaration"],
        keep: always,
        name: go_method_name,
    },
    Setting {
        title: Some("Struct"),
        types: &["type_declaration"],
        keep: |n| go_type_kind(n) == Some("struct_type"),
        name: go_type_name,
    },
    Setting {
        title: Some("Interface"),
        types: &["type_declaration"],
        keep: |n| go_type_kind(n) == Some("interface_type"),
        name: go_type_name,
    },
    Setting {
        title: Some("Type"),
        types: &["type_declaration"],
        keep: |n| {
            !matches!(
                go_type_kind(n),
                Some("struct_type" | "interface_type" | "type_alias")
            )
        },
        name: go_type_name,
    },
    Setting {
        title: Some("Alias"),
        types: &["type_declaration"],
        keep: |n| go_type_kind(n) == Some("type_alias"),
        name: go_type_name,
    },
];

/// A type declaration's first type: its spec, or alias.
fn go_first_type(n: Node) -> Option<Node> {
    let mut c = n.walk();
    n.named_children(&mut c)
        .find(|c| matches!(c.kind(), "type_spec" | "type_alias"))
}

/// What a type declaration's first type is: `type_alias`, or the kind of
/// the type a spec declares (`struct_type`, `interface_type` ...).
fn go_type_kind(n: Node<'_>) -> Option<&str> {
    let first = go_first_type(n)?;
    if first.kind() == "type_alias" {
        return Some("type_alias");
    }
    Some(first.child_by_field_name("type")?.kind())
}

fn go_type_name(s: &Structure, n: Node) -> Option<String> {
    field(s, go_first_type(n)?, "name")
}

/// A method's name after its receiver's type, without a pointer's `*`:
/// `(point).Area`.
fn go_method_name(s: &Structure, n: Node) -> Option<String> {
    let name = field(s, n, "name")?;
    let receiver = n.child_by_field_name("receiver")?;
    let mut c = receiver.walk();
    let param = receiver
        .named_children(&mut c)
        .find(|c| c.kind() == "parameter_declaration")?;
    let mut ty = param.child_by_field_name("type")?;
    while ty.kind() == "pointer_type" {
        ty = ty.named_child(0)?;
    }
    if ty.kind() == "generic_type" {
        ty = ty.child_by_field_name("type")?;
    }
    Some(format!("({}).{name}", s.text.slice_string(ty.byte_range())))
}

/// Rust, as rust-ts-mode indexes it: modules, enums, impls, type
/// aliases, structs and functions, methods among them, each kind in a
/// menu of its own.
pub const RUST: &[Setting] = &[
    Setting {
        title: Some("Module"),
        types: &["mod_item"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Enum"),
        types: &["enum_item"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Impl"),
        types: &["impl_item"],
        keep: always,
        name: rust_impl_name,
    },
    Setting {
        title: Some("Type"),
        types: &["type_item"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Struct"),
        types: &["struct_item"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Fn"),
        types: &["function_item"],
        keep: always,
        name: name_field,
    },
];

fn name_field(s: &Structure, node: Node) -> Option<String> {
    field(s, node, "name")
}

/// An impl's type, after the trait and `for` if it has one: `Foo<'a>`,
/// `fmt::Display for Y`.
fn rust_impl_name(s: &Structure, node: Node) -> Option<String> {
    let ty = field(s, node, "type")?;
    match field(s, node, "trait") {
        Some(t) => Some(format!("{t} for {ty}")),
        None => Some(ty),
    }
}

/// CMake, as cmake-ts-mode indexes it: functions and macros, each kind
/// in a menu of its own, by the first argument of the command that
/// defines them, as written; with none, the name is empty.
pub const CMAKE: &[Setting] = &[
    Setting {
        title: Some("Function"),
        types: &["function_def"],
        keep: always,
        name: cmake_name,
    },
    Setting {
        title: Some("Macro"),
        types: &["macro_def"],
        keep: always,
        name: cmake_name,
    },
];

fn cmake_name(s: &Structure, node: Node) -> Option<String> {
    let name = node
        .named_child(0)
        .and_then(|command| {
            let mut c = command.walk();
            command
                .named_children(&mut c)
                .find(|n| n.kind() == "argument_list")
        })
        .and_then(|args| args.named_child(0))
        .filter(|arg| arg.kind() == "argument");
    Some(name.map_or_else(String::new, |n| s.text.slice_string(n.byte_range())))
}

/// C#, as csharp-ts-mode indexes it: classes, interfaces, enums,
/// records, structs and methods, each kind in a menu of its own, nested
/// as they are.
pub const CSHARP: &[Setting] = &[
    Setting {
        title: Some("Class"),
        types: &["class_declaration"],
        keep: always,
        name: csharp_name,
    },
    Setting {
        title: Some("Interface"),
        types: &["interface_declaration"],
        keep: always,
        name: csharp_name,
    },
    Setting {
        title: Some("Enum"),
        types: &["enum_declaration"],
        keep: always,
        name: csharp_name,
    },
    Setting {
        title: Some("Record"),
        types: &["record_declaration"],
        keep: always,
        name: csharp_name,
    },
    Setting {
        title: Some("Struct"),
        types: &["struct_declaration"],
        keep: always,
        name: csharp_name,
    },
    Setting {
        title: Some("Method"),
        types: &["method_declaration"],
        keep: always,
        name: csharp_name,
    },
];

fn csharp_name(s: &Structure, node: Node) -> Option<String> {
    field(s, node, "name")
}

/// Lua, as lua-ts-mode indexes it: in `Requires`, each call of
/// `require`; in `Variables`, each `local` declaration, by its first
/// name; and at the top, the functions that have a name, a table's
/// fields that are functions among them.
pub fn lua(s: &Structure) -> Vec<Entry> {
    let Some(tree) = s.tree else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let requires: Vec<Entry> = sparse(tree.root_node(), &["function_call"], DEPTH)
        .iter()
        .flat_map(|t| entry_of(s, t, &|n| lua_require(s, n), lua_require_name))
        .collect();
    if !requires.is_empty() {
        out.push(Entry::Menu("Requires".to_string(), requires));
    }
    out.extend(index(s, LUA));
    out
}

const LUA: &[Setting] = &[
    Setting {
        title: Some("Variables"),
        types: &["variable_declaration"],
        keep: always,
        name: lua_name,
    },
    Setting {
        title: None,
        types: &["field", "function_declaration"],
        keep: |n| match n.kind() {
            "function_declaration" => true,
            _ => lua_function_field(n) && n.child_by_field_name("name").is_some(),
        },
        name: lua_name,
    },
];

/// Whether a table's field holds a function.
fn lua_function_field(n: Node) -> bool {
    n.child_by_field_name("value")
        .is_some_and(|v| v.kind() == "function_definition")
}

/// A call whose callee is `require` by name.
fn lua_require(s: &Structure, n: Node) -> bool {
    field(s, n, "name").is_some_and(|name| name == "require")
}

/// What a `require` is listed as: the first name it is assigned to, if
/// it is among an assignment's values, else the text of the first
/// string in it. One that is returned, or that names no string, has no
/// name.
fn lua_require_name(s: &Structure, n: Node) -> Option<String> {
    let parent = n.parent()?;
    if parent.kind() == "expression_list" {
        return field(s, parent.parent()?, "name");
    }
    fn string_content(n: Node) -> Option<Node> {
        if n.kind() == "string_content" {
            return Some(n);
        }
        let mut c = n.walk();
        n.named_children(&mut c).find_map(string_content)
    }
    let content = string_content(n)?;
    Some(s.text.slice_string(content.byte_range()))
}

/// lua-ts-mode's name for a definition: a function's name as written
/// (`M.f`, `M:method`), a declaration's first variable, and the name of
/// a table's field that holds a function.
fn lua_name(s: &Structure, n: Node) -> Option<String> {
    match n.kind() {
        "variable_declaration" => field(s, n, "name").or_else(|| {
            let mut c = n.walk();
            let assignment = n
                .named_children(&mut c)
                .find(|a| a.kind() == "assignment_statement")?;
            field(s, assignment, "name")
        }),
        "field" if !lua_function_field(n) => None,
        _ => field(s, n, "name"),
    }
}

/// Zig, which no Emacs mode indexes, after rust-ts-mode's index: the
/// declarations of structs, enums and unions, then functions and tests,
/// each kind in a menu of its own, nested as they are.
pub const ZIG: &[Setting] = &[
    Setting {
        title: Some("Struct"),
        types: &["variable_declaration"],
        keep: |n| zig_container(n, "struct_declaration"),
        name: zig_declared,
    },
    Setting {
        title: Some("Enum"),
        types: &["variable_declaration"],
        keep: |n| zig_container(n, "enum_declaration"),
        name: zig_declared,
    },
    Setting {
        title: Some("Union"),
        types: &["variable_declaration"],
        keep: |n| zig_container(n, "union_declaration"),
        name: zig_declared,
    },
    Setting {
        title: Some("Fn"),
        types: &["function_declaration"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Test"),
        types: &["test_declaration"],
        keep: always,
        name: zig_test_name,
    },
];

/// Whether a declaration's value is a container of `kind`.
fn zig_container(node: Node, kind: &str) -> bool {
    let mut c = node.walk();
    node.named_children(&mut c).any(|v| v.kind() == kind)
}

/// The name a declaration declares: its first identifier.
fn zig_declared(s: &Structure, node: Node) -> Option<String> {
    let mut c = node.walk();
    let name = node
        .named_children(&mut c)
        .find(|n| n.kind() == "identifier")?;
    Some(s.text.slice_string(name.byte_range()))
}

/// A test's name, without its quotes.
fn zig_test_name(s: &Structure, node: Node) -> Option<String> {
    let mut c = node.walk();
    let name = node
        .named_children(&mut c)
        .find(|n| matches!(n.kind(), "string" | "identifier"))?;
    let text = s.text.slice_string(name.byte_range());
    let text = text.strip_prefix('"').unwrap_or(&text);
    Some(text.strip_suffix('"').unwrap_or(text).to_string())
}

/// Kotlin, which no built-in Emacs mode indexes: classes, interfaces,
/// enums, objects (including companion objects), type aliases, and
/// functions (including extension functions with their receiver type),
/// nested as they are declared.
pub const KOTLIN: &[Setting] = &[
    Setting {
        title: Some("Class"),
        types: &["class_declaration"],
        keep: kotlin_is_class,
        name: name_field,
    },
    Setting {
        title: Some("Interface"),
        types: &["class_declaration"],
        keep: kotlin_is_interface,
        name: name_field,
    },
    Setting {
        title: Some("Enum"),
        types: &["class_declaration"],
        keep: kotlin_is_enum,
        name: name_field,
    },
    Setting {
        title: Some("Object"),
        types: &["object_declaration", "companion_object"],
        keep: always,
        name: kotlin_object_name,
    },
    Setting {
        title: Some("Type"),
        types: &["type_alias"],
        keep: always,
        name: kotlin_type_alias_name,
    },
    Setting {
        title: Some("Function"),
        types: &["function_declaration"],
        keep: always,
        name: kotlin_function_name,
    },
];

fn kotlin_is_interface(n: Node) -> bool {
    let mut c = n.walk();
    n.children(&mut c)
        .any(|ch| !ch.is_named() && ch.kind() == "interface")
}

fn kotlin_is_enum(n: Node) -> bool {
    let mut c = n.walk();
    let Some(mods) = n.named_children(&mut c).find(|ch| ch.kind() == "modifiers") else {
        return false;
    };
    let mut mc = mods.walk();
    mods.named_children(&mut mc)
        .any(|m| m.kind() == "class_modifier" && m.child(0).is_some_and(|t| t.kind() == "enum"))
}

fn kotlin_is_class(n: Node) -> bool {
    !kotlin_is_interface(n) && !kotlin_is_enum(n)
}

fn kotlin_object_name(s: &Structure, node: Node) -> Option<String> {
    if let Some(name) = field(s, node, "name") {
        return Some(name);
    }
    (node.kind() == "companion_object").then(|| "companion".to_string())
}

fn kotlin_type_alias_name(s: &Structure, node: Node) -> Option<String> {
    field(s, node, "type")
}

/// A Kotlin function's name, prefixed with its receiver type when it is
/// an extension function (`String.truncate`).
fn kotlin_function_name(s: &Structure, node: Node) -> Option<String> {
    let name_node = node.child_by_field_name("name")?;
    let name = s.text.slice_string(name_node.byte_range());
    let mut c = node.walk();
    let receiver = node
        .named_children(&mut c)
        .take_while(|ch| ch.start_byte() < name_node.start_byte())
        .find(|ch| {
            matches!(
                ch.kind(),
                "user_type" | "nullable_type" | "parenthesized_type"
            )
        });
    match receiver {
        Some(r) => Some(format!("{}.{name}", s.text.slice_string(r.byte_range()))),
        None => Some(name),
    }
}

/// Swift, which no Emacs mode indexes: classes, structs, enums, actors,
/// extensions, protocols, functions (including initializers,
/// deinitializers, subscripts and macros) and typealiases, nested as
/// the declarations are.
pub const SWIFT: &[Setting] = &[
    Setting {
        title: Some("Class"),
        types: &["class_declaration"],
        keep: |n| swift_decl_kind(n, "class"),
        name: name_field,
    },
    Setting {
        title: Some("Struct"),
        types: &["class_declaration"],
        keep: |n| swift_decl_kind(n, "struct"),
        name: name_field,
    },
    Setting {
        title: Some("Enum"),
        types: &["class_declaration"],
        keep: |n| swift_decl_kind(n, "enum"),
        name: name_field,
    },
    Setting {
        title: Some("Actor"),
        types: &["class_declaration"],
        keep: |n| swift_decl_kind(n, "actor"),
        name: name_field,
    },
    Setting {
        title: Some("Extension"),
        types: &["class_declaration"],
        keep: |n| swift_decl_kind(n, "extension"),
        name: name_field,
    },
    Setting {
        title: Some("Protocol"),
        types: &["protocol_declaration"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Func"),
        types: &[
            "function_declaration",
            "protocol_function_declaration",
            "init_declaration",
            "deinit_declaration",
            "subscript_declaration",
            "macro_declaration",
        ],
        keep: always,
        name: swift_func_name,
    },
    Setting {
        title: Some("Typealias"),
        types: &["typealias_declaration"],
        keep: always,
        name: name_field,
    },
];

/// Whether a Swift `class_declaration` has `declaration_kind` equal to `kind`.
fn swift_decl_kind(node: Node, kind: &str) -> bool {
    node.child_by_field_name("declaration_kind")
        .is_some_and(|k| k.kind() == kind)
}

/// The display name of a Swift callable declaration: `func`/`macro` by
/// identifier, `init`/`init?`/`init!` with failable suffix, `deinit`,
/// or `subscript`.
fn swift_func_name(s: &Structure, node: Node) -> Option<String> {
    match node.kind() {
        "init_declaration" => {
            let mut c = node.walk();
            let suffix = node
                .children(&mut c)
                .find(|k| k.kind() == "?" || k.kind() == "bang")
                .map(|k| if k.kind() == "bang" { "!" } else { "?" })
                .unwrap_or("");
            Some(format!("init{suffix}"))
        }
        "deinit_declaration" => Some("deinit".to_string()),
        "subscript_declaration" => Some("subscript".to_string()),
        "macro_declaration" => {
            let mut c = node.walk();
            let id = node
                .named_children(&mut c)
                .find(|k| k.kind() == "simple_identifier")?;
            Some(s.text.slice_string(id.byte_range()))
        }
        _ => name_field(s, node),
    }
}

/// JSON, as json-ts-mode indexes it: every key, at the top, nested as the
/// objects are.
pub const JSON: &[Setting] = &[Setting {
    title: None,
    types: &["pair"],
    keep: always,
    name: json_key,
}];

fn json_key(s: &Structure, node: Node) -> Option<String> {
    let key = field(s, node, "key")?;
    let key = key.strip_prefix('"').unwrap_or(&key);
    Some(key.strip_suffix('"').unwrap_or(key).to_string())
}

/// YAML, as yaml-ts-mode indexes it: every key of a block mapping, nested
/// as the mappings are, by its text as written.
pub const YAML: &[Setting] = &[Setting {
    title: None,
    types: &["block_mapping_pair"],
    keep: always,
    name: |s, n| field(s, n, "key"),
}];

/// TOML, as toml-ts-mode indexes it: tables and arrays of tables, by
/// their keys.
pub const TOML: &[Setting] = &[
    Setting {
        title: Some("Header"),
        types: &["table"],
        keep: always,
        name: toml_key,
    },
    Setting {
        title: Some("Array"),
        types: &["table_array_element"],
        keep: always,
        name: toml_key,
    },
];

fn toml_key(s: &Structure, n: Node) -> Option<String> {
    let mut c = n.walk();
    let key = n
        .named_children(&mut c)
        .find(|c| matches!(c.kind(), "bare_key" | "dotted_key" | "quoted_key"))?;
    Some(s.text.slice_string(key.byte_range()))
}

/// Shell scripts, as bash-ts-mode indexes them: the functions.
pub const BASH: &[Setting] = &[Setting {
    title: None,
    types: &["function_definition"],
    keep: always,
    name: name_field,
}];

/// C, as c-ts-mode indexes it: enums and structs where they are
/// declared (not in a typedef), variables declared at the top, and
/// functions.
pub const C: &[Setting] = &[
    Setting {
        title: Some("Enum"),
        types: &["enum_specifier"],
        keep: c_declared,
        name: name_field,
    },
    Setting {
        title: Some("Struct"),
        types: &["struct_specifier"],
        keep: c_declared,
        name: name_field,
    },
    Setting {
        title: Some("Variable"),
        types: &["declaration"],
        keep: |n| {
            n.parent().is_some_and(|p| p.kind() == "translation_unit")
                && c_declarator(n).is_some_and(|d| d.kind() != "function_declarator")
        },
        name: |s, n| c_name(s, c_declarator(n)?),
    },
    Setting {
        title: Some("Function"),
        types: &["function_definition"],
        keep: always,
        name: |s, n| c_name(s, n.child_by_field_name("declarator")?),
    },
];

/// C++, as c++-ts-mode indexes it with c-ts-mode's settings: enums,
/// structs, unions and variables declared outside everything else, a
/// namespace included; every function defined, a method too; and
/// classes, each with the functions defined in it. A function is named
/// by its declarator's name, with the scopes written before it
/// (`Task::run`), so an operator or a destructor defined in its class
/// has none, and is `Anonymous`.
pub const CPP: &[Setting] = &[
    Setting {
        title: Some("Enum"),
        types: &["enum_specifier"],
        keep: cpp_top_level,
        name: name_field,
    },
    Setting {
        title: Some("Struct"),
        types: &["struct_specifier"],
        keep: cpp_top_level,
        name: name_field,
    },
    Setting {
        title: Some("Union"),
        types: &["union_specifier"],
        keep: cpp_top_level,
        name: name_field,
    },
    Setting {
        title: Some("Variable"),
        types: &["declaration"],
        // One that declares a pointer to a function, or a function
        // that returns one, counts: its declarator is the pointer's.
        keep: |n| {
            cpp_top_level(n)
                && n.child_by_field_name("declarator")
                    .is_none_or(|d| d.kind() != "function_declarator")
        },
        name: cpp_declared,
    },
    Setting {
        title: Some("Function"),
        types: &["function_definition"],
        keep: always,
        name: cpp_declared,
    },
    Setting {
        title: Some("Class"),
        types: &["class_specifier", "function_definition"],
        keep: |n| {
            n.kind() == "class_specifier" || {
                let mut up = n.parent();
                while let Some(p) = up.filter(|p| !p.kind().contains("class_specifier")) {
                    up = p.parent();
                }
                up.is_some()
            }
        },
        name: |s, n| match n.kind() {
            "class_specifier" => name_field(s, n),
            _ => cpp_declared(s, n),
        },
    },
];

/// Whether a node is outside every function, typedef, struct, enum and
/// union, and every kind with `declaration` in its name: the list of
/// them a namespace or `extern "C"` holds, a template's, a class's
/// fields.
fn cpp_top_level(n: Node) -> bool {
    let mut up = n.parent();
    while let Some(p) = up {
        if [
            "function_definition",
            "type_definition",
            "struct_specifier",
            "enum_specifier",
            "union_specifier",
            "declaration",
        ]
        .iter()
        .any(|k| p.kind().contains(k))
        {
            return false;
        }
        up = p.parent();
    }
    true
}

/// The name a declaration's or a function's declarator declares, as
/// c-ts-mode finds it: through pointers, references, arrays, functions,
/// parentheses and attributes to an identifier, or to a qualified name,
/// which is taken whole.
fn cpp_declared(s: &Structure, n: Node) -> Option<String> {
    let mut d = n.child_by_field_name("declarator")?;
    loop {
        d = match d.kind() {
            "attributed_declarator" | "parenthesized_declarator" => d.named_child(0)?,
            "pointer_declarator" | "reference_declarator" => {
                d.child(d.child_count().checked_sub(1)?)?
            }
            "function_declarator" | "array_declarator" | "init_declarator" => {
                d.child_by_field_name("declarator")?
            }
            "qualified_identifier" | "identifier" | "field_identifier" => {
                return Some(s.text.slice_string(d.byte_range()));
            }
            _ => return None,
        };
    }
}

/// Java, as java-ts-mode indexes it: classes, interfaces, records (in a
/// menu it titles "Enum") and methods, each by its name.
pub const JAVA: &[Setting] = &[
    Setting {
        title: Some("Class"),
        types: &["class_declaration"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Interface"),
        types: &["interface_declaration"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Enum"),
        types: &["record_declaration"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Method"),
        types: &["method_declaration"],
        keep: always,
        name: name_field,
    },
];

/// Whether an enum or struct is declared outside functions, fields,
/// typedefs and parameters: with its body, or on its own, as `struct
/// node;` is, not where it is only the type of a variable.
fn c_declared(n: Node) -> bool {
    if let Some(d) = n.parent().filter(|d| d.kind() == "declaration")
        && n.child_by_field_name("body").is_none()
        && d.child_by_field_name("declarator").is_some()
    {
        return false;
    }
    let mut p = n.parent();
    while let Some(x) = p {
        if matches!(
            x.kind(),
            "function_definition"
                | "compound_statement"
                | "field_declaration_list"
                | "type_definition"
                | "parameter_declaration"
        ) {
            return false;
        }
        p = x.parent();
    }
    true
}

/// A declaration's first declarator, through an initializer.
fn c_declarator(n: Node) -> Option<Node> {
    let d = n.child_by_field_name("declarator")?;
    if d.kind() == "init_declarator" {
        return d.child_by_field_name("declarator");
    }
    Some(d)
}

/// The name a declarator declares, through pointers, arrays, functions
/// and parentheses.
fn c_name(s: &Structure, mut d: Node) -> Option<String> {
    loop {
        match d.kind() {
            "identifier" | "field_identifier" | "type_identifier" => {
                return Some(s.text.slice_string(d.byte_range()));
            }
            "parenthesized_declarator" => d = d.named_child(0)?,
            _ => d = d.child_by_field_name("declarator")?,
        }
    }
}

/// Dockerfiles, as dockerfile-ts-mode indexes them: a `Stage` menu with
/// each `FROM`, named by its `AS` name or else its image.
pub const DOCKERFILE: &[Setting] = &[Setting {
    title: Some("Stage"),
    types: &["from_instruction"],
    keep: always,
    name: stage_name,
}];

fn stage_name(s: &Structure, node: Node) -> Option<String> {
    let n = node.child_by_field_name("as").or_else(|| node.child(1))?;
    Some(s.text.slice_string(n.byte_range()))
}

/// Protocol buffers, which have no index in Emacs, in the style of its
/// tree-sitter modes: messages, nested as they are, enums, and services
/// with their RPCs.
pub const PROTO: &[Setting] = &[
    Setting {
        title: Some("Message"),
        types: &["message"],
        keep: always,
        name: proto_name,
    },
    Setting {
        title: Some("Enum"),
        types: &["enum"],
        keep: always,
        name: proto_name,
    },
    Setting {
        title: Some("Service"),
        types: &["service", "rpc"],
        keep: always,
        name: proto_name,
    },
];

/// The name child of a message, enum, service or RPC.
fn proto_name(s: &Structure, node: Node) -> Option<String> {
    let mut cur = node.walk();
    let name = node
        .named_children(&mut cur)
        .find(|c| c.kind().ends_with("_name"))?;
    Some(s.text.slice_string(name.byte_range()))
}

/// Starlark, which the author's bazel-mode doesn't index, as
/// python-ts-mode indexes Python: `NAME (def)` for each function, at its
/// node's start; one with functions inside is a submenu `NAME (def)...`,
/// whose first item, `*function definition*`, is the function.
pub fn starlark(s: &Structure) -> Vec<Entry> {
    let Some(tree) = s.tree else {
        return Vec::new();
    };
    sparse(tree.root_node(), &["function_definition"], DEPTH)
        .iter()
        .flat_map(|t| python_ts_entry(s, t))
        .collect()
}

fn python_ts_entry(s: &Structure, t: &Sparse) -> Vec<Entry> {
    let inner: Vec<Entry> = t
        .children
        .iter()
        .flat_map(|c| python_ts_entry(s, c))
        .collect();
    let kind = if t.node.kind() == "class_definition" {
        "class"
    } else {
        "def"
    };
    let name = field(s, t.node, "name").unwrap_or_else(|| "Anonymous".to_string());
    let pos = t.node.start_byte();
    if inner.is_empty() {
        return vec![Entry::Item(format!("{name} ({kind})"), pos)];
    }
    let jump = if kind == "class" {
        "*class definition*"
    } else {
        "*function definition*"
    };
    let mut items = vec![Entry::Item(jump.to_string(), pos)];
    items.extend(inner);
    vec![Entry::Menu(format!("{name} ({kind})..."), items)]
}

/// Markdown, as markdown-ts-mode indexes it: its ATX headings, each named
/// by its line, `#`s and all, and its code blocks with something after
/// their language, named `LANGUAGE: TEXT`.
pub const MARKDOWN: &[Setting] = &[
    Setting {
        title: Some("Headings"),
        types: &["inline"],
        keep: |n| n.parent().is_some_and(|p| p.kind() == "atx_heading"),
        name: heading_name,
    },
    Setting {
        title: Some("Code Blocks"),
        types: &["info_string"],
        keep: |n| language_child(n).is_some_and(|l| l.end_byte() < n.end_byte()),
        name: code_block_name,
    },
];

fn language_child(n: Node) -> Option<Node> {
    let mut c = n.walk();
    n.named_children(&mut c).find(|c| c.kind() == "language")
}

/// A heading's first line without spaces around it.
fn heading_name(s: &Structure, node: Node) -> Option<String> {
    let heading = node.parent()?;
    let text = s.text.slice_string(heading.byte_range());
    text.split('\n')
        .map(|l| l.trim_matches(' '))
        .find(|l| !l.is_empty())
        .map(str::to_string)
}

fn code_block_name(s: &Structure, node: Node) -> Option<String> {
    let lang = language_child(node)?;
    let name = s.text.slice_string(lang.byte_range());
    let desc = s.text.slice_string(lang.end_byte()..node.end_byte());
    Some(format!("{name}: {}", desc.trim()))
}

/// CSS, as `css-ts-mode` indexes it: rulesets, `@media`, `@keyframes`,
/// keyframe blocks and `@supports` statements nested at the top level.
pub const CSS: &[Setting] = &[Setting {
    title: None,
    types: &[
        "rule_set",
        "media_statement",
        "keyframes_statement",
        "keyframe_block",
        "supports_statement",
    ],
    keep: always,
    name: css_name,
}];

fn css_name(s: &Structure, node: Node) -> Option<String> {
    match node.kind() {
        "rule_set" | "keyframe_block" => {
            let first = node.child(0)?;
            Some(s.text.slice_string(first.byte_range()))
        }
        "media_statement"
        | "keyframes_statement"
        | "supports_statement"
        | "container_statement" => {
            let block = node.child(node.child_count().checked_sub(1)?)?;
            let text = s.text.slice_string(node.start_byte()..block.start_byte());
            Some(text.trim().to_string())
        }
        _ => None,
    }
}

/// HTML, as `html-ts-mode` indexes it: elements (`element`,
/// `script_element`, `style_element`), nested as they are, each named by
/// its opening `tag_name`.
pub const HTML: &[Setting] = &[Setting {
    title: None,
    types: &[
        "element",
        "template_element",
        "script_element",
        "style_element",
    ],
    keep: always,
    name: html_name,
}];

fn html_name(s: &Structure, node: Node) -> Option<String> {
    fn find_tag(node: Node, depth: usize) -> Option<Node> {
        if node.kind() == "tag_name" {
            return Some(node);
        }
        if depth == 0 {
            return None;
        }
        let mut c = node.walk();
        for ch in node.children(&mut c) {
            if let Some(found) = find_tag(ch, depth - 1) {
                return Some(found);
            }
        }
        None
    }
    let tag = find_tag(node, 2)?;
    Some(s.text.slice_string(tag.byte_range()))
}

/// XML and SVG: elements nested as in the document, named by their tag name.
pub const XML: &[Setting] = &[Setting {
    title: None,
    types: &["element"],
    keep: always,
    name: xml_name,
}];

fn xml_name(s: &Structure, node: Node) -> Option<String> {
    let mut c = node.walk();
    let tag = node
        .named_children(&mut c)
        .find(|ch| matches!(ch.kind(), "STag" | "EmptyElemTag"))?;
    let mut tc = tag.walk();
    let name = tag.named_children(&mut tc).find(|ch| ch.kind() == "Name")?;
    Some(s.text.slice_string(name.byte_range()))
}

/// GraphQL schemas and operations: types, directives, operations, fragments, and schemas.
pub const GRAPHQL: &[Setting] = &[
    Setting {
        title: Some("Type"),
        types: &[
            "object_type_definition",
            "interface_type_definition",
            "union_type_definition",
            "enum_type_definition",
            "input_object_type_definition",
            "scalar_type_definition",
            "object_type_extension",
            "interface_type_extension",
            "union_type_extension",
            "enum_type_extension",
            "input_object_type_extension",
            "scalar_type_extension",
        ],
        keep: always,
        name: graphql_name,
    },
    Setting {
        title: Some("Directive"),
        types: &["directive_definition"],
        keep: always,
        name: |s, n| graphql_name(s, n).map(|name| format!("@{name}")),
    },
    Setting {
        title: Some("Operation"),
        types: &["operation_definition"],
        keep: always,
        name: graphql_operation_name,
    },
    Setting {
        title: Some("Fragment"),
        types: &["fragment_definition"],
        keep: always,
        name: graphql_fragment_name,
    },
    Setting {
        title: Some("Schema"),
        types: &["schema_definition", "schema_extension"],
        keep: always,
        name: |_, _| Some("schema".to_string()),
    },
];

fn graphql_name(s: &Structure, node: Node) -> Option<String> {
    let mut c = node.walk();
    let name = node.named_children(&mut c).find(|ch| ch.kind() == "name")?;
    Some(s.text.slice_string(name.byte_range()))
}

fn graphql_operation_name(s: &Structure, node: Node) -> Option<String> {
    if let Some(name) = graphql_name(s, node) {
        return Some(name);
    }
    let mut c = node.walk();
    let op = node
        .named_children(&mut c)
        .find(|ch| ch.kind() == "operation_type")?;
    Some(s.text.slice_string(op.byte_range()))
}

fn graphql_fragment_name(s: &Structure, node: Node) -> Option<String> {
    let mut c = node.walk();
    let frag = node
        .named_children(&mut c)
        .find(|ch| ch.kind() == "fragment_name")?;
    Some(s.text.slice_string(frag.byte_range()))
}

/// SCSS: mixins, functions, and CSS rules / at-rules nested as written.
pub const SCSS: &[Setting] = &[
    Setting {
        title: Some("Mixin"),
        types: &["mixin_statement"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: Some("Function"),
        types: &["function_statement"],
        keep: always,
        name: name_field,
    },
    Setting {
        title: None,
        types: &[
            "rule_set",
            "media_statement",
            "keyframes_statement",
            "keyframe_block",
            "supports_statement",
            "container_statement",
        ],
        keep: always,
        name: css_name,
    },
];

/// Prisma schemas: datasources, generators, models, enums, types, and views.
pub const PRISMA: &[Setting] = &[
    Setting {
        title: Some("Datasource"),
        types: &["datasource_declaration"],
        keep: always,
        name: first_identifier,
    },
    Setting {
        title: Some("Generator"),
        types: &["generator_declaration"],
        keep: always,
        name: first_identifier,
    },
    Setting {
        title: Some("Model"),
        types: &["model_declaration"],
        keep: always,
        name: first_identifier,
    },
    Setting {
        title: Some("Enum"),
        types: &["enum_declaration"],
        keep: always,
        name: first_identifier,
    },
    Setting {
        title: Some("Type"),
        types: &["type_declaration"],
        keep: always,
        name: first_identifier,
    },
    Setting {
        title: Some("View"),
        types: &["view_declaration"],
        keep: always,
        name: first_identifier,
    },
];

fn first_identifier(s: &Structure, node: Node) -> Option<String> {
    let mut c = node.walk();
    let id = node
        .named_children(&mut c)
        .find(|ch| ch.kind() == "identifier")?;
    Some(s.text.slice_string(id.byte_range()))
}

/// LaTeX documents: nested sections, macro commands, environments/theorems, and labels.
pub const LATEX: &[Setting] = &[
    Setting {
        title: Some("Section"),
        types: &[
            "part",
            "chapter",
            "section",
            "subsection",
            "subsubsection",
            "paragraph",
            "subparagraph",
        ],
        keep: always,
        name: latex_section_name,
    },
    Setting {
        title: Some("Command"),
        types: &[
            "new_command_definition",
            "old_command_definition",
            "let_command_definition",
        ],
        keep: always,
        name: latex_command_name,
    },
    Setting {
        title: Some("Environment"),
        types: &["environment_definition", "theorem_definition"],
        keep: always,
        name: latex_env_name,
    },
    Setting {
        title: Some("Label"),
        types: &["label_definition"],
        keep: always,
        name: latex_label_name,
    },
];

fn strip_braces(text: &str) -> String {
    let text = text.trim();
    let text = text.strip_prefix('{').unwrap_or(text);
    text.strip_suffix('}').unwrap_or(text).trim().to_string()
}

fn latex_section_name(s: &Structure, node: Node) -> Option<String> {
    let text = node.child_by_field_name("text")?;
    let name = strip_braces(&s.text.slice_string(text.byte_range()));
    (!name.is_empty()).then_some(name)
}

fn latex_command_name(s: &Structure, node: Node) -> Option<String> {
    let decl = node.child_by_field_name("declaration")?;
    let cmd = decl.child_by_field_name("command").unwrap_or(decl);
    Some(s.text.slice_string(cmd.byte_range()))
}

fn latex_env_name(s: &Structure, node: Node) -> Option<String> {
    let name = node.child_by_field_name("name")?;
    let inner = name.child_by_field_name("text").unwrap_or(name);
    let text = strip_braces(&s.text.slice_string(inner.byte_range()));
    (!text.is_empty()).then_some(text)
}

fn latex_label_name(s: &Structure, node: Node) -> Option<String> {
    let name = node.child_by_field_name("name")?;
    let mut c = name.walk();
    let label = name
        .named_children(&mut c)
        .find(|ch| ch.kind() == "label")
        .unwrap_or(name);
    let text = strip_braces(&s.text.slice_string(label.byte_range()));
    (!text.is_empty()).then_some(text)
}

/// Typst documents: headings, function definitions, variables, and labels.
pub const TYPST: &[Setting] = &[
    Setting {
        title: Some("Headings"),
        types: &["heading"],
        keep: always,
        name: typst_heading_name,
    },
    Setting {
        title: Some("Function"),
        types: &["let"],
        keep: |n| {
            n.child_by_field_name("pattern")
                .is_some_and(|p| p.kind() == "call")
        },
        name: typst_let_fn_name,
    },
    Setting {
        title: Some("Variable"),
        types: &["let"],
        keep: |n| {
            n.child_by_field_name("pattern")
                .is_some_and(|p| p.kind() == "ident")
        },
        name: |s, n| field(s, n, "pattern"),
    },
    Setting {
        title: Some("Label"),
        types: &["label"],
        keep: always,
        name: typst_label_name,
    },
];

fn typst_heading_name(s: &Structure, node: Node) -> Option<String> {
    let text = s.text.slice_string(node.byte_range());
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string)
}

fn typst_let_fn_name(s: &Structure, node: Node) -> Option<String> {
    let call = node.child_by_field_name("pattern")?;
    field(s, call, "item")
}

fn typst_label_name(s: &Structure, node: Node) -> Option<String> {
    let text = s.text.slice_string(node.byte_range());
    let text = text.strip_prefix('<').unwrap_or(&text);
    let text = text.strip_suffix('>').unwrap_or(text);
    (!text.is_empty()).then(|| text.to_string())
}

/// Haskell modules: types, classes, instances, and functions/bindings.
pub const HASKELL: &[Setting] = &[
    Setting {
        title: Some("Type"),
        types: &[
            "data_type",
            "newtype",
            "type_synonym",
            "type_family",
            "data_family",
        ],
        keep: always,
        name: |s, n| field(s, n, "name"),
    },
    Setting {
        title: Some("Class"),
        types: &["class"],
        keep: always,
        name: |s, n| field(s, n, "name"),
    },
    Setting {
        title: Some("Instance"),
        types: &["instance"],
        keep: always,
        name: haskell_instance_name,
    },
    Setting {
        title: Some("Function"),
        types: &["function", "bind"],
        keep: haskell_decl_keep,
        name: |s, n| field(s, n, "name"),
    },
];

fn haskell_decl_keep(n: Node) -> bool {
    // Include top-level and class/instance declarations, skip local `let`/`where`
    // bindings, and skip subsequent equations of the same function name.
    let Some(parent) = n.parent() else {
        return true;
    };
    if !matches!(
        parent.kind(),
        "declarations" | "class_declarations" | "instance_declarations"
    ) {
        return false;
    }
    let Some(name) = n.child_by_field_name("name") else {
        return false;
    };
    let mut prev = n.prev_named_sibling();
    while let Some(p) = prev {
        if matches!(p.kind(), "function" | "bind") {
            if let Some(pn) = p.child_by_field_name("name")
                && pn.byte_range().len() == name.byte_range().len()
            {
                // Duplicate equation names are filtered out in `haskell_prev_same`.
                // We can't read text in `keep`, so keep first/unique by checking only
                // structure; `index` preserves order and users can jump to clauses.
                break;
            }
            break;
        }
        if matches!(p.kind(), "signature" | "comment" | "haddock") {
            prev = p.prev_named_sibling();
            continue;
        }
        break;
    }
    true
}

fn haskell_instance_name(s: &Structure, node: Node) -> Option<String> {
    let class = field(s, node, "name")?;
    let mut parts = vec![class];
    let mut c = node.walk();
    for ch in node.children_by_field_name("patterns", &mut c) {
        let t = s.text.slice_string(ch.byte_range());
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() {
            parts.push(t);
        }
    }
    Some(parts.join(" "))
}

/// OCaml `.ml` and `.mli`: modules, types, exceptions, classes, functions, values.
pub const OCAML: &[Setting] = &[
    Setting {
        title: Some("Module"),
        types: &["module_binding", "module_type_definition"],
        keep: always,
        name: |s, n| first_of_kinds(s, n, &["module_name", "module_type_name"]),
    },
    Setting {
        title: Some("Type"),
        types: &["type_binding"],
        keep: always,
        name: |s, n| field(s, n, "name"),
    },
    Setting {
        title: Some("Exception"),
        types: &["exception_definition"],
        keep: always,
        name: ocaml_exception_name,
    },
    Setting {
        title: Some("Class"),
        types: &["class_binding", "class_type_binding"],
        keep: always,
        name: |s, n| first_of_kinds(s, n, &["class_name", "class_type_name"]),
    },
    Setting {
        title: Some("Function"),
        types: &["let_binding"],
        keep: |n| ocaml_top_let(n) && ocaml_is_fn_let(n),
        name: |s, n| {
            field(s, n, "pattern").filter(|_| {
                n.child_by_field_name("pattern")
                    .is_some_and(|p| p.kind() == "value_name")
            })
        },
    },
    Setting {
        title: Some("Value"),
        types: &["let_binding"],
        keep: |n| ocaml_top_let(n) && !ocaml_is_fn_let(n),
        name: |s, n| {
            field(s, n, "pattern").filter(|_| {
                n.child_by_field_name("pattern")
                    .is_some_and(|p| p.kind() == "value_name")
            })
        },
    },
    Setting {
        title: Some("Value"),
        types: &["value_specification", "external"],
        keep: always,
        name: |s, n| first_of_kinds(s, n, &["value_name"]),
    },
    Setting {
        title: Some("Method"),
        types: &["method_definition", "method_specification"],
        keep: always,
        name: |s, n| first_of_kinds(s, n, &["method_name"]),
    },
];

fn first_of_kinds(s: &Structure, node: Node, kinds: &[&str]) -> Option<String> {
    let mut c = node.walk();
    let ch = node
        .named_children(&mut c)
        .find(|ch| kinds.contains(&ch.kind()))?;
    Some(s.text.slice_string(ch.byte_range()))
}

fn ocaml_top_let(n: Node) -> bool {
    n.parent().is_some_and(|p| {
        p.kind() == "value_definition"
            && p.parent()
                .is_some_and(|g| matches!(g.kind(), "compilation_unit" | "structure"))
    })
}

fn ocaml_is_fn_let(n: Node) -> bool {
    let mut c = n.walk();
    if n.named_children(&mut c).any(|ch| ch.kind() == "parameter") {
        return true;
    }
    n.child_by_field_name("body")
        .is_some_and(|b| matches!(b.kind(), "fun_expression" | "function_expression"))
}

fn ocaml_exception_name(s: &Structure, node: Node) -> Option<String> {
    let mut c = node.walk();
    for ch in node.named_children(&mut c) {
        if ch.kind() == "constructor_declaration" {
            return first_of_kinds(s, ch, &["constructor_name"]);
        }
        if ch.kind() == "constructor_name" {
            return Some(s.text.slice_string(ch.byte_range()));
        }
    }
    None
}

/// Clojure top-level definitions: namespaces, functions/macros, vars, types, tests.
pub const CLOJURE: &[Setting] = &[
    Setting {
        title: Some("Namespace"),
        types: &["list_lit"],
        keep: clojure_top_list,
        name: |s, n| clojure_def_name(s, n, &["ns"]),
    },
    Setting {
        title: Some("Function"),
        types: &["list_lit"],
        keep: clojure_top_list,
        name: |s, n| {
            clojure_def_name(
                s,
                n,
                &[
                    "defn",
                    "defn-",
                    "defmacro",
                    "defmulti",
                    "defmethod",
                    "definline",
                ],
            )
        },
    },
    Setting {
        title: Some("Variable"),
        types: &["list_lit"],
        keep: clojure_top_list,
        name: |s, n| clojure_def_name(s, n, &["def", "defonce"]),
    },
    Setting {
        title: Some("Type"),
        types: &["list_lit"],
        keep: clojure_top_list,
        name: |s, n| {
            clojure_def_name(
                s,
                n,
                &["defprotocol", "defrecord", "deftype", "definterface"],
            )
        },
    },
    Setting {
        title: Some("Test"),
        types: &["list_lit"],
        keep: clojure_top_list,
        name: |s, n| clojure_def_name(s, n, &["deftest"]),
    },
];

fn clojure_top_list(n: Node) -> bool {
    n.parent().is_some_and(|p| p.kind() == "source")
}

fn clojure_def_name(s: &Structure, node: Node, heads: &[&str]) -> Option<String> {
    let mut c = node.walk();
    let mut vals = node.children_by_field_name("value", &mut c);
    let head = vals.next()?;
    if head.kind() != "sym_lit" {
        return None;
    }
    let head_txt = s.text.slice_string(head.byte_range());
    let short_head = head_txt.rsplit('/').next().unwrap_or(&head_txt);
    if !heads.contains(&short_head) {
        return None;
    }
    let name = vals.next()?;
    let name_node = name.child_by_field_name("name").unwrap_or(name);
    Some(s.text.slice_string(name_node.byte_range()))
}

/// Erlang modules: functions (`name/arity`), records, types, callbacks, macros.
pub const ERLANG: &[Setting] = &[
    Setting {
        title: Some("Function"),
        types: &["fun_decl"],
        keep: always,
        name: erlang_fun_name,
    },
    Setting {
        title: Some("Record"),
        types: &["record_decl"],
        keep: always,
        name: |s, n| field(s, n, "name"),
    },
    Setting {
        title: Some("Type"),
        types: &["type_alias", "opaque", "nominal"],
        keep: always,
        name: |s, n| {
            let tn = n.child_by_field_name("name")?;
            field(s, tn, "name")
        },
    },
    Setting {
        title: Some("Callback"),
        types: &["callback"],
        keep: always,
        name: |s, n| field(s, n, "fun"),
    },
    Setting {
        title: Some("Macro"),
        types: &["pp_define"],
        keep: always,
        name: |s, n| {
            let lhs = n.child_by_field_name("lhs")?;
            field(s, lhs, "name")
        },
    },
];

fn erlang_fun_name(s: &Structure, node: Node) -> Option<String> {
    let clause = node.child_by_field_name("clause")?;
    let name = field(s, clause, "name")?;
    let arity = clause
        .child_by_field_name("args")
        .map_or(0, |args| args.named_child_count());
    Some(format!("{name}/{arity}"))
}

/// Gleam modules: functions, types, and constants.
pub const GLEAM: &[Setting] = &[
    Setting {
        title: Some("Function"),
        types: &["function", "external_function"],
        keep: always,
        name: |s, n| field(s, n, "name"),
    },
    Setting {
        title: Some("Type"),
        types: &["type_definition", "type_alias", "external_type"],
        keep: always,
        name: |s, n| {
            let mut c = n.walk();
            let tn = n
                .named_children(&mut c)
                .find(|ch| ch.kind() == "type_name")?;
            field(s, tn, "name")
        },
    },
    Setting {
        title: Some("Constant"),
        types: &["constant"],
        keep: always,
        name: |s, n| field(s, n, "name"),
    },
];

/// Fish scripts: function definitions.
pub const FISH: &[Setting] = &[Setting {
    title: Some("Function"),
    types: &["function_definition"],
    keep: always,
    name: |s, n| field(s, n, "name"),
}];

/// Nushell scripts: commands (`def`/`extern`), aliases, modules, types, constants.
pub const NU: &[Setting] = &[
    Setting {
        title: Some("Module"),
        types: &["decl_module"],
        keep: always,
        name: nu_decl_name,
    },
    Setting {
        title: Some("Type"),
        types: &["decl_type"],
        keep: always,
        name: |s, n| field(s, n, "name"),
    },
    Setting {
        title: Some("Function"),
        types: &["decl_def", "decl_extern"],
        keep: always,
        name: nu_decl_name,
    },
    Setting {
        title: Some("Alias"),
        types: &["decl_alias"],
        keep: always,
        name: nu_decl_name,
    },
    Setting {
        title: Some("Constant"),
        types: &["stmt_const"],
        keep: always,
        name: |s, n| {
            field(s, n, "name")
                .or_else(|| field(s, n, "var_name"))
                .or_else(|| field(s, n, "dollar_name"))
        },
    },
];

fn nu_decl_name(s: &Structure, node: Node) -> Option<String> {
    let raw = field(s, node, "unquoted_name").or_else(|| field(s, node, "quoted_name"))?;
    let trimmed = raw.trim_matches(|c| c == '"' || c == '\'');
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Odin packages: procedures, structs, enums, unions, bit_fields, constants.
pub const ODIN: &[Setting] = &[
    Setting {
        title: Some("Type"),
        types: &[
            "struct_declaration",
            "enum_declaration",
            "union_declaration",
            "bit_field_declaration",
        ],
        keep: always,
        name: first_identifier,
    },
    Setting {
        title: Some("Procedure"),
        types: &["procedure_declaration", "overloaded_procedure_declaration"],
        keep: always,
        name: first_identifier,
    },
    Setting {
        title: Some("Constant"),
        types: &["const_declaration"],
        keep: |n| n.parent().is_some_and(|p| p.kind() == "source_file"),
        name: first_identifier,
    },
];

/// GLSL shaders: structs, functions, and preprocessor macros.
pub const GLSL: &[Setting] = &[
    Setting {
        title: Some("Struct"),
        types: &["struct_specifier"],
        keep: |n| n.child_by_field_name("body").is_some(),
        name: |s, n| field(s, n, "name"),
    },
    Setting {
        title: Some("Function"),
        types: &["function_definition"],
        keep: always,
        name: |s, n| {
            let decl = n.child_by_field_name("declarator")?;
            let inner = decl.child_by_field_name("declarator").unwrap_or(decl);
            Some(s.text.slice_string(inner.byte_range()))
        },
    },
    Setting {
        title: Some("Macro"),
        types: &["preproc_def", "preproc_function_def"],
        keep: always,
        name: |s, n| field(s, n, "name"),
    },
];

/// WGSL / WESL shaders: structs, type aliases, functions, and global bindings.
pub const WGSL: &[Setting] = &[
    Setting {
        title: Some("Struct"),
        types: &["struct_decl"],
        keep: always,
        name: |s, n| field(s, n, "name"),
    },
    Setting {
        title: Some("Alias"),
        types: &["type_alias_decl"],
        keep: always,
        name: first_identifier,
    },
    Setting {
        title: Some("Function"),
        types: &["function_decl"],
        keep: always,
        name: |s, n| {
            let mut c = n.walk();
            let header = n
                .named_children(&mut c)
                .find(|ch| ch.kind() == "function_header")?;
            first_identifier(s, header)
        },
    },
    Setting {
        title: Some("Global"),
        types: &["global_variable_decl", "global_value_decl"],
        keep: always,
        name: |s, n| {
            let mut c = n.walk();
            if let Some(vd) = n
                .named_children(&mut c)
                .find(|ch| ch.kind() == "variable_decl")
            {
                return first_identifier(s, vd);
            }
            first_identifier(s, n)
        },
    },
];

/// CUE top-level fields/definitions and `let` bindings.
pub const CUE: &[Setting] = &[
    Setting {
        title: Some("Field"),
        types: &["field"],
        keep: |n| n.parent().is_some_and(|p| p.kind() == "source_file"),
        name: cue_label_text,
    },
    Setting {
        title: Some("Let"),
        types: &["let_clause"],
        keep: |n| n.parent().is_some_and(|p| p.kind() == "source_file"),
        name: |s, n| field(s, n, "left"),
    },
];

fn cue_label_text(s: &Structure, node: Node) -> Option<String> {
    let mut c = node.walk();
    let label = node
        .named_children(&mut c)
        .find(|ch| ch.kind() == "label")?;
    let t = s.text.slice_string(label.byte_range());
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// Rego policies: package and rules/functions.
pub const REGO: &[Setting] = &[
    Setting {
        title: Some("Package"),
        types: &["package"],
        keep: always,
        name: |s, n| {
            let mut c = n.walk();
            let r = n
                .parent()?
                .named_children(&mut c)
                .find(|ch| ch.kind() == "ref")?;
            Some(s.text.slice_string(r.byte_range()))
        },
    },
    Setting {
        title: Some("Rule"),
        types: &["rule"],
        keep: always,
        name: rego_rule_name,
    },
];

fn rego_rule_name(s: &Structure, node: Node) -> Option<String> {
    let mut c = node.walk();
    let head = node
        .named_children(&mut c)
        .find(|ch| ch.kind() == "rule_head")?;
    let mut hc = head.walk();
    let name = head
        .named_children(&mut hc)
        .find(|ch| matches!(ch.kind(), "var" | "ref"))?;
    Some(s.text.slice_string(name.byte_range()))
}

/// Multi-language HTML (`mhtml-ts-mode`), as Emacs's
/// `treesit-aggregated-simple-imenu-settings` builds it: `"Html"`,
/// `"Javascript"`, `"TypeScript"`, `"Css"`, and `"Scss"` submenus,
/// omitting any that are empty.
pub fn mhtml(s: &Structure) -> Vec<Entry> {
    let (Some(_), Some(embedded)) = (s.tree, s.mhtml) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let html_entries = if let Some(html) = &embedded.html {
        index(
            &Structure::new(s.text, Some(html), Some(crate::Lang::Html)),
            HTML,
        )
    } else {
        index(s, HTML)
    };
    if !html_entries.is_empty() {
        out.push(Entry::Menu("Html".to_string(), html_entries));
    }
    if let Some(tree) = &embedded.ruby {
        let ruby = Structure::new(s.text, Some(tree), Some(crate::Lang::Ruby));
        let entries = super::scripts::ruby(&ruby);
        if !entries.is_empty() {
            out.push(Entry::Menu("Ruby".to_string(), entries));
        }
    }
    for (title, lang, tree, settings) in [
        (
            "TypeScript",
            crate::Lang::TypeScript,
            &embedded.ts,
            TYPESCRIPT,
        ),
        (
            "Javascript",
            crate::Lang::JavaScript,
            &embedded.js,
            TYPESCRIPT,
        ),
        ("Css", crate::Lang::Css, &embedded.css, CSS),
        ("Scss", crate::Lang::Scss, &embedded.scss, SCSS),
    ] {
        if let Some(tree) = tree {
            let sub = Structure::new(s.text, Some(tree), Some(lang));
            let entries = index(&sub, settings);
            if !entries.is_empty() {
                out.push(Entry::Menu(title.to_string(), entries));
            }
        }
    }
    out
}
