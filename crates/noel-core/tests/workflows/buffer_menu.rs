use super::*;

// The batch oracle records only the selected buffer. Check the other
// window and the lifetime of the menu after each command, too.
#[test]
fn buffer_menu_preview_and_select() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "buffer_menu_preview_and_select");
    let mut h = Harness::new()
        .file("draft.txt", "Draft text.\n")
        .file("plan.txt", "Plan text.\n");
    let draft = h.ed.current;
    let original = h.ed.selected;
    h.type_keys("C-x C-f plan.txt RET C-x C-b C-x o");
    let menu = h.ed.current;
    let list = h.ed.selected;
    assert_ne!(list, original);
    assert_eq!(h.ed.buf(menu).name, "*Buffer List*");

    h.type_keys("n C-o");
    assert_eq!(h.ed.selected, list);
    assert_eq!(h.ed.current, menu);
    assert_eq!(h.ed.win(original).buffer, draft);

    h.type_keys("o");
    assert_eq!(h.ed.selected, original);
    assert_eq!(h.ed.current, draft);
    assert_eq!(h.ed.win(list).buffer, menu);

    h.type_keys("C-x o 1");
    assert_eq!(h.ed.current, draft);
    assert!(h.ed.tree.is_single());
    assert_eq!(h.ed.buffer_list.last(), Some(&menu));
}

// The S and D marks are independent. Exercising the columns in a live
// menu also checks the files-only filter between the two marks.
#[test]
fn buffer_menu_pending_marks() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "buffer_menu_pending_marks");
    let mut h = Harness::new()
        .file("draft.txt", "Draft text.\n")
        .file("plan.txt", "Plan text.\n");
    let draft = h.ed.current;
    h.type_keys("x C-x C-f plan.txt RET C-u C-x C-b C-x o n s p % d");
    assert_eq!(h.text().lines().count(), 2);
    assert!(
        h.text()
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("D%S draft.txt")
    );
    assert!(h.ed.buf(draft).is_read_only());
    assert!(h.ed.cur().is_modified());

    h.type_keys("DEL");
    assert!(
        h.text()
            .lines()
            .nth(1)
            .unwrap()
            .starts_with(" %* draft.txt")
    );
    assert!(h.ed.buf(draft).is_modified());

    h.type_keys("~");
    assert_eq!(h.text().lines().count(), 2);
    assert!(
        h.text()
            .lines()
            .nth(1)
            .unwrap()
            .starts_with(" %  draft.txt")
    );
    assert!(!h.ed.buf(draft).is_modified());

    h.type_keys("C-u ~ d g");
    assert!(h.ed.buf(draft).is_modified());
    assert!(!h.ed.cur().is_modified());
    assert!(
        h.text()
            .lines()
            .nth(1)
            .unwrap()
            .starts_with(" %* draft.txt")
    );
}
