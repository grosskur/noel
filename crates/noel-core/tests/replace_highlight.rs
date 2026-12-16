//! The keys and matches of `query-replace`. The terminal
//! oracle can't tell `lazy-highlight` from `isearch` in its recordings'
//! colors, so the ranges are checked here.

use std::cell::RefCell;
use std::rc::Rc;

use noel_core::editor::Editor;
use noel_core::testing::Harness;

/// The highlighted ranges and faces while `keys` leave `query-replace`
/// asking.
fn highlights(text: &str, keys: &str) -> Vec<(std::ops::Range<usize>, &'static str)> {
    let mut h = Harness::new().file("t.txt", text);
    let captured = Rc::new(RefCell::new(Vec::new()));
    let c = captured.clone();
    h.ed.on_input_closed = Some(Box::new(move |ed: &mut Editor| {
        let len = ed.cur().len();
        *c.borrow_mut() = ed.replace_faces(ed.selected, 0..len);
    }));
    h.type_keys(keys);
    captured.take()
}

#[test]
fn a_word_match_overlapping_one_off_the_boundaries_is_highlighted() {
    // "a a" at 7 starts inside "ba"; the one at 9 is whole words.
    let faces = highlights("a a x ba a a\n", "C-u M-% a SPC a RET x RET");
    assert!(faces.contains(&(9..12, "lazy-highlight")), "{faces:?}");
    assert!(faces.contains(&(0..3, "query-replace")), "{faces:?}");
    assert!(!faces.iter().any(|(r, _)| r.start == 7), "{faces:?}");
}

// Batch Emacs consumes the key following C-x while reading an answer.
// Noel must keep that key: dropping f in C-x f 40 RET would run
// kill-buffer-and-window and answer its save prompt instead.
#[test]
fn a_prefix_ending_query_replace_still_starts_a_complete_command() {
    use noel_core::settings::s;
    for (answer, expected) in [("y", "One two\n"), ("n", "one two\n")] {
        let mut h = Harness::new().file("t.txt", "one two\n");
        h.type_keys(&format!("M-% o RET O RET {answer} C-x f 4 0 RET"));
        assert_eq!(h.text(), expected);
        assert_eq!(h.ed.get::<s::FillColumn>(), 40);
    }
}

// The same batch input issue can turn C-x C-x followed by an
// isearch into a write-file prompt.
#[test]
fn exchange_point_and_mark_after_query_replace() {
    let mut h = Harness::new().file("t.txt", "one two\n");
    h.type_keys("M-% o RET O RET y C-x C-x");
    assert_eq!(h.text(), "One two\n");
    assert_eq!(h.ed.point(), 0);
    assert!(h.ed.region_active());
}
