//! Shell commands (design §18), run headless with real commands. The
//! batch oracle records `M-!` and `M-|` (tests/oracle/cases/shell-*), but
//! not `M-&`'s output and how it ends: batch Emacs only runs a process's
//! filter and sentinel while it waits for input, which it never does
//! before recording. Nor can it type `C-g` while a command runs. These
//! tests cover both against what the oracle Emacs shows interactively.

use std::cell::RefCell;
use std::rc::Rc;

use noel_core::editor::Editor;
use noel_core::settings::{SettingId, Value};
use noel_core::testing::{Harness, signal_description};

/// Types `keys` and returns what `f` finds when they run out, before an
/// open prompt unwinds.
fn at_end<T: 'static>(h: &mut Harness, keys: &str, f: impl Fn(&Editor) -> T + 'static) -> T {
    let got = Rc::new(RefCell::new(None));
    let g = got.clone();
    h.ed.on_input_closed = Some(Box::new(move |ed: &mut Editor| {
        *g.borrow_mut() = Some(f(ed));
    }));
    h.type_keys(keys);
    got.borrow_mut().take().expect("keys ran out")
}

fn prompt(ed: &Editor) -> Option<String> {
    ed.mini.as_ref().map(|m| m.prompt.clone())
}

fn buffer_text(h: &Harness, name: &str) -> String {
    let b =
        h.ed.find_buffer(name)
            .unwrap_or_else(|| panic!("no {name}"));
    h.ed.buf(b).contents()
}

fn mode_line_process(h: &Harness, name: &str) -> String {
    let b = h.ed.find_buffer(name).unwrap();
    h.ed.buf(b)
        .mode_line_process
        .iter()
        .map(|(s, _)| s.as_str())
        .collect()
}

fn messages(h: &Harness) -> String {
    h.ed.buf(h.ed.messages).contents()
}

fn with_setting(mut h: Harness, id: SettingId, v: &str) -> Harness {
    h.ed.settings.user.insert(id, Value::Sym(v.into()));
    h
}

const ASYNC: &str = "*Async Shell Command*";

#[test]
fn async_output_and_how_it_ended() {
    let h = Harness::new()
        .file("t.txt", "abc\n")
        .keys("M-& echo SPC hi RET");
    // Shown below, not selected, while it runs.
    assert_eq!(h.ed.buf(h.ed.current).name, "t.txt");
    let h = h.wait_for_processes();
    assert_eq!(buffer_text(&h, ASYNC), "hi\n");
    assert_eq!(h.message().as_deref(), Some("echo hi: finished."));
    assert_eq!(mode_line_process(&h, ASYNC), ":no process");
    let b = h.ed.find_buffer(ASYNC).unwrap();
    assert_eq!(h.ed.buf(b).mode.command(), "shell-command-mode");
    assert!(h.ed.buf(b).is_modified());
    // The window's point followed the output.
    let w = h.ed.windows_showing(b)[0];
    assert_eq!(h.ed.window_point(w), 3);
    assert!(
        h.screen()
            .contains("*Async Shell Command*   All L2     (Shell:no process)")
    );
}

#[test]
fn async_while_running() {
    let h = Harness::new()
        .file("t.txt", "abc\n")
        .keys("M-& sleep SPC 10 RET");
    assert_eq!(mode_line_process(&h, ASYNC), ":run");
    assert!(h.screen().contains("(Shell:run)"));
    assert_eq!(h.message(), None);
}

#[test]
fn killing_the_buffer_hangs_up_on_the_process() {
    // After the question the batch oracle records (buffer-kill-process-*),
    // the process ends, as the oracle Emacs has it, and its sentinel says so,
    // which the oracle doesn't wait for.
    let h = Harness::new()
        .file("t.txt", "abc\n")
        .keys("M-& sleep SPC 10 RET C-x o C-x k RET yes RET")
        .wait_for_processes();
    assert!(h.ed.find_buffer(ASYNC).is_none());
    assert!(h.ed.procs.procs.is_empty(), "a process outlived its buffer");
    assert_eq!(
        h.message(),
        Some(format!(
            "sleep 10: {}.",
            signal_description(libc::SIGHUP).to_lowercase()
        ))
    );
}

#[test]
fn async_failures() {
    let h = Harness::new()
        .file("t.txt", "abc\n")
        .keys("M-& echo SPC out; SPC exit SPC 3 RET")
        .wait_for_processes();
    assert_eq!(buffer_text(&h, ASYNC), "out\n");
    assert_eq!(
        h.message().as_deref(),
        Some("echo out; exit 3: exited abnormally with code 3.")
    );
    let h = h.keys("M-& kill SPC -TERM SPC $$ RET").wait_for_processes();
    assert_eq!(
        h.message(),
        Some(format!(
            "kill -TERM $$: {}.",
            signal_description(libc::SIGTERM).to_lowercase()
        ))
    );
    // The old output went first.
    assert_eq!(buffer_text(&h, ASYNC), "");
}

#[test]
fn async_ampersand_from_m_bang_and_carriage_returns() {
    let h = Harness::new()
        .file("t.txt", "abc\n")
        .keys("M-! printf SPC 'a\\rb\\r\\nc\\n' SPC & RET")
        .wait_for_processes();
    assert_eq!(buffer_text(&h, ASYNC), "b\nc\n");
    assert_eq!(
        h.message().as_deref(),
        Some("printf 'a\\rb\\r\\nc\\n': finished.")
    );
}

#[test]
fn async_runs_in_the_buffers_directory() {
    let h = Harness::new()
        .file("sub/t.txt", "abc\n")
        .keys("M-& pwd RET")
        .wait_for_processes();
    let dir = h.dir.path().join("sub");
    assert_eq!(buffer_text(&h, ASYNC), format!("{}\n", dir.display()));
}

#[test]
fn async_new_buffer_while_one_runs() {
    let h = Harness::new()
        .file("t.txt", "abc\n")
        .keys("M-& sleep SPC 10 RET M-& echo SPC two RET yes RET");
    let h = {
        let mut h = h;
        // Only the second one finishes.
        h.ed.wait_for_processes(std::time::Duration::from_millis(500));
        h
    };
    assert_eq!(buffer_text(&h, "*Async Shell Command*<2>"), "two\n");
    assert_eq!(buffer_text(&h, ASYNC), "");
    assert_eq!(mode_line_process(&h, ASYNC), ":run");
    assert_eq!(
        mode_line_process(&h, "*Async Shell Command*<2>"),
        ":no process"
    );
}

#[test]
fn async_help_for_the_question() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "shell_async_help_for_the_question");
    // With the author's use-short-answers; the terminal oracle's
    // shell-async-help has C-h in the yes-or-no question.
    let mut h = Harness::new()
        .set("use-short-answers", "t")
        .file("t.txt", "abc\n");
    let asking = at_end(
        &mut h,
        "M-& sleep SPC 10 RET M-& sleep SPC 10 RET C-h",
        prompt,
    );
    assert_eq!(
        asking.as_deref(),
        Some("A command is running in the default buffer.  Use a new buffer? (y, n or C-h) ")
    );
    let help = buffer_text(&h, " *Char Help*");
    assert!(help.starts_with("There's a command already running in the default buffer,\n"));
    assert!(help.contains("Answering \"yes\" will use a new buffer.\n"));
    let h = h.keys("M-& sleep SPC 10 RET C-h y");
    assert!(h.ed.find_buffer("*Async Shell Command*<2>").is_some());
}

#[test]
fn help_char_in_a_question_without_help() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "help_char_in_a_question_without_help");
    let mut h = Harness::new()
        .set("use-short-answers", "t")
        .set("compilation-read-command", "nil")
        .file("main.c", "int x;\n");
    h.ed.settings
        .user
        .insert(SettingId::CompileCommand, Value::Str("sleep 10".into()));
    let (asking, msg) = at_end(&mut h, "M-x compile RET M-x compile RET C-h", |ed| {
        let msg = ed.echo.minibuffer_message.as_ref().map(|(m, _)| m.clone());
        (prompt(ed), msg)
    });
    assert_eq!(
        asking.as_deref(),
        Some("A compilation process is running; kill it? (y or n) ")
    );
    assert_eq!(msg.as_deref(), Some(" [Please answer y or n]"));
    assert!(h.ed.find_buffer(" *Char Help*").is_none());
}

#[test]
fn async_kill_process_setting() {
    let h = with_setting(
        Harness::new()
            .set("use-short-answers", "t")
            .file("t.txt", "abc\n"),
        SettingId::AsyncShellCommandBuffer,
        "confirm-kill-process",
    );
    let mut h = h;
    let asking = at_end(&mut h, "M-& sleep SPC 10 RET M-& echo SPC two RET", prompt);
    assert_eq!(
        asking.as_deref(),
        Some("A command is running in the default buffer.  Kill it? (y, n or C-h) ")
    );
    let h = h.keys("M-& echo SPC two RET y").wait_for_processes();
    assert_eq!(buffer_text(&h, ASYNC), "two\n");
    assert_eq!(mode_line_process(&h, ASYNC), ":no process");
    assert!(messages(&h).contains(&format!(
        "sleep 10: {}.\n",
        signal_description(libc::SIGKILL).to_lowercase()
    )));
    assert!(messages(&h).contains("echo two: finished.\n"));
    assert!(h.ed.find_buffer("*Async Shell Command*<2>").is_none());
}

#[test]
fn async_rename_buffer_setting() {
    let h = with_setting(
        Harness::new().file("t.txt", "abc\n"),
        SettingId::AsyncShellCommandBuffer,
        "rename-buffer",
    );
    let mut h = h.keys("M-& echo SPC one; SPC sleep SPC 10 RET");
    h.ed.wait_for_processes(std::time::Duration::from_millis(300));
    let h = h.keys("M-& echo SPC two RET");
    let mut h = h;
    h.ed.wait_for_processes(std::time::Duration::from_millis(500));
    assert_eq!(buffer_text(&h, "*Async Shell Command*<2>"), "one\n");
    assert_eq!(buffer_text(&h, ASYNC), "two\n");
}

#[test]
fn async_keeps_old_output_with_beg_last_out() {
    let h = with_setting(
        Harness::new().file("t.txt", "abc\n"),
        SettingId::ShellCommandDontEraseBuffer,
        "beg-last-out",
    );
    let h = h
        .keys("M-& echo SPC one RET")
        .wait_for_processes()
        .keys("M-& echo SPC two RET")
        .wait_for_processes();
    assert_eq!(buffer_text(&h, ASYNC), "one\ntwo\n");
    let b = h.ed.find_buffer(ASYNC).unwrap();
    let w = h.ed.windows_showing(b)[0];
    // At the start of the last output.
    assert_eq!(h.ed.window_point(w), 4);
}

#[test]
fn quit_stops_a_command() {
    let h = Harness::new().file("t.txt", "abc\n");
    h.frontend.state.borrow_mut().quit = true;
    let start = std::time::Instant::now();
    let h = h.keys("M-! sleep SPC 10 RET");
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(h.message().as_deref(), Some("Quit"));
    // Emacs reports the command's end on the way out.
    assert!(messages(&h).ends_with("(Shell command failed with error)\nQuit\n"));
    assert_eq!(mode_line_process(&h, "*Shell Command Output*"), " - Error");
    // C-u M-! inserts nothing.
    h.frontend.state.borrow_mut().quit = true;
    let h = h.keys("C-u M-! sleep SPC 10 RET");
    assert_eq!(h.text(), "abc\n");
    assert_eq!(h.message().as_deref(), Some("Quit"));
}

#[test]
fn output_buffer_mode_line() {
    let h = Harness::new()
        .file("t.txt", "abc\n")
        .keys("M-! seq SPC 20; SPC exit SPC 3 RET");
    assert_eq!(
        mode_line_process(&h, "*Shell Command Output*"),
        " - Exit [3]"
    );
    assert!(h.screen().contains("(Fundamental - Exit [3])"));
    let h = h.keys("M-! seq SPC 20; SPC kill SPC -9 SPC $$ RET");
    assert_eq!(
        mode_line_process(&h, "*Shell Command Output*"),
        format!(" - Signal [{}]", signal_description(libc::SIGKILL))
    );
    let h = h.keys("M-! seq SPC 20 RET");
    assert_eq!(mode_line_process(&h, "*Shell Command Output*"), "");
    let b = h.ed.find_buffer("*Shell Command Output*").unwrap();
    assert_eq!(h.ed.buf(b).mode.command(), "fundamental-mode");
}

#[test]
fn region_input_is_bytes_of_the_region() {
    // Multi-byte text and no final newline reach the command unchanged.
    let h = Harness::new()
        .file("t.txt", "héllo wörld")
        .keys("C-x h C-u M-| tr SPC hlowrd SPC HLOWRD RET");
    assert_eq!(h.text(), "HéLLO WöRLD");
}

#[test]
fn async_shell_uses_a_terminal_without_adding_carriage_returns() {
    let h = Harness::new()
        .keys("M-& test SPC -t SPC 1 SPC && SPC echo SPC yes RET")
        .wait_for_processes();
    assert_eq!(buffer_text(&h, ASYNC), "yes\n");
}
