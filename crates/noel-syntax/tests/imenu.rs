//! Imenu indexes compared with the ones Emacs builds for the same samples
//! (`tests/imenu`, recorded by `just imenu-dumps`): in the author's mode,
//! or, where it builds none, in the oracle Emacs's tree-sitter mode. The
//! deliberate differences are in `tests/imenu/known-divergences.txt`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use noel_syntax::imenu::{self, Entry, Index};
use noel_syntax::{Detected, SyntaxState, detect};
use noel_text::Text;
use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The samples and the modes they were recorded in.
fn samples() -> Vec<PathBuf> {
    let list = std::fs::read_to_string(root().join("tests/imenu/samples.txt")).unwrap();
    list.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| root().join(l.split_whitespace().next().unwrap()))
        .collect()
}

/// An index as lines: `menu/.../name@pos`, in order, with character
/// positions; or what keeps it from being one.
fn noel_lines(path: &Path) -> Vec<String> {
    let src = std::fs::read_to_string(path).unwrap();
    let text = Text::from_str(&src);
    let lang = match detect(path, &src) {
        Detected::Lang(l) => Some(l),
        Detected::Text => None,
    };
    let mut state = lang.map(SyntaxState::new);
    if let Some(st) = &mut state {
        st.update(&text, Duration::from_secs(10));
    }
    let tree = state.as_ref().and_then(|st| st.tree_for(&text));
    let mhtml = state.as_ref().and_then(|st| st.mhtml_trees_for(&text));
    match imenu::index(lang, &text, tree, mhtml) {
        Index::Unavailable => vec!["unavailable".to_string()],
        Index::Entries(e) if e.is_empty() => vec!["no items".to_string()],
        Index::Entries(e) => {
            let mut out = Vec::new();
            flatten_noel(&text, &e, "", &mut out);
            out
        }
    }
}

fn flatten_noel(text: &Text, entries: &[Entry], prefix: &str, out: &mut Vec<String>) {
    for e in entries {
        match e {
            Entry::Item(n, pos) => out.push(format!("{prefix}{n}@{}", text.char_index(*pos))),
            Entry::Menu(n, items) => flatten_noel(text, items, &format!("{prefix}{n}/"), out),
        }
    }
}

fn emacs_lines(path: &Path) -> Vec<String> {
    let name = path.file_name().unwrap().to_string_lossy();
    let json = root().join(format!("tests/imenu/emacs/{name}.json"));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(json).unwrap()).unwrap();
    if let Some(msg) = v.get("unavailable").and_then(Value::as_str) {
        return vec![if msg.starts_with("No items") {
            "no items".to_string()
        } else {
            "unavailable".to_string()
        }];
    }
    let mut out = Vec::new();
    flatten_emacs(v["index"].as_array().unwrap(), "", &mut out);
    out
}

fn flatten_emacs(entries: &[Value], prefix: &str, out: &mut Vec<String>) {
    for e in entries {
        let name = e["name"].as_str().unwrap();
        match e.get("items") {
            Some(items) => {
                flatten_emacs(items.as_array().unwrap(), &format!("{prefix}{name}/"), out)
            }
            None => out.push(format!("{prefix}{name}@{}", e["pos"].as_u64().unwrap())),
        }
    }
}

/// The known divergences for a sample: each line of Emacs's index to
/// replace, and its replacements (none for one noel leaves out).
fn divergences(file: &str) -> Vec<(String, Vec<String>)> {
    let text = std::fs::read_to_string(root().join("tests/imenu/known-divergences.txt")).unwrap();
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (f, rest) = l.split_once(": ")?;
            (f == file).then_some(rest)
        })
        .map(|rest| {
            let (change, _reason) = rest.split_once(" -- ").expect("a reason");
            let (old, new) = change.split_once(" => ").expect("=>");
            let new = if new == "-" {
                Vec::new()
            } else {
                new.split(" && ").map(str::to_string).collect()
            };
            (old.to_string(), new)
        })
        .collect()
}

#[test]
fn indexes_match_emacs() {
    let mut failures = Vec::new();
    for path in samples() {
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let mut want = emacs_lines(&path);
        for (old, new) in divergences(&file) {
            // `^LINE` inserts before LINE; otherwise LINE is replaced.
            let (anchor, keep) = match old.strip_prefix('^') {
                Some(a) => (a.to_string(), true),
                None => (old.clone(), false),
            };
            let i = want
                .iter()
                .position(|l| *l == anchor)
                .unwrap_or_else(|| panic!("{file}: no {anchor} in Emacs's index"));
            if keep {
                want.splice(i..i, new);
            } else {
                want.splice(i..=i, new);
            }
        }
        let got = noel_lines(&path);
        if got != want {
            failures.push(format!(
                "{file}:\n  want {}\n  got  {}",
                want.join("\n       "),
                got.join("\n       ")
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Protocol buffers have no index in Emacs; noel's is in the style of
/// Emacs's tree-sitter modes, so it has no recording to compare with.
#[test]
fn protobuf_lists_messages_enums_and_services() {
    let dir = std::env::temp_dir().join(format!("noel-imenu-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("store.proto");
    std::fs::write(
        &path,
        "syntax = \"proto3\";\n\
         message Item {\n  message Price { int64 cents = 1; }\n  Price price = 1;\n}\n\
         enum Kind { KIND_UNKNOWN = 0; }\n\
         service Store {\n  rpc Get(Item) returns (Item);\n  rpc List(Item) returns (Item);\n}\n",
    )
    .unwrap();
    let lines = noel_lines(&path);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(
        lines,
        [
            "Message/Item/ @19",
            "Message/Item/Price@36",
            "Enum/Kind@92",
            "Service/Store/ @124",
            "Service/Store/Get@142",
            "Service/Store/List@174",
        ]
    );
}

/// Deeply nested literals, which parse and display, don't overflow the
/// stack: the tree-sitter languages look 1000 levels down, as Emacs does,
/// and the others walk the tree with a stack of their own.
#[test]
fn deep_nesting_doesnt_overflow_the_stack() {
    let dir = std::env::temp_dir().join(format!("noel-imenu-deep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let n = 12_000;
    let json = format!("{}1{}\n", "{\"a\":\n".repeat(n), "}".repeat(n));
    let nested = format!("{}{}", "[".repeat(n), "]".repeat(n));
    let files = [
        ("deep.json", json),
        ("deep.py", format!("x = {nested}\ndef f():\n    pass\n")),
        ("deep.js", format!("var x = {nested};\nfunction f() {{}}\n")),
    ];
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        let lines = noel_lines(&path);
        match name {
            // A pair and its object are two levels: 500 nested menus.
            "deep.json" => assert_eq!(lines.len(), 500),
            "deep.py" => assert_eq!(lines, ["f (def)@n".replace('n', &(2 * n + 5).to_string())]),
            // js-ts-mode's menus.
            _ => assert_eq!(
                lines,
                [
                    format!("Function/f@{}", 2 * n + 10),
                    "Variable/x@0".to_string()
                ]
            ),
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Zig has no mode in Emacs, so no index to compare with: noel's is in
/// the style of rust-ts-mode's.
#[test]
fn zig_lists_containers_functions_and_tests() {
    let lines = noel_lines(&root().join("tests/highlight/samples/ledger.zig"));
    assert_eq!(
        lines,
        [
            "Struct/Flags@237",
            "Enum/Kind@353",
            "Union/Entry@401",
            "Fn/LedgerType/ @517",
            "Fn/LedgerType/open@745",
            "Fn/LedgerType/transfer@1084",
            "Fn/LedgerType/total@1608",
            "Fn/describe@1869",
            "Fn/checksum@2161",
            "Test/transfers keep the total@2551",
        ]
    );
}

/// Kotlin has no built-in mode in Emacs, so no index to compare with:
/// noel groups classes, interfaces, enums, objects, type aliases, and
/// functions (including extension functions with receiver types).
#[test]
fn kotlin_lists_types_objects_and_functions() {
    let path = root().join("tests/highlight/samples/Ledger.kt");
    let src = std::fs::read_to_string(&path).unwrap();
    let lines = noel_lines(&path);
    let at = |needle: &str| src.find(needle).unwrap();
    assert_eq!(
        lines,
        [
            format!("Class/Open@{}", at("data class Open")),
            format!("Class/Transfer@{}", at("data class Transfer")),
            format!("Class/Ledger@{}", at("class Ledger(")),
            format!("Interface/Entry@{}", at("sealed interface Entry")),
            format!("Interface/Auditable@{}", at("interface Auditable")),
            format!("Enum/Kind@{}", at("enum class Kind")),
            format!("Object/Close@{}", at("object Close")),
            format!("Object/Factory@{}", at("companion object Factory")),
            format!("Object/Checksum@{}", at("object Checksum")),
            format!("Type/AccountId@{}", at("typealias AccountId")),
            format!("Function/label@{}", at("fun label()")),
            format!("Function/audit@{}", at("fun audit(): Items")),
            format!("Function/empty@{}", at("fun empty()")),
            format!("Function/open@{}", at("@Deprecated")),
            format!("Function/openAccount@{}", at("fun openAccount")),
            format!("Function/audit@{}", at("override fun audit()")),
            format!("Function/summary@{}", at("fun summary()")),
            format!("Function/findNonZero@{}", at("fun findNonZero()")),
            format!("Function/forEachPositive@{}", at("fun forEachPositive(")),
            format!(
                "Function/`keeps total balance`@{}",
                at("fun `keeps total balance`")
            ),
            format!("Function/String.truncate@{}", at("fun String.truncate")),
            format!("Function/compute@{}", at("fun compute(")),
        ]
    );
}

/// Swift has no mode in Emacs, so no index to compare with: noel's groups
/// declarations by kind and nests members under their enclosing types.
#[test]
fn swift_lists_types_extensions_protocols_and_functions() {
    let lines = noel_lines(&root().join("tests/highlight/samples/Router.swift"));
    let names: Vec<&str> = lines.iter().map(|l| l.split('@').next().unwrap()).collect();
    assert_eq!(
        names,
        [
            "Class/Metrics",
            "Struct/Request",
            "Enum/HTTPMethod",
            "Enum/RouterError",
            "Actor/Router",
            "Extension/Router",
            "Protocol/RouteHandler",
            "Func/handle",
            "Func/subscript",
            "Func/init?",
            "Func/deinit",
            "Func/record",
            "Func/init",
            "Func/register",
            "Func/dispatch",
            "Func/describe",
            "Func/scan",
            "Typealias/HandlerBox",
        ]
    );
}

#[test]
fn templates_index_tags_and_embedded_code() {
    use noel_syntax::Lang;
    for (lang, src, menu) in [
        (
            Lang::Erb,
            "<article><% def greet(name) %><%= name %><% end %></article>",
            "Ruby",
        ),
        (
            Lang::Vue,
            "<template><article/></template>\n<script lang='ts'>function greet() {}</script>",
            "TypeScript",
        ),
        (
            Lang::Svelte,
            "<script>function greet() {}</script>\n<article/>",
            "Javascript",
        ),
        (
            Lang::Astro,
            "---\nfunction greet() {}\n---\n<article/><style lang='scss'>@mixin pill { color: red; }</style>",
            "TypeScript",
        ),
    ] {
        let text = Text::from_str(src);
        let mut state = SyntaxState::new(lang);
        state.update(&text, Duration::from_secs(10));
        let Index::Entries(entries) =
            imenu::index(Some(lang), &text, state.tree(), state.mhtml_trees())
        else {
            panic!("{lang:?} has no index");
        };
        let mut lines = Vec::new();
        flatten_noel(&text, &entries, "", &mut lines);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Html/") && l.contains("article")),
            "{lang:?} {lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains(menu) && l.contains("greet")),
            "{lang:?} {lines:?}"
        );
    }
}

// These languages have no mode in the pinned Emacs.
#[test]
fn attribute_sets_members_and_scala_declarations() {
    let dir = root().join("crates/noel-syntax/tests/indent/samples");
    for (file, names) in [
        (
            "default.nix",
            &["greet", "settings/enable", "settings/paths.home"][..],
        ),
        (
            "main.dart",
            &[
                "Type/Shape",
                "Type/Point",
                "Function/Point",
                "Function/area",
                "Function/describe",
                "Function/main",
            ][..],
        ),
        (
            "Main.scala",
            &[
                "Type/Item",
                "Type/Catalog",
                "Object/Main",
                "Def/show",
                "Def/lookup",
                "Def/description",
                "Def/names",
            ][..],
        ),
    ] {
        let lines = noel_lines(&dir.join(file));
        for name in names {
            assert!(
                lines.iter().any(|s| s.starts_with(&format!("{name}@"))),
                "{file} {name}: {lines:?}"
            );
        }
    }

    // Extra Dart declarations (typedef, mixin, enum, extension) and Scala
    // package objects / enums / givens.
    let tmp = std::env::temp_dir().join(format!("noel-imenu-nds-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let dart_path = tmp.join("extra.dart");
    std::fs::write(
        &dart_path,
        "typedef Callback = void Function();\n\
         mixin Named { String get name; }\n\
         enum Kind { a, b }\n\
         extension StrExt on String { int get len => length; }\n",
    )
    .unwrap();
    let dart_lines = noel_lines(&dart_path);
    for want in [
        "Type/Callback@",
        "Type/Named@",
        "Type/Kind@",
        "Type/StrExt@",
        "Function/name@",
        "Function/len@",
    ] {
        assert!(
            dart_lines.iter().any(|s| s.starts_with(want)),
            "dart missing {want}: {dart_lines:?}"
        );
    }
    let scala_path = tmp.join("extra.scala");
    std::fs::write(
        &scala_path,
        "package object util {\n  enum Color { case Red, Blue }\n  given defaultColor: Color = Color.Red\n}\n",
    )
    .unwrap();
    let scala_lines = noel_lines(&scala_path);
    for want in ["Object/util@", "Type/Color@", "Def/defaultColor@"] {
        assert!(
            scala_lines.iter().any(|s| s.starts_with(want)),
            "scala missing {want}: {scala_lines:?}"
        );
    }
    std::fs::remove_dir_all(&tmp).unwrap();
}

// No built-in tree-sitter imenu oracle modes in the pinned Emacs for XML,
// GraphQL, SCSS, Astro, Prisma, LaTeX, or Typst.
#[test]
fn web_data_docs_imenu_indexes() {
    use noel_syntax::Lang;

    let cases: &[(Lang, &str, &[&str])] = &[
        (
            Lang::Xml,
            "<project><dependencies><dependency/></dependencies></project>\n",
            &["project/dependencies/dependency@"],
        ),
        (
            Lang::Graphql,
            "directive @auth on FIELD_DEFINITION\n\
             type User { id: ID! }\n\
             query GetUser { user { id } }\n\
             fragment UserFields on User { id }\n",
            &[
                "Type/User@",
                "Directive/@auth@",
                "Operation/GetUser@",
                "Fragment/UserFields@",
            ],
        ),
        (
            Lang::Scss,
            "@mixin focus-ring { outline: 2px solid blue; }\n\
             @function double($n) { @return $n * 2; }\n\
             .card { &:hover { color: red; } }\n",
            &["Mixin/focus-ring@", "Function/double@", ".card/&:hover@"],
        ),
        (
            Lang::Astro,
            "---\nfunction load() {}\n---\n<section><h1/></section>\n<style lang=\"scss\">@mixin box { display: flex; }</style>\n",
            &[
                "Html/section/h1@",
                "TypeScript/Function/load@",
                "Scss/Mixin/box@",
            ],
        ),
        (
            Lang::Prisma,
            "datasource db { provider = \"postgresql\" }\n\
             generator client { provider = \"prisma-client-js\" }\n\
             model User { id Int @id }\n\
             enum Role { ADMIN USER }\n",
            &[
                "Datasource/db@",
                "Generator/client@",
                "Model/User@",
                "Enum/Role@",
            ],
        ),
        (
            Lang::Latex,
            "\\newcommand{\\R}{\\mathbb{R}}\n\
             \\newtheorem{theorem}{Theorem}\n\
             \\section{Intro}\\label{sec:intro}\n\
             \\subsection{Details}\n",
            &[
                "Section/Intro/Details@",
                "Command/\\R@",
                "Environment/theorem@",
                "Label/sec:intro@",
            ],
        ),
        (
            Lang::Typst,
            "= Overview\n== Details\n#let area(w, h) = w * h\n#let margin = 12pt\nSee <fig:one>\n",
            &[
                "Headings/= Overview@",
                "Headings/== Details@",
                "Function/area@",
                "Variable/margin@",
                "Label/fig:one@",
            ],
        ),
        (
            Lang::Haskell,
            "data Tree a = Leaf a\n\
             class Pretty a where\n  pretty :: a -> String\n\
             instance Pretty Int where\n  pretty = show\n\
             main :: IO ()\nmain = putStrLn \"hi\"\n",
            &[
                "Type/Tree@",
                "Class/Pretty@",
                "Instance/Pretty Int@",
                "Function/main@",
            ],
        ),
        (
            Lang::Ocaml,
            "module M = struct\n  type t = int\n  exception Bad\n  let answer = 42\n  let add x y = x + y\nend\n",
            &[
                "Module/M@",
                "Type/t@",
                "Exception/Bad@",
                "Value/answer@",
                "Function/add@",
            ],
        ),
        (
            Lang::OcamlInterface,
            "type t\nval add : int -> int -> int\n",
            &["Type/t@", "Value/add@"],
        ),
        (
            Lang::Clojure,
            "(ns demo.core)\n\
             (def limit 10)\n\
             (defprotocol Show (show [x]))\n\
             (defn greet [x] x)\n\
             (deftest greet-test (greet 1))\n",
            &[
                "Namespace/demo.core@",
                "Variable/limit@",
                "Type/Show@",
                "Function/greet@",
                "Test/greet-test@",
            ],
        ),
        (
            Lang::Erlang,
            "-module(demo).\n\
             -record(user, {id}).\n\
             -type id() :: integer().\n\
             -callback run(term()) -> ok.\n\
             -define(LIMIT, 5).\n\
             greet(A, B) -> {A, B}.\n",
            &[
                "Record/user@",
                "Type/id@",
                "Callback/run@",
                "Macro/LIMIT@",
                "Function/greet/2@",
            ],
        ),
        (
            Lang::Gleam,
            "pub type Color { Red }\n\
             pub const limit = 10\n\
             pub fn greet(x) { x }\n",
            &["Type/Color@", "Constant/limit@", "Function/greet@"],
        ),
        (
            Lang::Fish,
            "function greet\n    echo hi\nend\n",
            &["Function/greet@"],
        ),
        (
            Lang::Nu,
            "module utils {\n    export def greet [x] { $x }\n}\n\
             const limit = 10\n\
             alias ll = ls -l\n",
            &[
                "Module/utils@",
                "Function/greet@",
                "Constant/limit@",
                "Alias/ll@",
            ],
        ),
        (
            Lang::Odin,
            "package main\n\
             Point :: struct { x: int }\n\
             LIMIT :: 10\n\
             greet :: proc() {}\n",
            &["Type/Point@", "Constant/LIMIT@", "Procedure/greet@"],
        ),
        (
            Lang::Glsl,
            "#define PI 3.14\n\
             struct Light { vec3 pos; };\n\
             void main() {}\n",
            &["Macro/PI@", "Struct/Light@", "Function/main@"],
        ),
        (
            Lang::Wgsl,
            "alias Color = vec4<f32>;\n\
             struct Vertex { pos: vec3<f32> }\n\
             const scale: f32 = 1.0;\n\
             fn main() {}\n",
            &[
                "Alias/Color@",
                "Struct/Vertex@",
                "Global/scale@",
                "Function/main@",
            ],
        ),
        (
            Lang::Cue,
            "package cfg\n\
             #Server: { host: string }\n\
             let base = 8080\n\
             prod: #Server\n",
            &["Field/#Server@", "Let/base@", "Field/prod@"],
        ),
        (
            Lang::Rego,
            "package authz\n\
             default allow := false\n\
             is_admin(user) if { user == \"root\" }\n",
            &["Package/authz@", "Rule/allow@", "Rule/is_admin@"],
        ),
    ];

    for &(lang, src, wants) in cases {
        let text = Text::from_str(src);
        let mut state = SyntaxState::new(lang);
        state.update(&text, Duration::from_secs(10));
        let Index::Entries(entries) =
            imenu::index(Some(lang), &text, state.tree(), state.mhtml_trees())
        else {
            panic!("{lang:?} has no index");
        };
        let mut lines = Vec::new();
        flatten_noel(&text, &entries, "", &mut lines);
        for want in wants {
            assert!(
                lines.iter().any(|l| l.starts_with(want)),
                "{lang:?} missing {want}: {lines:?}"
            );
        }
    }
}
