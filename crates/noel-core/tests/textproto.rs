//! Editing Protocol Buffers' text format (design §15.1).
//!
//! No oracle covers these: neither the oracle Emacs nor the author's
//! has a mode for the format. The mode is noel's own, and edits as
//! protobuf-ts-mode does, generic nesting, two columns a level, and a
//! `RET` that reindents the line it ends, but with spaces.

use noel_core::testing::Harness;

#[test]
fn a_textproto_file_is_in_its_mode() {
    let mut h = Harness::new().file("fleet.textproto", "name: \"west\"\n");
    h.run();
    assert!(h.screen().contains("(Text-Proto)"), "{}", h.screen());
}

#[test]
fn ret_indents_a_message_and_its_closing_brace() {
    let mut h = Harness::new().file("fleet.txtpb", "");
    h.type_keys("p o o l SPC { RET s i z e : SPC 2 RET } RET");
    assert_eq!(h.text(), "pool {\n  size: 2\n}\n");
}

#[test]
fn tab_indents_a_list_and_a_continued_string() {
    let mut h = Harness::new().file(
        "fleet.pbtxt",
        "pool <\nzones: [\n\"a\",\n\"b\"\n]\ndoc:\n\"one \"\n\"two\"\n>\n",
    );
    h.type_keys("C-x h C-M-\\");
    assert_eq!(
        h.text(),
        "pool <\n  zones: [\n    \"a\",\n    \"b\"\n  ]\n  doc:\n    \"one \"\n    \"two\"\n>\n"
    );
}

#[test]
fn comments_start_with_a_number_sign() {
    let mut h = Harness::new().file("fleet.textproto", "size: 2\n");
    h.type_keys("M-; x");
    assert_eq!(h.text(), "size: 2                         # x\n");
    let mut h = Harness::new().file("fleet.textproto", "pool {\n  size: 2\n}\n");
    h.type_keys("C-n C-x C-;");
    assert_eq!(h.text(), "pool {\n  # size: 2\n}\n");
}

#[test]
fn sexps_are_values_and_messages() {
    let mut h = Harness::new().file("fleet.textproto", "pool { doc: \"a # b\" }\nnext: [1, 2]\n");
    h.type_keys("C-M-f C-M-f");
    assert_eq!(h.point(), "pool { doc: \"a # b\" }".len());
    h.type_keys("C-M-b C-f C-M-f C-M-f");
    assert_eq!(h.point(), "pool { doc: \"a # b\"".len());
}
