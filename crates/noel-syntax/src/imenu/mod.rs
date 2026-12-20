//! Imenu indexes (design §15.6): the definitions in a buffer, as `M-g i`
//! offers them. Each language's index is the one the author's Emacs mode
//! builds, or, where that mode builds none, the one the oracle Emacs's
//! tree-sitter mode for the language builds. The rules are noel's own,
//! written from what those modes show (`tests/imenu`), not from their code.

mod diff;
mod generic;
mod make;
mod python;
mod scripts;
mod sql;
mod terraform;
mod treesit;

use noel_text::Text;
use tree_sitter::Tree;

use crate::{Lang, MhtmlTrees, Structure};

/// An index entry: an item at a position, or a submenu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Item(String, usize),
    Menu(String, Vec<Entry>),
}

impl Entry {
    pub fn name(&self) -> &str {
        match self {
            Entry::Item(n, _) | Entry::Menu(n, _) => n,
        }
    }
}

/// A buffer's index, or why there is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Index {
    /// The mode has no way to index a buffer.
    Unavailable,
    /// The entries, perhaps none.
    Entries(Vec<Entry>),
}

/// The longest item name, in characters (`imenu-max-item-length`).
const MAX_NAME: usize = 60;

/// Whether `lang`'s index uses the syntax tree, for its definitions or to
/// tell comments and strings: every one but those of Makefiles and diffs,
/// which are read from the lines, and of the languages without one.
pub fn uses_tree(lang: Option<Lang>) -> bool {
    !matches!(
        lang,
        None | Some(
            Lang::Make
                | Lang::Diff
                | Lang::Hcl
                | Lang::GoMod
                | Lang::GoWork
                | Lang::Just
                | Lang::TextProto
                | Lang::Query
        )
    )
}

/// The index of `text`, a buffer in `lang` (`None` for text), whose tree
/// is `tree`, and whose embedded trees, in `mhtml-ts-mode`, are `mhtml`.
pub fn index(
    lang: Option<Lang>,
    text: &Text,
    tree: Option<&Tree>,
    mhtml: Option<&MhtmlTrees>,
) -> Index {
    let s = Structure::new(text, tree, lang).with_mhtml(mhtml);
    let mut entries = match lang {
        Some(Lang::Go) => treesit::index(&s, treesit::GO),
        Some(Lang::Rust) => treesit::index(&s, treesit::RUST),
        Some(Lang::Bash) => treesit::index(&s, treesit::BASH),
        Some(Lang::Python) => python::index(&s),
        Some(Lang::C) => treesit::index(&s, treesit::C),
        Some(Lang::Cpp) => treesit::index(&s, treesit::CPP),
        Some(Lang::Java) => treesit::index(&s, treesit::JAVA),
        Some(Lang::JavaScript) => treesit::index(&s, treesit::TYPESCRIPT),
        Some(Lang::TypeScript | Lang::Tsx) => treesit::index(&s, treesit::TYPESCRIPT),
        Some(Lang::Json) => treesit::index(&s, treesit::JSON),
        Some(Lang::Dockerfile) => treesit::index(&s, treesit::DOCKERFILE),
        Some(Lang::Proto) => treesit::index(&s, treesit::PROTO),
        Some(Lang::Markdown) => treesit::index(&s, treesit::MARKDOWN),
        Some(Lang::Starlark) => treesit::starlark(&s),
        Some(Lang::Sql) => sql::index(&s),
        Some(Lang::Terraform) => terraform::index(&s),
        Some(Lang::Yaml) => treesit::index(&s, treesit::YAML),
        Some(Lang::Make) => make::index(&s),
        Some(Lang::Toml) => treesit::index(&s, treesit::TOML),
        Some(Lang::Diff) => diff::index(&s),
        Some(Lang::Zig) => treesit::index(&s, treesit::ZIG),
        Some(Lang::Cmake) => treesit::index(&s, treesit::CMAKE),
        Some(Lang::Lua) => treesit::lua(&s),
        Some(Lang::CSharp) => treesit::index(&s, treesit::CSHARP),
        Some(Lang::Css) => treesit::index(&s, treesit::CSS),
        Some(Lang::Html) => treesit::index(&s, treesit::HTML),
        Some(Lang::Mhtml | Lang::Erb | Lang::Vue | Lang::Svelte | Lang::Astro) => {
            treesit::mhtml(&s)
        }
        Some(Lang::Kotlin) => treesit::index(&s, treesit::KOTLIN),
        Some(Lang::Nix) => treesit::index(&s, treesit::NIX),
        Some(Lang::Dart) => treesit::index(&s, treesit::DART),
        Some(Lang::Scala) => treesit::index(&s, treesit::SCALA),
        Some(Lang::Xml) => treesit::index(&s, treesit::XML),
        Some(Lang::Graphql) => treesit::index(&s, treesit::GRAPHQL),
        Some(Lang::Scss) => treesit::index(&s, treesit::SCSS),
        Some(Lang::Prisma) => treesit::index(&s, treesit::PRISMA),
        Some(Lang::Latex) => treesit::index(&s, treesit::LATEX),
        Some(Lang::Typst) => treesit::index(&s, treesit::TYPST),
        Some(Lang::Haskell) => treesit::index(&s, treesit::HASKELL),
        Some(Lang::Ocaml | Lang::OcamlInterface) => treesit::index(&s, treesit::OCAML),
        Some(Lang::Clojure) => treesit::index(&s, treesit::CLOJURE),
        Some(Lang::Erlang) => treesit::index(&s, treesit::ERLANG),
        Some(Lang::Gleam) => treesit::index(&s, treesit::GLEAM),
        Some(Lang::Fish) => treesit::index(&s, treesit::FISH),
        Some(Lang::Nu) => treesit::index(&s, treesit::NU),
        Some(Lang::Odin) => treesit::index(&s, treesit::ODIN),
        Some(Lang::Glsl) => treesit::index(&s, treesit::GLSL),
        Some(Lang::Wgsl) => treesit::index(&s, treesit::WGSL),
        Some(Lang::Cue) => treesit::index(&s, treesit::CUE),
        Some(Lang::Rego) => treesit::index(&s, treesit::REGO),
        Some(Lang::Ruby) => scripts::ruby(&s),
        Some(Lang::Php) => scripts::php(&s),
        Some(Lang::Elixir) => scripts::elixir(&s),
        Some(Lang::Heex) => {
            let mut entries = treesit::index(&s, scripts::HEEX);
            entries.extend(treesit::mhtml(&s));
            entries
        }
        Some(Lang::Swift) => treesit::index(&s, treesit::SWIFT),
        _ => return Index::Unavailable,
    };
    truncate(&mut entries);
    Index::Entries(entries)
}

/// Shortens names to `MAX_NAME` characters (`imenu--truncate-items`).
fn truncate(entries: &mut [Entry]) {
    for e in entries {
        match e {
            Entry::Item(n, _) => truncate_name(n),
            Entry::Menu(n, items) => {
                truncate_name(n);
                truncate(items);
            }
        }
    }
}

fn truncate_name(n: &mut String) {
    if let Some((i, _)) = n.char_indices().nth(MAX_NAME) {
        n.truncate(i);
    }
}
