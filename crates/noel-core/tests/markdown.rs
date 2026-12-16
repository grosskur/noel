//! The batch oracle cannot see where a table export is displayed.

use noel_core::testing::Harness;

#[test]
fn export_displays_and_reuses_the_output_buffer() {
    let mut h = Harness::new()
        .file("notes.md", "| a | b |\n|---|---|\n| x | y |\n")
        .keys("M-x markdown-ts-table-export-table-tsv RET");
    assert!(!h.screen().contains("*markdown-ts-table-export*"));
    h.type_keys("C-u M-x markdown-ts-table-export-table-csv RET");
    assert!(h.screen().contains("x,y"), "{}", h.screen());
    h.keys("C-x o").assert_text("a,b\nx,y\n");
}
