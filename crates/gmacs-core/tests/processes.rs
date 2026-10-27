//! Subprocesses and compilation (design §18), run headless with real
//! shell commands. The batch oracle can't record these: Emacs in batch
//! mode only runs a process's filter and sentinel while waiting for it,
//! and its timestamps differ on every run, so these tests check the
//! buffer against Emacs's format with the times masked.

use gmacs_core::process::{Program, SyncError, run_sync};
use gmacs_core::settings::{SettingId, Value};
use gmacs_core::testing::Harness;

/// A harness whose `compile-command` is `cmd`.
fn with_command(cmd: &str) -> Harness {
    let mut h = Harness::new().file("main.c", "int x;\n");
    h.ed.settings
        .user
        .insert(SettingId::CompileCommand, Value::Str(cmd.into()));
    h
}

fn compilation_text(h: &Harness) -> String {
    let b = h.ed.find_buffer("*compilation*").expect("*compilation*");
    mask(&h.ed.buf(b).contents())
}

/// Replaces the times and the duration, which change on every run.
fn mask(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(" at ") {
        let (head, tail) = rest.split_at(i + 4);
        out.push_str(head);
        let stamp = tail.get(..19).unwrap_or("");
        if stamp.len() == 19 && stamp.as_bytes()[13] == b':' && stamp.as_bytes()[16] == b':' {
            out.push_str("<time>");
            rest = &tail[19..];
        } else {
            rest = tail;
        }
    }
    out.push_str(rest);
    let mut masked = String::new();
    for line in out.split_inclusive('\n') {
        match line.find(", duration ") {
            Some(i) => {
                masked.push_str(&line[..i]);
                masked.push_str(", duration <d>\n");
            }
            None => masked.push_str(line),
        }
    }
    masked
}

fn mode_line_process(h: &Harness) -> String {
    let b = h.ed.find_buffer("*compilation*").unwrap();
    h.ed.buf(b)
        .mode_line_process
        .iter()
        .map(|(s, _)| s.as_str())
        .collect()
}

#[test]
fn compile_writes_header_output_and_footer() {
    let h = with_command("printf 'one\\ntwo\\n'")
        .keys("M-x compile RET")
        .wait_for_processes();
    let dir = h.ed.abbreviate(&h.ed.cur().default_directory);
    assert_eq!(
        compilation_text(&h),
        format!(
            "-*- mode: compilation; default-directory: \"{dir}/\" -*-\n\
             Compilation started at <time>\n\n\
             printf 'one\\ntwo\\n'\n\
             one\ntwo\n\n\
             Compilation finished at <time>, duration <d>\n"
        )
    );
    assert_eq!(mode_line_process(&h), ":exit [0] [0 0 0]");
    assert_eq!(h.message().as_deref(), Some("Compilation finished"));
    // Shown in another window, which isn't selected, from the top.
    assert_eq!(h.ed.buf(h.ed.current).name, "main.c");
    let b = h.ed.find_buffer("*compilation*").unwrap();
    let w = h.ed.windows_showing(b)[0];
    assert_eq!(h.ed.window_point(w), 0);
    assert!(h.screen().contains("(Compilation:exit [0] [0 0 0])"));
}

#[test]
fn compile_reports_a_failure() {
    let h = with_command("echo oops; exit 2")
        .keys("M-x compile RET")
        .wait_for_processes();
    assert!(
        compilation_text(&h).ends_with(
            "oops\n\nCompilation exited abnormally with code 2 at <time>, duration <d>\n"
        )
    );
    assert_eq!(mode_line_process(&h), ":exit [2] [0 0 0]");
    assert_eq!(
        h.message().as_deref(),
        Some("Compilation exited abnormally with code 2")
    );
}

#[test]
fn output_without_a_final_newline() {
    let h = with_command("printf abc")
        .keys("M-x compile RET")
        .wait_for_processes();
    assert!(
        compilation_text(&h).ends_with("\nabc\nCompilation finished at <time>, duration <d>\n")
    );
}

#[test]
fn carriage_returns_start_the_line_over() {
    let h = with_command("printf '10%%\\r50%%\\rdone\\r\\nnext\\n'")
        .keys("M-x compile RET")
        .wait_for_processes();
    assert!(compilation_text(&h).contains("\ndone\nnext\n\nCompilation finished"));
}

#[test]
fn kill_compilation_interrupts_it() {
    let h = with_command("sleep 10")
        .keys("M-x compile RET C-x o C-c C-k")
        .wait_for_processes();
    assert!(compilation_text(&h).ends_with("\nCompilation interrupt at <time>, duration <d>\n"));
    assert_eq!(mode_line_process(&h), ":signal [2] [0 0 0]");
    // Nothing left to kill.
    let h = h.keys("C-c C-k");
    assert_eq!(
        h.message().as_deref(),
        Some("The compilation process is not running")
    );
}

#[test]
fn a_new_compilation_asks_to_kill_the_running_one() {
    let h = with_command("sleep 10").keys("M-x compile RET");
    assert!(h.ed.procs.compiling());
    assert!(h.screen().contains("[Compiling] (C/*l)"));
    let h = h.keys("M-x compile RET n");
    assert_eq!(
        h.message().as_deref(),
        Some("Cannot have two processes in ‘*compilation*’ at once")
    );
    let mut h = h;
    h.ed.settings
        .user
        .insert(SettingId::CompileCommand, Value::Str("echo second".into()));
    let h = h.keys("M-x compile RET y").wait_for_processes();
    let text = compilation_text(&h);
    assert!(
        text.contains("echo second\nsecond\n\nCompilation finished"),
        "{text}"
    );
    assert!(!text.contains("sleep"));
    assert!(!h.ed.procs.compiling());
}

#[test]
fn recompile_runs_it_again_in_the_same_directory() {
    let h = with_command("echo $PWD")
        .keys("M-x compile RET")
        .wait_for_processes();
    let first = compilation_text(&h);
    let h = h.keys("C-x o g").wait_for_processes();
    assert_eq!(compilation_text(&h), first);
}

#[test]
fn compile_saves_modified_buffers_first() {
    let h = with_command("cat main.c")
        .keys("i n t SPC y ; RET M-< M-x compile RET")
        .wait_for_processes();
    assert!(compilation_text(&h).contains("cat main.c\nint y;\nint x;\n\nCompilation"));
    assert!(!h.ed.cur().is_modified());
}

#[test]
fn the_compilation_window_gets_its_height() {
    let h = Harness::with_size(80, 40).file("main.c", "int x;\n");
    let mut h = h.keys("C-x 2");
    h.ed.settings
        .user
        .insert(SettingId::CompileCommand, Value::Str("true".into()));
    let h = h.keys("M-x compile RET").wait_for_processes();
    let b = h.ed.find_buffer("*compilation*").unwrap();
    let w = h.ed.windows_showing(b)[0];
    assert_eq!(h.ed.tree.rect(w).unwrap().h, 15);
}

#[test]
fn processes_see_term_dumb_and_gmacs() {
    let h = with_command("echo $TERM $GMACS")
        .keys("M-x compile RET")
        .wait_for_processes();
    assert!(compilation_text(&h).contains("\ndumb 1\n"));
}

#[test]
fn run_sync_merges_output_and_feeds_input() {
    let mut h = Harness::new();
    let dir = h.ed.cur().default_directory.clone();
    let out = run_sync(
        &mut h.ed,
        &Program::Shell("cat; echo err >&2".into()),
        &dir,
        Some(b"in\n".to_vec()),
        true,
        None,
    )
    .unwrap();
    assert_eq!(out.stdout, b"in\nerr\n");
    assert!(out.status.unwrap().success());
    let out = run_sync(
        &mut h.ed,
        &Program::Argv(vec![
            "sh".into(),
            "-c".into(),
            "echo out; echo err >&2; exit 3".into(),
        ]),
        &dir,
        None,
        false,
        None,
    )
    .unwrap();
    assert_eq!(
        (out.stdout.as_slice(), out.stderr.as_slice()),
        (&b"out\n"[..], &b"err\n"[..])
    );
    assert_eq!(out.status.unwrap().code(), Some(3));
}

#[test]
fn run_sync_stops_on_quit_and_timeout() {
    let mut h = Harness::new();
    let dir = h.ed.cur().default_directory.clone();
    let start = std::time::Instant::now();
    let r = run_sync(
        &mut h.ed,
        &Program::Shell("sleep 5 & sleep 5".into()),
        &dir,
        None,
        true,
        Some(std::time::Duration::from_millis(100)),
    );
    assert!(matches!(r, Err(SyncError::Timeout)));
    h.frontend.state.borrow_mut().quit = true;
    let r = run_sync(
        &mut h.ed,
        &Program::Shell("sleep 5".into()),
        &dir,
        None,
        true,
        None,
    );
    assert!(matches!(r, Err(SyncError::Quit)));
    // Killing the group ended the background sleep too, or reading its
    // output would have waited for it.
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
    let r = run_sync(
        &mut h.ed,
        &Program::Argv(vec!["no-such-program-gmacs".into()]),
        &dir,
        None,
        true,
        None,
    );
    match r {
        Err(SyncError::Start(s)) => assert_eq!(
            s,
            "Searching for program: No such file or directory, no-such-program-gmacs"
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn exiting_asks_about_running_processes() {
    let h = with_command("sleep 10").keys("M-x compile RET C-x C-c n");
    assert_eq!(
        h.message().as_deref(),
        Some("Active processes exist; kill them and exit anyway? (y or n) n")
    );
    assert!(h.ed.exiting.is_none());
    assert!(h.ed.procs.compiling());
    // The list is gone again.
    assert!(h.ed.find_buffer("*Process List*").is_none());
    assert_eq!(h.ed.tree.leaves().len(), 2);
    let h = h.keys("C-x C-c y").wait_for_processes();
    assert_eq!(h.ed.exiting, Some(0));
    assert!(!h.ed.procs.any_running());
}

/// A compilation of `a.c` with an error, a warning and a note.
fn with_messages() -> Harness {
    let mut h = Harness::new().file("a.c", "int x;\n  int y = z;\n");
    std::fs::write(h.ed.cur().default_directory.join("b.c"), "b\n").unwrap();
    h.ed.settings.user.insert(
        SettingId::CompileCommand,
        Value::Str(
            "printf 'a.c:2:7: error: z undeclared\\na.c:1: warning: w\\nb.c:1:1: note: n\\n'"
                .into(),
        ),
    );
    h.keys("M-x compile RET").wait_for_processes()
}

fn line_col(h: &Harness) -> (usize, usize) {
    let t = &h.ed.cur().text;
    let pt = h.point();
    (t.line_of(pt) + 1, pt - t.bol(pt))
}

#[test]
fn next_error_visits_each_error_and_warning() {
    let h = with_messages();
    assert_eq!(mode_line_process(&h), ":exit [0] [1 1 1]");
    let h = h.keys("M-g n");
    assert_eq!(h.ed.cur().name, "a.c");
    assert_eq!(line_col(&h), (2, 6));
    assert_eq!(
        h.message().as_deref(),
        Some("Next locus from *compilation*")
    );
    // The message is at the top of the compilation window, with the arrow.
    let b = h.ed.find_buffer("*compilation*").unwrap();
    let w = h.ed.windows_showing(b)[0];
    let start = h.ed.window_start(w);
    assert!(h.ed.buf(b).contents()[start..].starts_with("a.c:2:7: error"));
    assert!(h.screen().contains("=>c:2:7: error: z undeclared"));
    // The source line is highlighted until the next command.
    let hl = h.ed.next_error_highlight.clone().unwrap();
    assert_eq!(h.ed.cur().text.slice_string(hl.range), "y = z;");
    // A warning without a column: its line's first non-blank character.
    let h = h.keys("M-g M-n");
    assert_eq!(line_col(&h), (1, 0));
    // The note is below compilation-skip-threshold.
    let h = h.keys("M-g n");
    assert_eq!(h.message().as_deref(), Some("Past last error"));
    let h = h.keys("M-g p");
    assert_eq!(line_col(&h), (2, 6));
    assert_eq!(
        h.message().as_deref(),
        Some("Previous locus from *compilation*")
    );
    let h = h.keys("M-g p");
    assert_eq!(
        h.message().as_deref(),
        Some("Moved back before first error")
    );
    let h = h.keys("M-g n M-g n C-u M-g n");
    assert_eq!(line_col(&h), (2, 6));
    assert_eq!(
        h.message().as_deref(),
        Some("First locus from *compilation*")
    );
}

#[test]
fn messages_get_compilation_faces() {
    let h = with_messages();
    let b = h.ed.find_buffer("*compilation*").unwrap();
    let buf = h.ed.buf(b);
    let text = buf.contents();
    let faces: Vec<(String, &str)> = buf
        .props
        .iter()
        .map(|(s, e, f)| (text[*s..*e].to_string(), *f))
        .collect();
    assert_eq!(
        &faces[..3],
        &[
            ("a.c".to_string(), "compilation-error"),
            ("2".to_string(), "compilation-line-number"),
            ("7".to_string(), "compilation-column-number"),
        ]
    );
    assert!(faces.contains(&("a.c".to_string(), "compilation-warning")));
    assert!(faces.contains(&("b.c".to_string(), "compilation-info")));
}

#[test]
fn goto_error_from_the_compilation_buffer() {
    let h = with_messages().keys("C-x o C-n C-n C-n C-n C-n");
    assert_eq!(h.ed.cur().name, "*compilation*");
    // On the warning's line.
    let h = h.keys("RET");
    assert_eq!(h.ed.cur().name, "a.c");
    assert_eq!(line_col(&h), (1, 0));
    assert_eq!(
        h.message().as_deref(),
        Some("Current locus from *compilation*")
    );
    // Both windows remain, the compilation one showing the message.
    assert_eq!(h.ed.tree.leaves().len(), 2);
    let h = h.keys("C-x o M-<");
    let h = h.keys("RET");
    assert_eq!(h.message().as_deref(), Some("No error here"));
    // RET made the warning current, after which only the note is left.
    let h = h.keys("n");
    assert_eq!(h.message().as_deref(), Some("Past last error"));
    // p shows the previous message's source but stays in *compilation*.
    let h = h.keys("p");
    assert_eq!(h.ed.cur().name, "*compilation*");
    assert_eq!(
        h.message().as_deref(),
        Some("Previous locus from *compilation*")
    );
    let a = h.ed.find_buffer("a.c").unwrap();
    assert!(!h.ed.windows_showing(a).is_empty());
    // M-n moves to the next message without visiting it.
    let h = h.keys("M-n");
    let pt = h.point();
    assert!(h.ed.cur().contents()[pt..].starts_with("a.c:1: warning"));
}

#[test]
fn a_missing_file_is_asked_for() {
    let mut h = Harness::new().file("main.c", "x\n");
    h.ed.settings.user.insert(
        SettingId::CompileCommand,
        Value::Str("echo 'gone.c:1: error: e'".into()),
    );
    let h = h
        .keys("M-x compile RET")
        .wait_for_processes()
        .keys("M-g n C-g");
    assert!(
        h.ed.echo.message.as_deref().is_some_and(|m| m == "Quit"),
        "{:?}",
        h.message()
    );
    // As in Emacs, the message became current before the question, so
    // the next one starts after it.
    let h = h.keys("M-g n");
    assert_eq!(h.message().as_deref(), Some("Past last error"));
    // The answer names the file, in the compilation's directory.
    let h = h.keys("C-u M-g n m a i n . c RET");
    assert_eq!(h.ed.cur().name, "main.c");
    assert_eq!(
        h.message().as_deref(),
        Some("First locus from *compilation*")
    );
}

#[test]
fn compile_runs_a_trusted_project_command() {
    let h = Harness::new();
    std::fs::write(
        h.dir.path().join(".gmacs.toml"),
        "[settings]\ncompile-command = \"echo from-project\"\n",
    )
    .unwrap();
    let h = h.file("main.c", "int x;\n").keys("M-x compile RET n");
    // Untrusted: the default command runs instead.
    assert!(compilation_text(&h).contains("\nmake -k \n"));
    drop(h.wait_for_processes());
    let h = Harness::new();
    std::fs::write(
        h.dir.path().join(".gmacs.toml"),
        "[settings]\ncompile-command = \"echo from-project\"\n",
    )
    .unwrap();
    let h = h
        .file("main.c", "int x;\n")
        .keys("M-x compile RET y")
        .wait_for_processes();
    assert!(compilation_text(&h).contains("echo from-project\nfrom-project\n"));
}
