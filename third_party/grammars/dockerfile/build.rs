use std::path::Path;

fn main() {
    let src = Path::new("src");
    let parser = src.join("parser.c");
    let scanner = src.join("scanner.c");

    println!("cargo:rerun-if-changed={}", parser.display());
    let mut build = cc::Build::new();
    build
        .std("c11")
        .include(src)
        .file(&parser)
        // Generated code: its warnings aren't ours to fix.
        .warnings(false);
    if scanner.exists() {
        println!("cargo:rerun-if-changed={}", scanner.display());
        build.file(&scanner);
    }
    build.compile("tree-sitter-dockerfile");
}
