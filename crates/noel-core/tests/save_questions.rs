//! What `C-x s` shows while it asks: the answers that display something
//! and ask again. The terminal oracle can't keep these as cases, as the
//! question names the file by its full path, which holds the recording's
//! temporary directory, and the echo area wraps it. The windows above
//! the echo area are compared with what the oracle Emacs showed for the
//! same keys at 80x24, recorded with the terminal oracle.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use noel_core::editor::Editor;
use noel_core::testing::{Harness, TempDir};
use noel_oracle::mask_screen;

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

/// Checks the windows (the rows above the echo area) against Emacs's,
/// and that the echo area, the rows below them, asks the question again,
/// followed by `after`.
fn check(rows: &[String], windows: &[&str], after: &str) {
    let n = windows.len();
    assert_eq!(&rows[..n], windows, "{}", rows.join("\n"));
    // A row continued by `\` joins the next; one word-wrapped after a
    // space, which the screen's text loses at a row's end, joins it with
    // one.
    let echo: String = rows[n..]
        .iter()
        .map(|r| match r.strip_suffix('\\') {
            Some(r) => r.to_string(),
            None => format!("{r} "),
        })
        .collect();
    let echo = echo.trim_end();
    assert!(echo.starts_with("Save file "), "{echo}");
    assert!(
        echo.ends_with(&format!(
            "? (y, n, !, ., q, M-~, C-r, C-f, d or C-h){after}"
        )),
        "{echo}"
    );
}

/// An 80x24 harness with the author's settings the recordings had: long
/// lines truncated, the echo area word-wrapped, and C-v keeping point's
/// row and no context lines.
fn harness() -> Harness {
    Harness::with_size(80, 24)
        .set("truncate-lines", "t")
        .set("word-wrap", "t")
        .set("scroll-preserve-screen-position", "t")
        .set("next-screen-context-lines", "0")
}

/// A directory for the files whose name makes the question wrap onto a
/// second line, as the recordings' long temporary directory did.
const DIR: &str = "a-directory-whose-name-makes-the-question-wrap";

/// Keep the displayed path's length fixed, so the question takes the
/// same rows as in the recording, regardless of TMPDIR or the PID.
fn screen_directory(extra: usize) -> (TempDir, PathBuf) {
    let temp = TempDir::new_in("/tmp", "save-question");
    let padding = 69 + extra - temp.path().as_os_str().len() - 1;
    let path = temp.path().join("d".repeat(padding));
    (temp, path)
}

fn blank(n: usize) -> Vec<&'static str> {
    vec![""; n]
}

#[test]
fn help_shows_the_answers_and_asks_again() {
    let (_temp, dir) = screen_directory(0);
    let h = harness().file(dir.join("t.txt").to_str().unwrap(), "one\n");
    let rows = screen(h, "x C-x s C-h");
    // The question, wrapped after a space with word-wrap, takes three rows.
    let mut want = vec!["xone"];
    want.extend(blank(8));
    want.push("-UU-:**- F1  t.txt          All L1     (Text) ----------------------------------");
    want.extend([
        "Type SPC or y to save the current buffer;",
        "DEL or n to skip the current buffer;",
        "RET or q to skip the current and all remaining buffers;",
        "C-g to quit (cancel the whole command);",
        "! to save all remaining buffers;",
        "M-~ to skip this buffer and mark it unmodified;",
        "C-r to view this buffer;",
        "C-f to view this buffer and quit;",
        "d to view changes in this buffer;",
        "or . (period) to save the current buffer and exit.",
        "-UUU:%%- F1  *Help*         All L1     (Help) ----------------------------------",
    ]);
    check(&rows, &want, "");
}

#[test]
fn another_key_asks_again_after_its_hint() {
    // The hint follows the question in the minibuffer, which grows to a
    // third line for it: a longer directory makes it wrap there, as the
    // recording's longer temporary directory did.
    let (_temp, dir) = screen_directory(15);
    let h = harness().file(dir.join("t.txt").to_str().unwrap(), "one\n");
    let rows = screen(h, "x C-x s z");
    let mut want = vec!["xone"];
    want.extend(blank(19));
    want.push("-UU-:**- F1  t.txt          All L1     (Text) ----------------------------------");
    check(&rows, &want, "  [Type C-h for help]");
}

#[test]
fn c_r_shows_the_buffer_and_asks_again() {
    let (_temp, dir) = screen_directory(0);
    let h = harness()
        .file(dir.join("a.txt").to_str().unwrap(), "a\n")
        .file(dir.join("b.txt").to_str().unwrap(), "b\n");
    let rows = screen(h, "x C-x C-f b.txt RET C-x s C-r");
    let mut want = vec!["b"];
    want.extend(blank(8));
    want.push("-UU-:--- F1  b.txt          All L1     (Text) ----------------------------------");
    want.push("xa");
    want.extend(blank(9));
    want.push("-UU-:**- F1  a.txt          All L1     (Text) ----------------------------------");
    check(&rows, &want, "");
}

#[test]
fn the_hint_is_logged() {
    let mut h = harness().file(&format!("{DIR}/t.txt"), "one\n");
    h.type_keys("x C-x s z y");
    let log = h.ed.buf(h.ed.messages).contents();
    assert!(log.contains("Type C-h for help"), "{log}");
}

#[test]
fn what_the_answers_show_goes_away_after() {
    for keys in ["x C-x s d y", "x C-x s C-h y", "x C-x s ? n"] {
        let h = harness().file("t.txt", "one\n").keys(keys);
        assert_eq!(h.ed.tree.leaves().len(), 1, "{keys}");
    }
    // C-f quits, showing the buffer asked about in the selected window.
    let h = harness()
        .file("a.txt", "a\n")
        .file("b.txt", "b\n")
        .keys("x C-x C-f b.txt RET C-x s C-f");
    assert_eq!(h.ed.tree.leaves().len(), 1);
    assert_eq!(h.ed.cur().name, "a.txt");
    assert_eq!(h.message().as_deref(), Some("Quit"));
}

#[test]
fn positions_follow_edits_made_while_asking() {
    // As when saving formats the buffer: the restored window shows the
    // buffer where its text went, not at the old offsets.
    let mut h = harness()
        .file("t.txt", "one\ntwo\nthree\n")
        .keys("C-x 2 C-x o M-> C-x o C-n");
    let other = *h
        .ed
        .tree
        .leaves()
        .iter()
        .find(|&&w| w != h.ed.selected)
        .unwrap();
    let (point, other_point) = (h.point(), h.ed.window_point(other));
    noel_core::commands::windows::save_windows(&mut h.ed);
    let scratch = h.ed.find_buffer("*scratch*").unwrap();
    noel_core::commands::windows::display_buffer(&mut h.ed, scratch);
    h.ed.insert_at(0, "zero\n").unwrap();
    noel_core::commands::windows::restore_windows(&mut h.ed);
    assert_eq!(h.ed.win(other).buffer, h.ed.current);
    assert_eq!(h.point(), point + 5);
    assert_eq!(h.ed.window_point(other), other_point + 5);
    // The window's history doesn't gain *scratch*.
    assert!(
        !h.ed
            .win(other)
            .prev_buffers
            .iter()
            .any(|p| p.buffer == scratch),
        "{:?}",
        h.ed.win(other).prev_buffers
    );
    let b = h.ed.current;
    h.ed.check_markers(b);
}

#[test]
fn the_selected_window_keeps_its_scrolled_point() {
    // As in Emacs, which puts back its start and keeps the point C-v
    // left (file-save-some-buffers-scroll-other, and the terminal
    // oracle's save-some-buffers-scroll). The question, wrapped onto a
    // second row, makes the window a row shorter for the C-v than without
    // it, so the points differ by that.
    let text: String = (1..=100).map(|i| format!("line {i}\n")).collect();
    let scrolled = harness().file("t.txt", &text).keys("x C-v");
    let asked = harness().file("t.txt", &text).keys("x C-x s C-v n");
    assert!(scrolled.point() > 1 && asked.point() > 1);
    assert!(asked.point() < scrolled.point());
    assert_eq!(asked.ed.window_start(asked.ed.selected), 0);
}

#[test]
fn a_key_ends_the_hint() {
    let h = harness().file("t.txt", "one\n").keys("x C-x s z y");
    assert!(h.ed.echo.temp_message.is_none());
}

#[test]
fn undoing_a_comment_in_a_region_keeps_other_edits_in_the_exit_question() {
    // The batch case fuzz-config-undo-shift-only checks the modified
    // flag. Here also verify the prompt and the contents saved on exit.
    let mut h = Harness::new()
        .file("Dockerfile", "FROM alpine\nCOPY café .\nRUN ls\n")
        .keys("C-n C-x C-; M-< x C-n C-a C-SPC C-n C-/ C-x C-c C-g");
    assert!(h.ed.exiting.is_none());
    assert!(h.ed.cur().is_modified());
    h.type_keys("C-x C-c y");
    assert_eq!(h.ed.exiting, Some(0));
    assert_eq!(
        std::fs::read_to_string(h.dir.path().join("Dockerfile")).unwrap(),
        "xFROM alpine\nCOPY café .\nRUN ls\n"
    );
}

#[test]
fn an_undefined_key_cannot_silence_the_exit_question() {
    // The oracle stops recording before the Emacs process exits.
    let mut h = Harness::new()
        .file("note.txt", "old\n")
        .keys("X C-x ~ C-x C-c C-g");
    assert!(h.ed.exiting.is_none());
    assert!(h.ed.cur().is_modified());
    h.type_keys("C-x C-c y");
    assert_eq!(h.ed.exiting, Some(0));
    assert_eq!(
        std::fs::read_to_string(h.dir.path().join("note.txt")).unwrap(),
        "Xold\n"
    );
}
