//! Compiles the grammars vendored in `grammars/` (see its README): each
//! one's generated `src/parser.c`, and its hand-written `src/scanner.c` if
//! it has one, into a library that `src/grammars.rs` links to.

use std::fs;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=grammars");
    let mut dirs: Vec<_> = fs::read_dir("grammars")
        .expect("grammars/")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join("src/parser.c").exists())
        .collect();
    dirs.sort();
    for dir in dirs {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let src = dir.join("src");
        let mut build = cc::Build::new();
        build
            .std("c11")
            .include(&src)
            .file(src.join("parser.c"))
            // Generated code: its warnings aren't ours to fix.
            .warnings(false);
        let scanner = src.join("scanner.c");
        if Path::new(&scanner).exists() {
            build.file(scanner);
        }
        build.compile(&format!("tree-sitter-{name}"));
    }
}
