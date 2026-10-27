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
