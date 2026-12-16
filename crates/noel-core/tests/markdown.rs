//! Markdown state the batch oracle can't see, including imenu's live
//! markers, hidden markup and the destination of a displayed table.

use noel_core::testing::Harness;

#[test]
fn changing_mode_frees_the_old_index() {
    // The command loop checks the marker count after each command.
    let mut h = Harness::new().file(
        "a.html",
        "<!-- -*- mode: html -*- -->\n<div><p>One</p></div>\n",
    );
    h.type_keys("M-g i C-g");
    h.type_keys("M-x markdown-ts-mode RET");
    assert_eq!(h.ed.cur().mode.command(), "markdown-ts-mode");
}

#[test]
fn view_hides_markup_and_can_show_it_again() {
    let mut h = Harness::new()
        .file("notes.md", "# Title\n\n**bold** &para;  \ntext\n")
        .keys("M-x markdown-ts-view-mode RET");
    assert!(h.screen().contains("bold ¶"), "{}", h.screen());
    assert!(!h.screen().contains("**bold**"));
    assert!(!h.screen().contains("¶¶"));
    h.type_keys("C-c C-x C-m");
    assert!(h.screen().contains("**bold** &para;"));
}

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
