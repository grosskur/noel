//! Snapshots of screens the Emacs oracle can't record: noel's own help
//! text and command set, config warnings, long-line layout, and frames
//! that shrink, as the terminal oracle keeps a case at one size. After an
//! intended change, rewrite them with `INSTA_UPDATE=always cargo test -p
//! noel-core --test screens` and review the diff.

use std::cell::RefCell;
use std::rc::Rc;

use noel_core::editor::Editor;
use noel_core::testing::Harness;
use noel_oracle::mask_screen;

/// Types `keys` and returns the screen when they run out, before an open
/// prompt unwinds, once timed messages are gone, with the clock masked.
fn screen(mut h: Harness, keys: &str) -> String {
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
}

fn notes() -> Harness {
    Harness::new().file("a/notes.txt", "Some notes.\n\tIndented.\n")
}

#[test]
fn describe_key() {
    insta::assert_snapshot!(screen(notes(), "C-h k C-f"));
}

#[test]
fn describe_variable() {
    insta::assert_snapshot!(screen(notes(), "C-h v fill-column RET"));
}

#[test]
fn buffer_list() {
    let h = notes().file("b/notes.txt", "Other notes.\n");
    insta::assert_snapshot!(screen(h, "C-x C-f ../b/notes.txt RET x C-x C-b"));
}

#[test]
fn execute_extended_command_completions() {
    insta::assert_snapshot!(screen(notes(), "M-x f i n d - TAB"));
}

#[test]
fn config_warnings() {
    let mut h = notes();
    let warnings = noel_core::config::apply_config(
        &mut h.ed,
        "[settings]\nfill-column = \"wide\"\nno-such-setting = 1\n\n[keys.global]\n\"C-c x\" = \"no-such-command\"\n",
        std::path::Path::new("config.toml"),
    );
    noel_core::config::show_warnings(&mut h.ed, &warnings);
    insta::assert_snapshot!(screen(h, ""));
}

/// A line over `long-line-threshold` of 3-byte characters: each layout
/// segment of 32 rows' worth of bytes ends in a short row.
#[test]
fn long_line_segments() {
    let mut line = "€".repeat(20_000);
    line.push('\n');
    let mut h = Harness::with_size(40, 16).file("long.txt", &line);
    // Continued, not truncated as the author's lines are.
    h.ed.settings.user.insert(
        noel_core::settings::SettingId::TruncateLines,
        noel_core::settings::Value::Bool(false),
    );
    insta::assert_snapshot!(screen(h, "C-v"));
}

/// Two windows in a frame that shrinks.
fn shrunk(cols: u16, rows: u16, keys: &str) -> String {
    let h = Harness::new()
        .file("a.txt", "one\ntwo\nthree\n")
        .keys(keys)
        .resize(cols, rows);
    screen(h, "")
}

/// With no room for `window-min-height`, windows shrink to the safe
/// minimum, as Emacs's `resize_frame_windows` has them.
#[test]
fn windows_shrink_below_their_minimum_height() {
    insta::assert_snapshot!(shrunk(40, 6, "C-x 2"));
}

/// With no room for that either, the frame shows what fits of them.
#[test]
fn windows_too_many_for_the_frame_are_cut_off() {
    insta::assert_snapshot!(shrunk(40, 3, "C-x 2 C-x 2"));
}

#[test]
fn windows_too_wide_for_the_frame_are_cut_off() {
    insta::assert_snapshot!(shrunk(7, 6, "C-x 3 C-x 3"));
}
