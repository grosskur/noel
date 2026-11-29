//! Editing tree-sitter's queries (design §15.1).
//!
//! No oracle covers these: Emacs opens a `*.scm` file as Scheme, and has
//! no mode for queries. The mode is noel's own, for the `*.scm` files
//! under a `queries` directory, and indents them as noel's own queries
//! are written.

use noel_core::testing::Harness;

#[test]
fn a_query_is_in_its_mode_and_scheme_is_text() {
    let mut h = Harness::new().file("queries/go/highlights.scm", "(comment) @comment\n");
    h.run();
    assert!(h.screen().contains("(TS-Query)"), "{}", h.screen());
    let mut h = Harness::new().file("fib.scm", "(define (fib n) n)\n");
    h.run();
    assert!(h.screen().contains("(Text)"), "{}", h.screen());
}

#[test]
fn ret_indents_a_pattern() {
    let mut h = Harness::new().file("queries/highlights.scm", "");
    h.type_keys(
        "( ( c a l l RET n a m e : SPC ( i d ) SPC @ f ) RET ( # e q ? SPC @ f SPC \" g \" ) )",
    );
    assert_eq!(h.text(), "((call\n   name: (id) @f)\n (#eq? @f \"g\"))");
}

#[test]
fn indent_region_lines_a_pattern_up() {
    let mut h = Harness::new().file(
        "queries/highlights.scm",
        "(assignment\nleft: (member\nobject: (identifier) @v))\n[\n\"if\"\n\"else\"\n] @keyword\n",
    );
    h.type_keys("C-x h C-M-\\");
    assert_eq!(
        h.text(),
        "(assignment\n  left: (member\n          object: (identifier) @v))\n[\n  \"if\"\n  \"else\"\n] @keyword\n"
    );
}

#[test]
fn comments_start_with_two_semicolons_and_one_is_a_comment_too() {
    let mut h = Harness::new().file("queries/highlights.scm", "(a) @b\n; (c) @d\n");
    h.type_keys("C-x C-; C-x C-;");
    assert_eq!(h.text(), ";; (a) @b\n(c) @d\n");
}

/// Uncommenting looks for the longest starter, `;;`, at a comment with
/// one `;`, and a character wider than a byte may follow that: random
/// keys typed a zero-width joiner there, and the two bytes ended inside
/// it. No oracle has this mode, which is noel's own.
#[test]
fn a_comment_of_one_semicolon_and_a_wide_character_is_uncommented() {
    let mut h = Harness::new().file("queries/highlights.scm", ";\u{200d}(c) @d\n");
    h.type_keys("C-x C-;");
    assert_eq!(h.text(), "\u{200d}(c) @d\n");
}

#[test]
fn a_capture_and_a_predicate_are_symbols() {
    let src = "((string) @string.special (#match? @string.special \"^x\"))\n";
    let mut h = Harness::new().file("queries/highlights.scm", src);
    h.type_keys("C-f C-M-f C-M-f");
    assert_eq!(h.point(), "((string) @string.special".len());
    h.type_keys("C-f C-f C-M-f");
    assert_eq!(h.point(), "((string) @string.special (#match?".len());
    h.type_keys("C-a C-M-f");
    assert_eq!(h.point(), src.len() - 1);
}
