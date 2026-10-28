//! `*Diff*` from `diff-buffer-with-file`. The batch oracle covers the
//! prompts, the messages and the buffers (`file-diff-buffer-with-file-*`),
//! but `*Diff*`'s text holds a temporary file's name and the time, so it
//! is checked here, against the layout Emacs 30.1 gives it, with GNU diff.

use gmacs_core::testing::Harness;

fn diff_text(h: &Harness) -> String {
    let b = h.ed.find_buffer("*Diff*").expect("*Diff* exists");
    h.ed.buf(b).contents()
}

#[test]
fn shows_the_command_the_diff_and_when_it_finished() {
    let h = Harness::new()
        .file("t.txt", "one\ntwo\n")
        .keys("x M-x diff-buffer-with-file RET RET");
    let text = diff_text(&h);
    let path = h.dir.path().join("t.txt").display().to_string();
    let lines: Vec<&str> = text.lines().collect();
    let command = format!("diff -u --label {path} --label \\#\\<buffer\\ t.txt\\> {path} ");
    assert!(lines[0].starts_with(&command), "{text}");
    assert!(lines[0].contains("/buffer-content-"), "{text}");
    assert_eq!(
        &lines[1..7],
        [
            format!("--- {path}").as_str(),
            "+++ #<buffer t.txt>",
            "@@ -1,2 +1,2 @@",
            "-one",
            "+xone",
            " two",
        ]
    );
    assert_eq!(lines[7], "");
    assert!(lines[8].starts_with("Diff finished.  "), "{text}");
    assert_eq!(lines.len(), 9);
    // The copy of the buffer is gone.
    let copy = lines[0].rsplit(' ').next().unwrap();
    assert!(!std::path::Path::new(copy).exists());
    let d = h.ed.find_buffer("*Diff*").unwrap();
    assert!(h.ed.buf(d).text.is_read_only());
    assert_eq!(h.ed.buf(d).mode.name(), "Diff");
}

#[test]
fn says_when_there_are_no_differences() {
    let h = Harness::new()
        .file("t.txt", "one\n")
        .keys("M-x diff-buffer-with-file RET RET");
    let text = diff_text(&h);
    assert!(
        text.lines()
            .any(|l| l.starts_with("Diff finished (no differences).  ")),
        "{text}"
    );
}

/// A buffer with two hunks, its first and last lines changed, shown in
/// `*Diff*`, which is then selected.
fn two_hunks() -> Harness {
    let lines: String = (1..=20).map(|i| format!("line {i}\n")).collect();
    Harness::new()
        .file("t.txt", &lines)
        .keys("x M-> M-b M-b x M-x diff-buffer-with-file RET RET C-x o")
}

fn line_at_point(h: &Harness) -> String {
    let t = &h.ed.cur().text;
    let p = h.point();
    t.slice_string(t.bol(p)..t.eol(p))
}

#[test]
fn n_and_p_move_between_hunks() {
    let mut h = two_hunks();
    assert_eq!(h.ed.cur().name, "*Diff*");
    h.type_keys("n");
    assert_eq!(line_at_point(&h), "@@ -1,4 +1,4 @@");
    h.type_keys("n");
    assert_eq!(line_at_point(&h), "@@ -17,4 +17,4 @@");
    // From the last hunk's header, n goes to the end of the hunk.
    h.type_keys("n");
    assert_eq!(line_at_point(&h), "");
    h.type_keys("n");
    assert_eq!(h.message().as_deref(), Some("No next hunk"));
    h.type_keys("p p");
    assert_eq!(line_at_point(&h), "@@ -1,4 +1,4 @@");
    h.type_keys("p");
    assert_eq!(h.message().as_deref(), Some("No previous hunk"));
}

#[test]
fn g_runs_the_diff_again() {
    let mut h = two_hunks();
    h.type_keys("C-x o M-< C-k C-x o g");
    assert_eq!(h.ed.cur().name, "*Diff*");
    let text = h.ed.cur().contents();
    assert!(text.contains("-line 1\n+\n"), "{text}");
}

#[test]
fn q_quits_the_window() {
    let mut h = two_hunks();
    assert_eq!(h.ed.tree.leaves().len(), 2);
    h.type_keys("q");
    assert_eq!(h.ed.tree.leaves().len(), 1);
    assert_eq!(h.ed.cur().name, "t.txt");
}
