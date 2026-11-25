//! The grammars vendored in `crates/noel-syntax/grammars/`, which
//! `build.rs` compiles: grammars whose crates are built for an older
//! tree-sitter, and grammars noel has changed. The README there says how
//! to update and regenerate them.

use tree_sitter_language::LanguageFn;

unsafe extern "C" {
    fn tree_sitter_dockerfile() -> *const ();
    fn tree_sitter_gomod() -> *const ();
    fn tree_sitter_gowork() -> *const ();
    fn tree_sitter_just() -> *const ();
    fn tree_sitter_sql() -> *const ();
    fn tree_sitter_textproto() -> *const ();
}

/// Dockerfiles, from camdencheek/tree-sitter-dockerfile.
pub const DOCKERFILE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_dockerfile) };

/// `go.mod`, from camdencheek/tree-sitter-go-mod.
pub const GOMOD: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_gomod) };

/// `go.work`, from omertuc/tree-sitter-go-work.
pub const GOWORK: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_gowork) };

/// Justfiles, from casey/tree-sitter-just.
pub const JUST: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_just) };

/// SQL, from derekstride/tree-sitter-sql.
pub const SQL: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_sql) };

/// Protocol Buffers' text format, from PorterAtGoogle/tree-sitter-textproto.
pub const TEXTPROTO: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_textproto) };

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grammars_load_and_parse() {
        for (lang, src) in [
            (DOCKERFILE, "FROM alpine\nRUN echo hi\n"),
            (GOMOD, "module example.com/m\n\ngo 1.24\n"),
            (GOWORK, "go 1.24\n\nuse .\n"),
            (JUST, "build:\n    cargo build\n"),
            (SQL, "SELECT a FROM t;\n"),
            (TEXTPROTO, "name: \"x\"\ninner { n: 1.5f }\n"),
        ] {
            let lang: tree_sitter::Language = lang.into();
            assert_eq!(lang.abi_version(), 15);
            let mut p = tree_sitter::Parser::new();
            p.set_language(&lang).unwrap();
            let tree = p.parse(src, None).unwrap();
            assert!(!tree.root_node().has_error(), "{src}");
        }
    }
}
