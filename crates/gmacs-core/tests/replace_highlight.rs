//! The matches `query-replace` highlights while it asks. The terminal
//! oracle can't tell `lazy-highlight` from `isearch` in its recordings'
//! colors, so the ranges are checked here.

use std::cell::RefCell;
use std::rc::Rc;

use gmacs_core::editor::Editor;
use gmacs_core::testing::Harness;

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
