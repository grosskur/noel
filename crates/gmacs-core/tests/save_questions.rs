//! What `C-x s` shows while it asks: the answers that display something
//! and ask again. The terminal oracle can't keep these as cases, as the
//! question names the file by its full path, which holds the recording's
//! temporary directory, and the echo area wraps it. The windows above
//! the echo area are compared with what Emacs 30.1 showed for the same
//! keys at 80x24, recorded with the terminal oracle.

use std::cell::RefCell;
use std::rc::Rc;

use gmacs_core::editor::Editor;
use gmacs_core::testing::Harness;
use gmacs_oracle::mask_screen;

/// Types `keys` and returns the screen's rows when they run out, before
/// the question unwinds, once timed messages are gone.
fn screen(mut h: Harness, keys: &str) -> Vec<String> {
    let captured = Rc::new(RefCell::new(None));
    let c = captured.clone();
    h.ed.on_input_closed = Some(Box::new(move |ed: &mut Editor| {
        ed.expire_timed_messages();
        ed.redisplay();
        *c.borrow_mut() = ed.last_grid.clone();
    }));
    h.type_keys(keys);
    let grid = captured.borrow_mut().take().expect("a frame");
    mask_screen(&grid.to_text())
        .lines()
        .map(str::to_string)
        .collect()
}

/// Checks the windows (rows 0 to 21) against Emacs's, and that the echo
/// area asks the question again.
fn check(rows: &[String], windows: &[&str]) {
    assert_eq!(&rows[..22], windows, "{}", rows.join("\n"));
    let echo = format!("{}{}", rows[22].trim_end_matches('\\'), rows[23]);
    assert!(echo.starts_with("Save file "), "{echo}");
    assert!(
        echo.ends_with("? (y, n, !, ., q, C-r, C-f, d or C-h)"),
        "{echo}"
    );
}

/// A directory for the files whose name makes the question wrap onto a
/// second line, as the recordings' long temporary directory did.
const DIR: &str = "a-directory-whose-name-makes-the-question-wrap";

fn blank(n: usize) -> Vec<&'static str> {
    vec![""; n]
}

#[test]
fn help_shows_the_answers_and_asks_again() {
    let h = Harness::with_size(80, 24).file(&format!("{DIR}/t.txt"), "one\n");
    let rows = screen(h, "x C-x s C-h");
    let mut want = vec!["xone"];
    want.extend(blank(9));
    want.push("-UU-:**-  F1  t.txt          All   (1,1)      (Text) <time>");
    want.extend([
        "Type SPC or y to save the current buffer;",
        "DEL or n to skip the current buffer;",
        "RET or q to skip the current and all remaining buffers;",
        "C-g to quit (cancel the whole command);",
        "! to save all remaining buffers;",
        "C-r to view this buffer;",
        "C-f to view this buffer and quit;",
        "d to view changes in this buffer;",
        "or . (period) to save the current buffer and exit.",
        "",
        "-UUU:%%-  F1  *Help*         All   (1,0)      (Help) <time>",
    ]);
    check(&rows, &want);
}

#[test]
fn another_key_asks_again_after_its_hint() {
    let h = Harness::with_size(80, 24).file(&format!("{DIR}/t.txt"), "one\n");
    let rows = screen(h, "x C-x s z");
    let mut want = vec!["xone"];
    want.extend(blank(20));
    want.push("-UU-:**-  F1  t.txt          All   (1,1)      (Text) <time>");
    check(&rows, &want);
}

#[test]
fn c_r_shows_the_buffer_and_asks_again() {
    let h = Harness::with_size(80, 24)
        .file(&format!("{DIR}/a.txt"), "a\n")
        .file(&format!("{DIR}/b.txt"), "b\n");
    let rows = screen(h, "x C-x C-f b.txt RET C-x s C-r");
    let mut want = vec!["b"];
    want.extend(blank(9));
    want.push("-UU-:---  F1  b.txt          All   (1,0)      (Text) <time>");
    want.push("xa");
    want.extend(blank(9));
    want.push("-UU-:**-  F1  a.txt          All   (1,1)      (Text) <time>");
    check(&rows, &want);
}

#[test]
fn the_hint_is_logged() {
    let mut h = Harness::with_size(80, 24).file(&format!("{DIR}/t.txt"), "one\n");
    h.type_keys("x C-x s z y");
    let log = h.ed.buf(h.ed.messages).contents();
    assert!(log.contains("Type C-h for help."), "{log}");
}
