//! `*Diff*` from `diff-buffer-with-file`. The batch oracle covers the
//! prompts, the messages and the buffers (`file-diff-buffer-with-file-*`),
//! but `*Diff*`'s text holds a temporary file's name and the time, so it
//! is checked here, allowing the installed diff's labels or timestamped headers.

use noel_core::testing::Harness;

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
    let copy = lines[0].rsplit(' ').next().unwrap();
    assert!(copy.contains("/buffer-content-"), "{text}");
    if lines[0].starts_with("diff -u --label ") {
        assert_eq!(
            lines[0],
            format!("diff -u --label {path} --label \\#\\<buffer\\ t.txt\\> {path} {copy}")
        );
        assert_eq!(lines[1], format!("--- {path}"));
        assert_eq!(lines[2], "+++ #<buffer t.txt>");
    } else {
        assert_eq!(lines[0], format!("diff -u {path} {copy}"));
        // Without --label, diff appends timestamps after a tab.
        let (old, old_time) = lines[1].split_once('\t').expect("old file's timestamp");
        let (new, new_time) = lines[2].split_once('\t').expect("copy's timestamp");
        assert_eq!(old, format!("--- {path}"));
        assert_eq!(new, format!("+++ {copy}"));
        assert!(!old_time.is_empty() && !new_time.is_empty());
    }
    assert_eq!(&lines[3..7], ["@@ -1,2 +1,2 @@", "-one", "+xone", " two"]);
    assert_eq!(lines[7], "");
    assert!(lines[8].starts_with("Diff finished.  "), "{text}");
    assert_eq!(lines.len(), 9);
    // The copy of the buffer is gone.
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
fn n_centres_a_hunk_whose_end_isnt_in_view() {
    // easy-mmode's `(recenter '(0))`, which is C-u C-l: a C-l, which
    // centres too, then moves nothing.
    let lines: String = (1..=80).map(|i| format!("line {i}\n")).collect();
    let next = |more: &str| {
        let mut h = Harness::new()
            .file("t.txt", &lines)
            .keys("x C-u 40 C-n")
            .paste(&"new\n".repeat(30));
        h.type_keys("M-x diff-buffer-with-file RET RET C-x o n n");
        h.type_keys(more);
        assert_eq!(line_at_point(&h), "@@ -38,7 +38,37 @@");
        // The lines above point in the window, as the header's file
        // names differ in length from one run to the next.
        let start = h.ed.window_start(h.ed.selected);
        assert!(start > 0);
        h.ed.cur()
            .text
            .slice_string(start..h.point())
            .lines()
            .count()
    };
    assert_eq!(next(""), next("C-l"));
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

#[test]
fn running_the_diff_again_starts_its_windows_at_the_top() {
    let h = Harness::new().file("t.txt", "one\n").keys(
        "x M-x diff-buffer-with-file RET RET C-x o M-> C-x o y M-x diff-buffer-with-file RET RET",
    );
    let d = h.ed.find_buffer("*Diff*").unwrap();
    let w = h.ed.windows_showing(d)[0];
    assert_eq!(h.ed.window_point(w), 0);
    assert_eq!(h.ed.window_start(w), 0);
    // Erased and filled, as Emacs leaves it.
    assert!(h.ed.buf(d).is_modified());
}

#[test]
fn tab_and_counts_move_between_hunks() {
    let mut h = two_hunks();
    h.type_keys("TAB");
    assert_eq!(line_at_point(&h), "@@ -1,4 +1,4 @@");
    // A count of 0 stays put.
    h.type_keys("C-u 0 n C-u 0 p");
    assert_eq!(line_at_point(&h), "@@ -1,4 +1,4 @@");
    assert_eq!(h.message(), None);
    // Past the last header, n goes to the end of the hunk at point,
    // which here is where the next one starts.
    h.type_keys("C-u 2 n");
    assert_eq!(line_at_point(&h), "@@ -17,4 +17,4 @@");
    h.type_keys("n");
    assert_eq!(line_at_point(&h), "");
    h.type_keys("S-TAB");
    assert_eq!(line_at_point(&h), "@@ -17,4 +17,4 @@");
}

#[test]
fn p_in_a_header_with_context_doesnt_find_it() {
    // A read-only diff file gets the same keys. Point in the context
    // after the header's `@@` is still inside the header's match, which
    // runs to the end of the line.
    let h = Harness::new()
        .file(
            "a.diff",
            "--- a\n+++ b\n@@ -1,2 +1,2 @@ fn main()\n-x\n+y\n z\n",
        )
        .keys("C-x C-q C-n C-n C-e M-b p");
    assert_eq!(h.message().as_deref(), Some("No previous hunk"));
}

#[test]
fn file_navigation_distinguishes_git_metadata_from_the_header() {
    // The batch case format reserves lines starting with "--- ".
    let a =
        "diff --git a/a b/a\nindex 123..456 100644\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-old\n+new\n";
    let b = "diff --git a/b b/b\nindex 456..789 100644\n--- a/b\n+++ b/b\n@@ -1 +1 @@\n-b\n+c\n";
    let mut h = Harness::new()
        .file("a.diff", &format!("{a}{b}"))
        .keys("C-x C-q N N");
    assert_eq!(line_at_point(&h), "--- a/b");
    h.type_keys("P");
    assert_eq!(line_at_point(&h), "--- a/a");
    h.type_keys("} C-M-a");
    assert_eq!(h.point(), a.len());
    h.ed.cur_mut().text.narrow(a.len()..a.len() + b.len());
    h.type_keys("{");
    assert_eq!(h.message().as_deref(), Some("No previous file"));
    assert_eq!(h.point(), a.len());
    h.type_keys("C-M-e");
    assert_eq!(h.point(), a.len() + b.len());
}

#[test]
fn a_file_gone_from_disk_is_a_diff_error() {
    let h = Harness::new().file("t.txt", "one\n");
    std::fs::remove_file(h.dir.path().join("t.txt")).unwrap();
    let h = h.keys("M-x diff-buffer-with-file RET RET");
    let text = diff_text(&h);
    assert!(
        text.lines()
            .any(|l| l.starts_with("Diff finished (diff error).  ")),
        "{text}"
    );
}

/// The question and input while `C-c C-c` waits, recorded at input's end.
fn question(mut h: Harness, keys: &str) -> (String, String) {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(None));
    let s = seen.clone();
    h.ed.on_input_closed = Some(Box::new(move |ed: &mut noel_core::editor::Editor| {
        let input = ed.minibuffer_contents();
        *s.borrow_mut() = ed.mini.as_ref().map(|m| (m.prompt.clone(), input));
    }));
    h.type_keys(keys);
    seen.borrow_mut().take().expect("a question")
}

#[test]
fn goto_source_asks_for_a_file_it_cant_find() {
    // As the oracle Emacs asks. The batch oracle can't keep these: while it
    // asks, Emacs has point at the top of the diff, in a save-excursion.
    let h = Harness::new().file("p.diff", "@@ -1,2 +1,2 @@\n-one\n+ONE\n two\n");
    let dir = h.dir.path().display().to_string();
    assert_eq!(
        question(h, "C-n C-c C-c"),
        (format!("Use file {dir}: "), dir.clone())
    );
    let h = Harness::new().file(
        "p.diff",
        "diff -u a/gone.txt b/gone.txt\n@@ -1,2 +1,2 @@\n-one\n+ONE\n two\n",
    );
    let dir = h.dir.path().display().to_string();
    // The harness's directory is its home, which the input abbreviates.
    assert_eq!(
        question(h, "C-n C-n C-c C-c"),
        (
            format!("Use file {dir}/b/gone.txt: "),
            "~/b/gone.txt".to_string()
        )
    );
}

#[test]
fn goto_source_finds_a_big_hunk() {
    // Too big for an oracle case to keep: a hunk adding 8000 lines (200
    // KB), which ignoring case are past the search automaton's default
    // limit. The oracle Emacs finds them, after the line they follow.
    let lines: String = (1..=8000)
        .map(|i| format!("line {i} of the big hunk\n"))
        .collect();
    let added: String = lines.lines().map(|l| format!("+{l}\n")).collect();
    let h = Harness::new()
        .file(
            "p.diff",
            &format!("diff -u a/t.txt b/t.txt\n@@ -1,1 +1,8001 @@\n zero\n{added}"),
        )
        .file("t.txt", &format!("zero\n{lines}"))
        .keys("C-n C-n C-n C-n C-c C-c");
    assert_eq!(h.ed.cur().name, "t.txt");
    assert_eq!(h.message(), None);
    // On the second added line, as point is.
    assert_eq!(h.point(), "zero\nline 1 of the big hunk\n".len());
}
