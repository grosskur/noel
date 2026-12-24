//! Subprocesses and compilation (design §18), run headless with real
//! shell commands. The batch oracle can't record these: Emacs in batch
//! mode only runs a process's filter and sentinel while waiting for it,
//! and its timestamps differ on every run, so these tests check the
//! buffer against Emacs's format with the times masked.

use noel_core::process::{Program, SyncError, run_sync};
use noel_core::settings::{SettingId, Value};
use noel_core::testing::Harness;

/// A harness in which `M-x compile` runs `compile-command` without asking
/// for it or about saving, following its output to the first error, as
/// the author's config has it.
fn harness() -> Harness {
    Harness::new()
        .set("compilation-read-command", "nil")
        .set("compilation-ask-about-save", "nil")
        .set("compilation-scroll-output", "first-error")
}

/// [`harness`] whose `compile-command` is `cmd`.
fn with_command(cmd: &str) -> Harness {
    let mut h = harness().file("main.c", "int x;\n");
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
    // Shown in another window, which isn't selected, from the top, its
    // point following the output to the end (compilation-scroll-output).
    assert_eq!(h.ed.buf(h.ed.current).name, "main.c");
    let b = h.ed.find_buffer("*compilation*").unwrap();
    let w = h.ed.windows_showing(b)[0];
    assert_eq!(h.ed.window_start(w), 0);
    assert_eq!(h.ed.window_point(w), h.ed.buf(b).len());
    assert!(h.screen().contains("(Compilation:exit [0] [0 0 0])"));
}

#[test]
fn recompile_in_a_renamed_buffer_runs_there() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "compilation_renamed");
    let h = with_command("echo one")
        .keys("M-x compile RET")
        .wait_for_processes()
        .keys("C-x o C-x x u g")
        .wait_for_processes();
    assert_eq!(h.ed.cur().name, "*compilation*<2>");
    assert!(h.ed.find_buffer("*compilation*").is_none());
    let text = mask(&h.ed.cur().contents());
    assert!(text.contains("echo one\none\n"), "{text}");
}

#[test]
fn reverting_a_compilation_runs_it_again() {
    // `compilation-revert-buffer`, which C-x x g asks before too.
    let h = with_command("echo one")
        .keys("M-x compile RET")
        .wait_for_processes()
        .keys("C-x o C-x x g yes RET")
        .wait_for_processes();
    let log = h.ed.buf(h.ed.messages).contents();
    assert_eq!(log.matches("Compilation finished").count(), 2, "{log}");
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

/// Waits until the compilation's process is running `name` itself, past
/// its shell: dash run with `-c` catches SIGINT until it execs the
/// command, so an interrupt sent sooner, as a busy machine can make one,
/// is lost.
fn wait_until_running(h: &Harness, name: &str) {
    let pid = h.ed.procs.procs.values().next().expect("a process").pgid;
    #[cfg(target_os = "macos")]
    let comm = || {
        let out = std::process::Command::new("/bin/ps")
            .args(["-p", &pid.to_string(), "-o", "ucomm="])
            .output()
            .unwrap();
        assert!(out.status.success(), "could not inspect process {pid}");
        String::from_utf8(out.stdout).unwrap()
    };
    #[cfg(not(target_os = "macos"))]
    let comm = || std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let current = comm();
        if current.is_empty() || current.trim() == name || std::time::Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn kill_compilation_interrupts_it() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start(
        "workflow",
        "processes_kill_compilation_interrupts_it",
    );
    let h = with_command("exec sleep 10").keys("M-x compile RET");
    wait_until_running(&h, "sleep");
    let h = h.keys("C-x o C-c C-k").wait_for_processes();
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
    assert!(h.screen().contains("[Compiling] (C/*)"));
    let h = h.keys("M-x compile RET no RET");
    assert_eq!(
        h.message().as_deref(),
        Some("Cannot have two processes in ‘*compilation*’ at once")
    );
    let mut h = h;
    h.ed.settings
        .user
        .insert(SettingId::CompileCommand, Value::Str("echo second".into()));
    let h = h.keys("M-x compile RET yes RET").wait_for_processes();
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
    let h = Harness::with_size(80, 40)
        .set("compilation-read-command", "nil")
        .file("main.c", "int x;\n");
    let mut h = h.keys("C-x 2");
    h.ed.settings
        .user
        .insert(SettingId::CompileCommand, Value::Str("true".into()));
    // The author's is nil, which leaves the window as it comes.
    h.ed.settings
        .user
        .insert(SettingId::CompilationWindowHeight, Value::Int(15));
    let h = h.keys("M-x compile RET").wait_for_processes();
    let b = h.ed.find_buffer("*compilation*").unwrap();
    let w = h.ed.windows_showing(b)[0];
    assert_eq!(h.ed.tree.rect(w).unwrap().h, 15);
}

#[test]
fn processes_see_term_dumb_and_noel() {
    let h = with_command("echo $TERM $NOEL")
        .keys("M-x compile RET")
        .wait_for_processes();
    assert!(compilation_text(&h).contains("\ndumb 1\n"));
}

#[test]
fn run_sync_merges_output_and_feeds_input() {
    let mut h = harness();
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
    let mut h = harness();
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
        &Program::Argv(vec!["no-such-program-noel".into()]),
        &dir,
        None,
        true,
        None,
    );
    match r {
        Err(SyncError::Start(s)) => assert_eq!(
            s,
            "Searching for program: No such file or directory, no-such-program-noel"
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn exiting_asks_about_running_processes() {
    let h = with_command("sleep 10").keys("M-x compile RET C-x C-c no RET");
    assert!(h.ed.exiting.is_none());
    assert!(h.ed.procs.compiling());
    // The list is gone again.
    assert!(h.ed.find_buffer("*Process List*").is_none());
    assert_eq!(h.ed.tree.leaves().len(), 2);
    let h = h.keys("C-x C-c yes RET").wait_for_processes();
    assert_eq!(h.ed.exiting, Some(0));
    assert!(!h.ed.procs.any_running());
}

/// A compilation of `a.c` with an error, a warning and a note.
fn with_messages() -> Harness {
    let mut h = harness().file("a.c", "int x;\n  int y = z;\n");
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
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "compilation_source_boundaries");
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
    let faces: Vec<(String, Vec<&str>)> = buf
        .props
        .iter()
        .map(|(r, f)| (text[r.clone()].to_string(), f.to_vec()))
        .collect();
    // As the oracle Emacs's compilation-mode fontifies the lines (the parser's
    // own tests check that against recordings), and nothing in the
    // header, though the command there looks like messages.
    let has = |t: &str, face: &str| faces.iter().any(|(x, f)| x == t && f.contains(&face));
    assert!(has("2", "compilation-line-number"));
    assert!(has("7", "compilation-column-number"));
    assert!(faces[0].0.starts_with("a.c"));
    // A message's file name is in its severity's face, underlined like
    // the rest of the message.
    assert!(has("a.c", "compilation-error"));
    assert!(has("a.c", "compilation-warning"));
    assert!(has("b.c", "compilation-info"));
    assert!(has(": error", "underline"));
    // The footer has faces too.
    assert!(has("finished", "compilation-info"));
}

#[test]
fn goto_error_from_the_compilation_buffer() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "compilation_warning_and_notes");
    // compilation-scroll-output first-error left point on the error.
    let h = with_messages().keys("C-x o");
    assert_eq!(line_col(&h), (5, 0));
    let h = h.keys("C-n");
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
    let mut h = harness().file("main.c", "x\n");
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
    let h = harness();
    std::fs::write(
        h.dir.path().join(".noel.toml"),
        "[settings]\ncompile-command = \"echo from-project\"\n",
    )
    .unwrap();
    let h = h.file("main.c", "int x;\n").keys("M-x compile RET n");
    // Untrusted: the default command runs instead.
    assert!(compilation_text(&h).contains("\nmake -k -j3 \n"));
    drop(h.wait_for_processes());
    let h = harness();
    std::fs::write(
        h.dir.path().join(".noel.toml"),
        "[settings]\ncompile-command = \"echo from-project\"\n",
    )
    .unwrap();
    let h = h
        .file("main.c", "int x;\n")
        .keys("M-x compile RET y")
        .wait_for_processes();
    assert!(compilation_text(&h).contains("echo from-project\nfrom-project\n"));
}

/// A compilation in a directory with `files`, whose output is `out`.
fn compile_output(files: &[(&str, &str)], out: &str) -> Harness {
    let h = harness();
    for (name, text) in files {
        let p = h.dir.path().join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    std::fs::write(h.dir.path().join("out.txt"), out).unwrap();
    let mut h = h.file("main.c", "int x;\n");
    h.ed.settings
        .user
        .insert(SettingId::CompileCommand, Value::Str("cat out.txt".into()));
    h.keys("M-x compile RET").wait_for_processes()
}

#[test]
fn next_error_follows_make_into_directories() {
    let h = compile_output(
        &[("sub/x.c", "a\nb\n"), ("x.c", "not this one\n")],
        "make: Entering directory 'sub'\nx.c:2:1: error: e\nmake: Leaving directory 'sub'\n",
    )
    .keys("M-g n");
    assert_eq!(
        h.ed.cur().file.as_ref().unwrap().path,
        h.dir.path().join("sub/x.c")
    );
    assert_eq!(line_col(&h), (2, 0));
}

#[test]
fn go_test_messages_are_in_their_package() {
    let h = compile_output(
        &[
            ("go.mod", "module example.com/m\n\ngo 1.22\n"),
            ("pkg/p_test.go", "package pkg\n\nfunc TestX() {}\n"),
        ],
        "--- FAIL: TestX (0.00s)\n    p_test.go:3: boom\nFAIL\nFAIL\texample.com/m/pkg\t0.01s\n",
    )
    .keys("M-g n");
    assert_eq!(h.ed.cur().name, "p_test.go");
    assert_eq!(
        h.ed.cur().file.as_ref().unwrap().path,
        h.dir.path().join("pkg/p_test.go")
    );
    assert_eq!(line_col(&h), (3, 0));
}

#[test]
fn rust_messages_are_their_header_and_arrow_lines() {
    let h = compile_output(
        &[("src/main.rs", "fn main() {\n    z;\n}\n")],
        "error[E0425]: cannot find value `z` in this scope\n --> src/main.rs:2:5\n  |\n2 |     z;\n  |     ^ not found\n",
    );
    // One message, over the header and the `-->` line; the `2 |` source
    // line is none, as rust-mode made it.
    assert_eq!(mode_line_process(&h), ":exit [0] [1 0 0]");
    let h = h.keys("M-g n");
    assert_eq!(h.ed.cur().name, "main.rs");
    assert_eq!(line_col(&h), (2, 4));
}

#[test]
fn ansi_colors_become_faces() {
    let h = compile_output(&[], "\u{1b}[31mred\u{1b}[0m plain \u{1b}[1mbold\u{1b}[m\n");
    let b = h.ed.find_buffer("*compilation*").unwrap();
    let buf = h.ed.buf(b);
    let text = buf.contents();
    let i = text.find("red plain bold\n").expect("escapes removed");
    let c = buf.compilation.as_ref().unwrap();
    let red = c.color_at(i).unwrap();
    assert!(red.fg.is_some());
    assert!(c.color_at(i + 4).is_none());
    assert!(c.color_at(i + 10).unwrap().bold());
}

/// A compilation with errors in `a.c`, `b.c` and `c.c`, its window
/// selected, at its top.
fn with_files() -> Harness {
    let mut h = harness().file("a.c", "int x;\n  int y = z;\n");
    let dir = h.ed.cur().default_directory.clone();
    std::fs::write(dir.join("b.c"), "b\nbb\n").unwrap();
    std::fs::write(dir.join("c.c"), "c\n").unwrap();
    h.ed.settings.user.insert(
        SettingId::CompileCommand,
        Value::Str(
            "printf 'a.c:2:7: error: e1\\na.c:1: error: e2\\nb.c:1: error: e3\\nb.c:2: error: e4\\nc.c:1: error: e5\\n'"
                .into(),
        ),
    );
    h.keys("M-x compile RET")
        .wait_for_processes()
        .keys("C-x o M-<")
}

/// The line point is on.
fn current_line(h: &Harness) -> String {
    let t = &h.ed.cur().text;
    let pt = h.point();
    t.slice_string(t.bol(pt)..t.eol(pt))
}

// The batch oracle can't wait for a compilation, and the terminal one
// would need noel to wait for its output between keys; these follow
// what the oracle Emacs's compilation-mode does with the same output.

#[test]
fn next_and_previous_file_move_by_file() {
    let mut h = with_files();
    let mut go = |keys: &str| {
        h.type_keys(keys);
        (current_line(&h), h.message())
    };
    assert_eq!(go("M-}").0, "a.c:2:7: error: e1");
    assert_eq!(go("M-}").0, "b.c:1: error: e3");
    assert_eq!(go("M-}").0, "c.c:1: error: e5");
    assert_eq!(go("M-}").1.as_deref(), Some("Past last error"));
    // Back, to the last message of the file before.
    assert_eq!(go("M-{").0, "b.c:2: error: e4");
    assert_eq!(go("M-{").0, "a.c:1: error: e2");
    assert_eq!(
        go("M-{").1.as_deref(),
        Some("Moved back before first error")
    );
    assert_eq!(go("M-< C-u 2 M-}").0, "b.c:1: error: e3");
    assert_eq!(go("M-< C-u 3 M-}").0, "c.c:1: error: e5");
}

#[test]
fn follow_mode_shows_the_source_of_the_line_moved_to() {
    let h = with_files().keys("C-c C-f");
    // Off a message, nothing to show, and the mode says it is on.
    assert_eq!(
        h.message().as_deref(),
        Some("Next-Error-Follow minor mode enabled in current buffer")
    );
    assert!(h.screen().contains("[5 0 0] Fol"), "{}", h.screen());
    let comp = h.ed.current;
    let shown = |h: &Harness| {
        let w =
            h.ed.tree
                .leaves()
                .into_iter()
                .find(|&w| w != h.ed.selected)
                .unwrap();
        let b = h.ed.win(w).buffer;
        let t = &h.ed.buf(b).text;
        let pt = h.ed.window_point(w);
        (h.ed.buf(b).name.clone(), t.line_of(pt) + 1, pt - t.bol(pt))
    };
    let h = h.keys("M-n");
    assert_eq!(h.ed.current, comp);
    assert_eq!(shown(&h), ("a.c".to_string(), 2, 6));
    assert_eq!(
        h.message().as_deref(),
        Some("Current locus from *compilation*")
    );
    let h = h.keys("C-n C-n");
    assert_eq!(shown(&h), ("b.c".to_string(), 1, 0));
    // On the same line, nothing again.
    let h = h.keys("C-e");
    assert_eq!(h.message(), None);
    // Off: moving shows nothing.
    let h = h.keys("C-c C-f C-n");
    assert_eq!(shown(&h), ("b.c".to_string(), 1, 0));
    assert!(!h.screen().contains("Fol"));
}

/// A compilation with `output`, its window selected, at its top.
fn compiled(output: &str) -> Harness {
    let mut h = harness().file("a.c", "1\n2\n3\n4\n5\n");
    let dir = h.ed.cur().default_directory.clone();
    for f in ["b.c", "c.c", "src/lib.rs", "src/main.rs"] {
        std::fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
        std::fs::write(dir.join(f), "1\n2\n3\n4\n5\n").unwrap();
    }
    h.ed.settings.user.insert(
        SettingId::CompileCommand,
        Value::Str(format!("printf '{output}'")),
    );
    h.keys("M-x compile RET")
        .wait_for_processes()
        .keys("C-x o M-<")
}

/// Where point is: its line's text and column.
fn at(h: &Harness) -> (String, usize) {
    let t = &h.ed.cur().text;
    let pt = h.point();
    (current_line(h), pt - t.bol(pt))
}

#[test]
fn motions_go_from_the_message_text_point_is_in() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "compilation_message_boundaries");
    // As the oracle Emacs's compilation-mode has these: a motion is from the
    // message whose text, which the compilation-message property marks,
    // point is in; off one, from point.
    let gnu = "a.c:1:1: error: one\\na.c:2:1: error: two\\nb.c:3:1: error: three\\nb.c:4:1: error: four\\nc.c:5:1: error: five\\n";
    let go = |keys: &str| {
        let mut h = compiled(gnu);
        h.type_keys(keys);
        (current_line(&h), h.message())
    };
    // Past the text at the end of a.c:1's line, the next file is a.c:2's.
    assert_eq!(go("M-n C-e M-}").0, "a.c:2:1: error: two");
    assert_eq!(go("M-n M-}").0, "b.c:3:1: error: three");
    assert_eq!(go("M-n C-e M-n").0, "a.c:2:1: error: two");
    // Back from the end of a line, its own message.
    assert_eq!(go("M-n M-n C-e M-p").0, "a.c:2:1: error: two");
    assert_eq!(go("M-n M-n C-e M-{").0, "a.c:2:1: error: two");
    assert_eq!(go("C-u 4 M-n C-e M-{").0, "b.c:4:1: error: four");
    assert_eq!(go("C-u 4 M-n M-{").0, "a.c:2:1: error: two");
    assert_eq!(go("C-u 4 M-n C-f C-f C-f M-{").0, "a.c:2:1: error: two");
    assert_eq!(go("M-> M-{").0, "c.c:5:1: error: five");
    assert_eq!(go("M-> C-u 2 M-{").0, "b.c:4:1: error: four");
    let rust = "warning: unused variable: `x`\\n --> src/lib.rs:4:9\\n  |\\n4 |     let x = 5;\\n  |         ^\\n\\nerror[E0425]: cannot find value `z`\\n --> src/main.rs:2:13\\n  |\\n2 |     let y = z;\\n  |             ^\\n";
    let go = |keys: &str| {
        let mut h = compiled(rust);
        h.type_keys(keys);
        at(&h)
    };
    // The `rust` rule's message text starts at its header, and takes the
    // `-->` line under it too.
    let lib = ("warning: unused variable: `x`".to_string(), 0);
    let main = ("error[E0425]: cannot find value `z`".to_string(), 0);
    assert_eq!(go("M-n C-a M-n"), main);
    assert_eq!(go("M-n C-a M-}"), main);
    assert_eq!(go("M-n M-}"), main);
    assert_eq!(go("M-n M-n C-a M-p"), lib);
    assert_eq!(go("M-n C-n C-n M-n"), main);
}

#[test]
fn a_two_line_rust_message_is_one_stop() {
    // The `rust` rule's message is its header and the location under it,
    // as Emacs's one property over both: counted once, and visited once,
    // the arrow on its first line, where compilation-scroll-output's
    // first-error leaves point too.
    let mut h = harness().file("a.rs", "fn f() {\n    let s: i32 = \"x\";\n}\n");
    h.ed.settings.user.insert(
        SettingId::CompileCommand,
        Value::Str(
            "printf 'error[E0308]: mismatched types\\n --> a.rs:2:18\\n  |\\n2 |     let s\\n'"
                .into(),
        ),
    );
    let h = h.keys("M-x compile RET").wait_for_processes();
    assert_eq!(mode_line_process(&h), ":exit [0] [1 0 0]");
    let b = h.ed.find_buffer("*compilation*").unwrap();
    let w = h.ed.windows_showing(b)[0];
    let at = h.ed.buf(b).contents().rfind("error[E0308]").unwrap();
    assert_eq!(h.ed.window_point(w), at);
    let h = h.keys("M-g n");
    assert_eq!(h.ed.cur().name, "a.rs");
    assert_eq!(line_col(&h), (2, 17));
    assert!(
        h.screen().contains("=>ror[E0308]: mismatched types"),
        "{}",
        h.screen()
    );
    let h = h.keys("M-g n");
    assert_eq!(h.message().as_deref(), Some("Past last error"));
}

#[test]
fn compilation_can_use_a_pty_or_a_pipe() {
    let cmd = "if test -t 1 && test -t 2; then echo terminal; else echo pipe; fi; printf 'out\\n'; printf 'err\\n' >&2";
    for (setting, expected) in [("t", "terminal"), ("nil", "pipe")] {
        let h = with_command(cmd)
            .set("process-connection-type", setting)
            .keys("M-x compile RET")
            .wait_for_processes();
        let text = compilation_text(&h);
        assert!(
            text.contains(&format!("\n{expected}\nout\nerr\n")),
            "{text}"
        );
    }
}

// Neither oracle can wait until the project command has replaced its shell.
#[test]
fn interrupt_project_build_from_source() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "compilation_project_interrupt");
    let mut h = harness().file("src/main.c", "int main();\n");
    std::fs::create_dir(h.dir.path().join(".git")).unwrap();
    let source = h.ed.current;
    h.ed.settings.user.insert(
        SettingId::CompileCommand,
        Value::Str("exec sleep 10".into()),
    );
    h.type_keys("C-x p c");
    wait_until_running(&h, "sleep");
    assert_eq!(h.ed.current, source);
    let log = h.ed.find_buffer("*compilation*").unwrap();
    assert_eq!(h.ed.buf(log).default_directory, h.dir.path());
    let h = h.keys("M-x kill-compilation RET").wait_for_processes();
    assert_eq!(h.ed.current, source);
    assert_eq!(h.ed.cur().default_directory, h.dir.path().join("src"));
    assert!(compilation_text(&h).contains("Compilation interrupt at"));
    assert!(!h.ed.procs.compiling());
}

// Previewing a warning keeps the compilation selected and its source in
// the other window. The batch oracle snapshots only the selected buffer.
#[test]
fn preview_on_header_and_warning() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "compilation_warning_preview");
    let mut h = with_messages();
    let source = h.ed.selected;
    h.type_keys("C-x o M-< C-o");
    assert_eq!(h.message().as_deref(), Some("No error here"));
    let log = h.ed.selected;
    h.type_keys("M-2 M-n C-o");
    assert_eq!(h.ed.selected, log);
    assert_eq!(h.ed.window_point(source), 0);
    assert!(current_line(&h).starts_with("a.c:1: warning"));
    h.type_keys("p");
    assert_eq!(h.ed.selected, log);
    assert_eq!(h.ed.window_point(source), "int x;\n  int ".len());
    assert!(current_line(&h).starts_with("a.c:2:7: error"));
}
