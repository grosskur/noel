//! Shell commands (design §18): `M-!`, `M-|` and `M-&`.
//!
//! `M-!` and `M-|` wait for the command, which `C-g` kills. Its output,
//! with standard error mixed in (there is no error buffer, as with
//! Emacs's `shell-command-default-error-buffer` nil), goes to the echo area
//! if it fits there and to `*Shell Command Output*` otherwise, or with a
//! prefix argument into the current buffer. `M-&` runs the command in the
//! background with its output in `*Async Shell Command*`, in
//! `shell-command-mode`. Emacs's buffer there is a comint buffer, which
//! sends lines typed in it to the command; noel's command gets no input.

use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::completion::{Table, Try};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, ReadOpts};
use crate::process::{ProcKind, Process, Program, Start, SyncError, run_sync, signal_group};
use crate::settings::s;

/// Where `M-!` and `M-|` put output (`shell-command-buffer-name`).
pub const OUTPUT_BUFFER: &str = "*Shell Command Output*";
/// Where `M-&` puts output (`shell-command-buffer-name-async`).
pub const ASYNC_BUFFER: &str = "*Async Shell Command*";

pub fn commands() -> Vec<CommandSpec> {
    // The output usually goes to another buffer, which leaves the region
    // alone; the commands deactivate it when they change the current one.
    let keep = CmdFlags::KEEP_REGION;
    vec![
        cmd!(
            "shell-command",
            shell_command,
            keep,
            "COMMAND &optional OUTPUT-BUFFER ERROR-BUFFER",
            "Run COMMAND in a shell and show its output.\nOutput that fits in the echo area is shown there; more goes to\n*Shell Command Output*, shown in another window.  With a prefix\nargument, insert the output at point instead, leaving the mark after\nit.  A COMMAND ending in `&' runs in the background, as with\n`async-shell-command'."
        ),
        cmd!(
            "shell-command-on-region",
            shell_command_on_region,
            keep,
            "START END COMMAND &optional OUTPUT-BUFFER REPLACE ERROR-BUFFER DISPLAY-ERROR-BUFFER REGION-NONCONTIGUOUS-P",
            "Run COMMAND in a shell with the region as its input.\nThe output is shown as `shell-command' shows it.  With a prefix\nargument, replace the region with the output, leaving point and mark\naround it."
        ),
        cmd!(
            "async-shell-command",
            async_shell_command,
            CmdFlags::NONE,
            "COMMAND &optional OUTPUT-BUFFER ERROR-BUFFER",
            "Run COMMAND in a shell in the background.\nIts output goes to *Async Shell Command*, shown in another window, and\nthe echo area says how it ended.  If a command is still running there,\n`async-shell-command-buffer' says what to do."
        ),
        cmd!(
            "completion-at-point",
            completion_at_point,
            CmdFlags::NONE,
            "",
            "Complete the word before point.\nIn a shell command being read in the minibuffer, that is a command name\nfrom PATH where a command goes, and a file name elsewhere."
        ),
    ]
}

pub fn shell_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let default = file_default(ed);
    let command = read_shell_command(ed, "Shell command: ", default)?;
    run_shell_command(ed, &command, arg)
}

pub fn async_shell_command(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let default = file_default(ed);
    let mut command = read_shell_command(ed, "Async shell command: ", default)?;
    if strip_ampersand(&command).is_none() {
        command.push_str(" &");
    }
    run_shell_command(ed, &command, PrefixArg::None)
}

pub fn shell_command_on_region(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.mark().is_none() {
        return Err(CmdError::user(
            "The mark is not set now, so there is no region",
        ));
    }
    let command = read_shell_command(ed, "Shell command on region: ", None)?;
    let Some(region) = ed.cur().region_any() else {
        return Ok(());
    };
    if arg.is_none() {
        output_to_buffer(ed, region, &command)
    } else {
        replace_region(ed, region, &command)
    }
}

/// `read-shell-command`: reads a command with the shell command history,
/// where `TAB` completes command and file names. `M-n` offers `default`.
fn read_shell_command(
    ed: &mut Editor,
    prompt: &str,
    default: Option<String>,
) -> Result<String, CmdError> {
    let keymap = ed.keymaps.by_name("minibuffer-local-shell-command-map");
    ed.read_from_minibuffer(
        prompt,
        ReadOpts {
            keymap,
            history: Some(HistKind::Shell),
            defaults: default.into_iter().collect(),
            ..ReadOpts::default()
        },
    )
}

/// Characters that end a word of a shell command
/// (`comint-delimiter-argument-list` and blanks).
const WORD_DELIMS: &[char] = &[' ', '\t', '\n', '|', '&', '<', '>', '(', ')', ';'];

/// Characters a file name needs a backslash before
/// (`shell-file-name-quote-list`).
const QUOTED: &[char] = &[
    ' ', '\t', '\n', '"', '\'', '`', '\\', '$', '&', '*', '!', '(', ')', '{', '}', '[', ']', ';',
    '<', '>', '|', '?',
];

/// `TAB` while reading a shell command: completes the word before point,
/// as shell mode's `completion-at-point` does. A word where a command goes
/// completes to a program on `PATH`; any other, or one with a `/`, to a
/// file name. A unique completion gets a space after it (or nothing after
/// a directory's `/`), and when completion can't go further the
/// candidates are shown in `*Completions*`.
pub fn completion_at_point(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.mini.is_none() && crate::lsp::managing(ed, ed.current).is_some() {
        return crate::lsp::capf::complete_symbol(ed, arg);
    }
    if ed.mini.as_ref().and_then(|m| m.history) != Some(HistKind::Shell) {
        return Ok(());
    }
    let mb = ed.minibuffer;
    let contents = ed.minibuffer_contents();
    let pt = ed.buf(mb).point();
    let start = word_start(&contents, pt);
    let word = unquote(&contents[start..pt]);
    // A command starts the input, or follows `|`, `&`, `;` or `(`.
    let before = contents[..start].trim_end_matches([' ', '\t']);
    let command = before.is_empty() || before.ends_with(['|', '&', ';', '(']);
    let table = if command && !word.contains('/') {
        let path = std::env::var_os("PATH").unwrap_or_default();
        Table::List(programs_on_path(&path, &word))
    } else {
        Table::Files {
            cwd: ed.cur().default_directory.clone(),
            home: ed.options.paths.home.clone(),
            ignored: ed.get::<s::CompletionIgnoredExtensions>(),
        }
    };
    let unique = |c: &str| table.all(c).len() == 1 && table.test(c);
    match table.try_complete(&word) {
        Try::NoMatch => {
            ed.ding();
            ed.minibuffer_message("No match");
        }
        Try::Unique => {
            finish_word(ed, start..pt, &word);
            ed.minibuffer_message("Sole completion");
        }
        Try::Completed(c, _) if c != word => {
            ed.hide_completions();
            if unique(&c) {
                finish_word(ed, start..pt, &c);
            } else {
                replace_word(ed, start..pt, &c);
            }
        }
        Try::Completed(c, _) => {
            if table.test(&c) {
                ed.minibuffer_message("Complete, but not unique");
            } else {
                let all = table.all(&c);
                ed.show_completions(all, &std::collections::HashMap::new());
            }
        }
    }
    Ok(())
}

/// Where the word ending at `pt` starts: after the last delimiter that a
/// backslash doesn't quote.
fn word_start(s: &str, pt: usize) -> usize {
    let mut start = 0;
    let mut escaped = false;
    for (i, c) in s[..pt].char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if WORD_DELIMS.contains(&c) {
            start = i + c.len_utf8();
        }
    }
    start
}

fn unquote(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    out
}

fn quote(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if QUOTED.contains(&c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Replaces the minibuffer text in `range` with `word`, quoted, leaving
/// point after it.
fn replace_word(ed: &mut Editor, range: std::ops::Range<usize>, word: &str) {
    let mb = ed.minibuffer;
    let q = quote(word);
    let buf = ed.buf_mut(mb);
    if buf.text.replace(range.clone(), &q).is_ok() {
        buf.text.set_point(range.start + q.len());
    }
}

/// Completes the word in `range` to `word`, followed by a space unless it
/// is a directory (`comint-completion-addsuffix`). A space already there is
/// moved over instead.
fn finish_word(ed: &mut Editor, range: std::ops::Range<usize>, word: &str) {
    replace_word(ed, range, word);
    if word.ends_with('/') {
        return;
    }
    let mb = ed.minibuffer;
    let buf = ed.buf_mut(mb);
    let pt = buf.point();
    if buf.text.char_at(pt) == Some(' ') || buf.text.insert(pt, " ").is_ok() {
        buf.text.set_point(pt + 1);
    }
}

/// The programs in the directories of `path` whose names start with
/// `prefix`, sorted.
fn programs_on_path(path: &std::ffi::OsStr, prefix: &str) -> Vec<String> {
    use std::os::unix::fs::PermissionsExt;
    let mut out = Vec::new();
    for dir in std::env::split_paths(path) {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.starts_with(prefix) {
                continue;
            }
            // Following symbolic links, as `file-executable-p` does.
            let Ok(md) = std::fs::metadata(e.path()) else {
                continue;
            };
            if md.is_file() && md.permissions().mode() & 0o111 != 0 {
                out.push(name);
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The default `M-!` and `M-&` offer: the visited file, relative to the
/// buffer's directory.
fn file_default(ed: &Editor) -> Option<String> {
    let b = ed.cur();
    let f = b.file.as_ref()?;
    Some(file_relative_name(&f.path, &b.default_directory))
}

/// `file-relative-name`: `path` relative to the directory `dir`.
pub(crate) fn file_relative_name(path: &Path, dir: &Path) -> String {
    let p: Vec<_> = path.components().collect();
    let d: Vec<_> = dir.components().collect();
    let common = p.iter().zip(&d).take_while(|(a, b)| a == b).count();
    let mut out = PathBuf::new();
    for _ in common..d.len() {
        out.push("..");
    }
    for c in &p[common..] {
        out.push(c);
    }
    let s = out.to_string_lossy().into_owned();
    if s.is_empty() { ".".to_string() } else { s }
}

/// The command without a final `&` and the blanks around it, if it has
/// one, which makes it asynchronous.
fn strip_ampersand(command: &str) -> Option<&str> {
    let blank = [' ', '\t'];
    let c = command.trim_end_matches(blank).strip_suffix('&')?;
    Some(c.trim_end_matches(blank))
}

/// `shell-command` once the command is read.
fn run_shell_command(ed: &mut Editor, command: &str, arg: PrefixArg) -> CmdResult {
    match (strip_ampersand(command), arg.is_none()) {
        (Some(c), true) => start_async(ed, c),
        // The prefix argument asks for the output in the current buffer.
        (Some(_), false) => Err(CmdError::user(
            "Asynchronous shell commands cannot output to current buffer",
        )),
        (None, false) => insert_at_point(ed, command),
        (None, true) => {
            let pt = ed.point();
            output_to_buffer(ed, pt..pt, command)
        }
    }
}

/// Runs `command` in the current buffer's directory, feeding it `input`,
/// with standard error mixed into the output.
fn run(
    ed: &mut Editor,
    command: &str,
    input: Option<String>,
) -> Result<(String, Option<ExitStatus>), SyncError> {
    let dir = ed.cur().default_directory.clone();
    let program = Program::Shell(command.to_string());
    let out = run_sync(
        ed,
        &program,
        &dir,
        input.map(String::into_bytes),
        true,
        None,
    )?;
    Ok((
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status,
    ))
}

/// `C-u M-!`: inserts the output at point, leaving point before it and
/// the mark (inactive) after it.
fn insert_at_point(ed: &mut Editor, command: &str) -> CmdResult {
    ed.barf_if_read_only()?;
    let pt = ed.point();
    ed.push_mark(pt, true, false);
    let b = ed.current;
    save_pos_or_erase(ed, b, true);
    let (text, _) = run(ed, command, None).map_err(crate::process::sync_error)?;
    ed.insert(&text)?;
    ed.deactivate_mark = true;
    exchange_point_and_mark(ed);
    Ok(())
}

/// `C-u M-|`: replaces the region with the output, leaving point and the
/// mark (inactive) around it.
fn replace_region(ed: &mut Editor, region: std::ops::Range<usize>, command: &str) -> CmdResult {
    let swap = region.start < region.end;
    ed.set_point(region.start);
    ed.push_mark(region.start, true, false);
    ed.barf_if_read_only()?;
    let input = ed.slice(region.clone());
    let (text, _) = run(ed, command, Some(input)).map_err(crate::process::sync_error)?;
    ed.replace(region.clone(), &text)?;
    ed.deactivate_mark = true;
    ed.set_point(region.start + text.len());
    ed.cur_mut().set_mark_pos(region.start);
    if swap {
        exchange_point_and_mark(ed);
    }
    Ok(())
}

/// Swaps point and the mark without activating it.
fn exchange_point_and_mark(ed: &mut Editor) {
    let pt = ed.point();
    if let Some(m) = ed.mark() {
        ed.set_point(m);
        ed.cur_mut().set_mark_pos(pt);
    }
}

/// `M-!` and `M-|` without a prefix argument: runs `command` with the
/// text of `region` as input and reports the output in the echo area or
/// in `*Shell Command Output*`.
fn output_to_buffer(ed: &mut Editor, region: std::ops::Range<usize>, command: &str) -> CmdResult {
    let input = ed.slice(region.clone());
    let cur = ed.current;
    let dir = ed.cur().default_directory.clone();
    let b = ed.get_buffer_create(OUTPUT_BUFFER, BufferKind::Special, Mode::Fundamental);
    ed.buf_mut(b).mode = Mode::Fundamental;
    let dont_erase = ed.get::<s::ShellCommandDontEraseBuffer>();
    let result = if b == cur && matches!(dont_erase.as_str(), "nil" | "erase") {
        // Run in the output buffer itself, the output replaces the
        // buffer's text.
        ed.cur_mut().text.set_read_only(false);
        let len = ed.text_len();
        ed.delete_region(0..len)?;
        ed.deactivate_mark = true;
        let r = run(ed, command, Some(input));
        if let Ok((text, _)) = &r {
            ed.insert(text)?;
        }
        r
    } else {
        ed.buf_mut(b).default_directory = dir;
        save_pos_or_erase(ed, b, false);
        let r = run(ed, command, Some(input));
        if let Ok((text, _)) = &r {
            let buf = ed.buf_mut(b);
            let pt = buf.point();
            buf.text
                .insert(pt, text)
                .map_err(|e| CmdError::Internal(e.into()))?;
            buf.text.set_point(pt + text.len());
        }
        r
    };
    // Without an exit status (`C-g`, or the shell didn't start), Emacs
    // reports an error.
    let exit = result.as_ref().ok().and_then(|(_, s)| *s).map(exit_kind);
    ed.buf_mut(b).mode_line_process = match &exit {
        None => vec![(" - Error".to_string(), None)],
        Some(Exit::Code(0)) => Vec::new(),
        Some(Exit::Code(c)) => vec![(format!(" - Exit [{c}]"), None)],
        Some(Exit::Signal(sig, _)) => vec![(format!(" - Signal [{}]", strsignal(*sig)), None)],
    };
    ed.needs_redisplay = true;
    if !ed.buf(b).is_empty() {
        display_message_or_buffer(ed, b);
        set_point_after_cmd(ed, b);
    } else {
        let msg = match exit {
            None => "(Shell command failed with error)".to_string(),
            Some(Exit::Code(0)) => "(Shell command succeeded with no output)".to_string(),
            Some(Exit::Signal(sig, _)) => {
                format!("(Shell command killed by signal {})", strsignal(sig))
            }
            Some(Exit::Code(c)) => {
                format!("(Shell command failed with code {c} and no output)")
            }
        };
        ed.message(msg);
    }
    match result {
        Ok(_) => Ok(()),
        Err(e) => Err(crate::process::sync_error(e)),
    }
}

/// `shell-command-save-pos-or-erase`: makes the output buffer writable,
/// then erases it, or keeps its text and remembers where point goes
/// afterwards, as `shell-command-dont-erase-buffer` says. `to_current`
/// means the output goes into the current buffer at point.
fn save_pos_or_erase(ed: &mut Editor, b: BufferId, to_current: bool) {
    let dont_erase = ed.get::<s::ShellCommandDontEraseBuffer>();
    let buf = ed.buf_mut(b);
    buf.text.set_read_only(false);
    let pos = match dont_erase.as_str() {
        "save-point" if !to_current => Some(buf.point()),
        "beg-last-out" if !to_current => Some(buf.len()),
        "erase" => None,
        "nil" if !to_current => None,
        _ => return,
    };
    match pos {
        Some(pos) => {
            let len = buf.len();
            buf.text.set_point(len);
            ed.shell_command_saved_pos.insert(0, (b, pos));
        }
        None => {
            buf.props.clear();
            let len = buf.len();
            let _ = buf.text.delete(0..len);
            buf.text.set_point(0);
        }
    }
}

/// `shell-command-set-point-after-cmd`: with `shell-command-dont-erase-buffer`
/// set, puts point in the output buffer where that setting says, in the
/// window showing it if there is one.
fn set_point_after_cmd(ed: &mut Editor, b: BufferId) {
    let dont_erase = ed.get::<s::ShellCommandDontEraseBuffer>();
    if dont_erase == "nil" || !ed.buffers.contains_key(b) {
        return;
    }
    let saved = ed
        .shell_command_saved_pos
        .iter()
        .find(|(sb, _)| *sb == b)
        .map(|&(_, p)| p);
    ed.shell_command_saved_pos.retain(|(sb, _)| *sb != b);
    let len = ed.buf(b).len();
    let pos = match saved {
        Some(p)
            if matches!(
                dont_erase.as_str(),
                "save-point" | "beg-last-out" | "end-last-out"
            ) =>
        {
            p.min(len)
        }
        _ => len,
    };
    let windows = ed.windows_showing(b);
    let w = windows
        .iter()
        .copied()
        .find(|&w| w == ed.selected)
        .or(windows.first().copied());
    if let Some(w) = w {
        ed.set_window_point(w, pos);
    }
    // Emacs sets only the window's point, but redisplaying the window's
    // mode line then takes the buffer's point there too, which is where
    // the next command's output goes with `end-last-out`.
    ed.buf_mut(b).text.set_point(pos);
}

/// `display-message-or-buffer`: shows the output buffer's text in the
/// echo area if it fits there (`max-mini-window-height` is a quarter of
/// the frame) and the buffer isn't already shown, or else shows the
/// buffer in another window, from the top.
fn display_message_or_buffer(ed: &mut Editor, b: BufferId) {
    let (cols, rows) = ed.frontend.size();
    let max = rows as f64 * 0.25;
    let lines = screen_lines(ed, b, cols as usize, (max as usize).max(1) + 1);
    if lines == 0 {
        return;
    }
    if (lines <= 1 || lines as f64 <= max) && ed.windows_showing(b).is_empty() {
        let buf = ed.buf_mut(b);
        let mut end = buf.len();
        if buf.text.char_before(end) == Some('\n') {
            end -= 1;
        }
        buf.text.set_point(end);
        let msg = buf.text.slice_string(0..end);
        ed.message(msg);
    } else {
        ed.buf_mut(b).text.set_point(0);
        let shown = !ed.windows_showing(b).is_empty();
        let (w, _) = crate::commands::windows::display_buffer(ed, b);
        if !shown {
            ed.set_window_start(w, 0);
            ed.set_window_point(w, 0);
        }
    }
}

/// How many screen lines the text of `b` takes in the echo area, `width`
/// columns wide (`count-screen-lines` in the minibuffer window), counting
/// at most `limit`.
fn screen_lines(ed: &Editor, b: BufferId, width: usize, limit: usize) -> usize {
    let p = crate::display::layout::Params {
        width,
        tab_width: ed.get_in::<s::TabWidth>(b).max(1) as usize,
        truncate: false,
        word_wrap: ed.get_in::<s::WordWrap>(b),
        hscroll: 0,
        long_line: 0,
        folds: std::sync::Arc::from([]),
        displays: std::sync::Arc::from([]),
        hint_faces: std::sync::Arc::from([]),
    };
    let t = &ed.buf(b).text;
    let (mut pos, mut n) = (0, 0);
    while pos < t.len() && n < limit {
        let rows = crate::display::layout::line_rows(t, pos, &p);
        n += rows.len();
        match rows.last() {
            Some(r) if r.end > pos => pos = r.end,
            _ => break,
        }
    }
    n
}

/// How a process ended.
enum Exit {
    Code(i32),
    /// A signal, and whether it dumped core.
    Signal(i32, bool),
}

fn exit_kind(st: ExitStatus) -> Exit {
    match (st.code(), st.signal()) {
        (_, Some(sig)) => Exit::Signal(sig, st.core_dumped()),
        (Some(c), None) => Exit::Code(c),
        (None, None) => Exit::Code(0),
    }
}

/// The system's name for signal `sig`: `Killed`, `Terminated`.
fn strsignal(sig: i32) -> String {
    // SAFETY: strsignal returns a pointer to a static or thread-local
    // string, which is copied before anything else can change it.
    let p = unsafe { libc::strsignal(sig) };
    if p.is_null() {
        return "unknown".to_string();
    }
    unsafe { std::ffi::CStr::from_ptr(p) }
        .to_string_lossy()
        .into_owned()
}

// ----------------------------------------------------------------
// M-&.

/// Starts `command` in the background with its output in
/// `*Async Shell Command*`, which is shown but not selected.
fn start_async(ed: &mut Editor, command: &str) -> CmdResult {
    let dir = ed.cur().default_directory.clone();
    let mut b = ed.get_buffer_create(ASYNC_BUFFER, BufferKind::Special, Mode::ShellCommand);
    if let Some(p) = ed.procs.for_buffer(b) {
        let pgid = p.pgid;
        let name = ed.buf(b).name.clone();
        match ed.get::<s::AsyncShellCommandBuffer>().as_str() {
            "confirm-kill-process" => {
                same_buffer_confirm(ed, "Kill it")?;
                signal_group(pgid, libc::SIGKILL);
            }
            "new-buffer" => b = ed.create_buffer(&name, BufferKind::Special, Mode::ShellCommand),
            "confirm-rename-buffer" | "rename-buffer" => {
                if ed.get::<s::AsyncShellCommandBuffer>() == "confirm-rename-buffer" {
                    same_buffer_confirm(ed, "Rename it")?;
                }
                rename_uniquely(ed, b);
                b = ed.get_buffer_create(&name, BufferKind::Special, Mode::ShellCommand);
            }
            _ => {
                same_buffer_confirm(ed, "Use a new buffer")?;
                b = ed.create_buffer(&name, BufferKind::Special, Mode::ShellCommand);
            }
        }
    }
    save_pos_or_erase(ed, b, false);
    {
        let buf = ed.buf_mut(b);
        buf.default_directory = dir.clone();
        buf.mode = Mode::ShellCommand;
    }
    ed.start_process(Start {
        name: "Shell".to_string(),
        kind: ProcKind::AsyncShell,
        program: Program::Shell(command.to_string()),
        dir,
        buffer: b,
    })?;
    ed.buf_mut(b).mode_line_process = vec![(":run".to_string(), None)];
    let shown = !ed.windows_showing(b).is_empty();
    let (w, _) = crate::commands::windows::display_buffer(ed, b);
    if !shown {
        let pt = ed.buf(b).point();
        ed.set_window_point(w, pt);
    }
    Ok(())
}

/// `shell-command--same-buffer-confirm`: asks whether to `action`, with
/// help for `C-h`, and gives up unless the answer is yes.
fn same_buffer_confirm(ed: &mut Editor, action: &str) -> CmdResult {
    let help = format!(
        "There's a command already running in the default buffer,\n\
         so we can't start a new one in the same one.\n\n\
         Answering \"yes\" will {}.\n\n\
         Answering \"no\" will exit without doing anything, and won't\n\
         start the new command.\n\n\
         Also see the `async-shell-command-buffer' variable.",
        action.to_lowercase()
    );
    let prompt = format!("A command is running in the default buffer.  {action}? ");
    if ed.yes_or_no_p_with_help(&prompt, &help)? {
        Ok(())
    } else {
        Err(CmdError::user("Shell command in progress"))
    }
}

/// `rename-uniquely`: gives `b` the first free name `NAME<N>`.
fn rename_uniquely(ed: &mut Editor, b: BufferId) {
    let name = ed.buf(b).name.clone();
    let base = match name.rfind('<') {
        Some(i) if name.ends_with('>') => name[..i].to_string(),
        _ => name.clone(),
    };
    let new = ed.generate_new_buffer_name(&base);
    ed.buf_mut(b).name = new;
    ed.needs_redisplay = true;
}

/// Output of an `M-&` command, appended at its process mark with carriage
/// returns handled as a terminal would (`comint-output-filter`). Point,
/// and windows whose point was at the end of the output, follow it.
pub fn async_filter(ed: &mut Editor, b: BufferId, mark: noel_text::MarkerId, text: &str) {
    crate::compile::insert_output(ed, b, mark, text);
}

/// The end of an `M-&` command (`shell-command-sentinel`): says how it
/// ended in the echo area, as `COMMAND: finished.`, and puts point where
/// `shell-command-dont-erase-buffer` says. The mode line, which showed
/// `:run`, shows `:no process` once no process is left in the buffer.
pub fn async_sentinel(ed: &mut Editor, p: &Process, status: ExitStatus) {
    let b = p.buffer;
    set_point_after_cmd(ed, b);
    // The buffer may have been killed, hanging up on the command.
    if ed.buffers.contains_key(b) && ed.procs.for_buffer(b).is_none() {
        ed.buf_mut(b).mode_line_process = vec![(":no process".to_string(), None)];
    }
    ed.needs_redisplay = true;
    ed.message(format!(
        "{}: {}.",
        p.program.describe(),
        describe_status(status)
    ));
}

/// How Emacs describes a process's end (`status_message`): `finished`,
/// `exited abnormally with code 1`, `killed`.
fn describe_status(status: ExitStatus) -> String {
    match exit_kind(status) {
        Exit::Code(0) => "finished".to_string(),
        Exit::Code(c) => format!("exited abnormally with code {c}"),
        Exit::Signal(sig, core) => {
            let mut name = strsignal(sig);
            if let Some(c) = name.chars().next() {
                name = c.to_lowercase().chain(name.chars().skip(1)).collect();
            }
            if core {
                name.push_str(" (core dumped)");
            }
            name
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ampersand() {
        assert_eq!(strip_ampersand("sleep 1 &"), Some("sleep 1"));
        assert_eq!(strip_ampersand("sleep 1&  \t"), Some("sleep 1"));
        assert_eq!(strip_ampersand("a & &"), Some("a &"));
        assert_eq!(strip_ampersand("a && b"), None);
        assert_eq!(strip_ampersand("echo hi"), None);
    }

    #[test]
    fn words_and_quoting() {
        assert_eq!(word_start("cat foo", 7), 4);
        assert_eq!(word_start("cat a\\ b", 8), 4);
        assert_eq!(word_start("a|b", 3), 2);
        assert_eq!(word_start("ls", 2), 0);
        assert_eq!(unquote("a\\ b\\\\"), "a b\\");
        assert_eq!(quote("a b$c"), "a\\ b\\$c");
    }

    #[test]
    fn programs() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::testing::TempDir::new("shell-path");
        let make = |name: &str, mode: u32| {
            let p = dir.path().join(name);
            std::fs::write(&p, "").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        make("zzprog", 0o755);
        make("zzdata", 0o644);
        make("other", 0o755);
        std::fs::create_dir(dir.path().join("zzdir")).unwrap();
        let path = std::env::join_paths([dir.path(), Path::new("/nonexistent")]).unwrap();
        assert_eq!(programs_on_path(&path, "zz"), vec!["zzprog"]);
        assert_eq!(programs_on_path(&path, "").len(), 2);
    }

    #[test]
    fn relative_names() {
        let rel = |p: &str, d: &str| file_relative_name(Path::new(p), Path::new(d));
        assert_eq!(rel("/a/b/c.txt", "/a/b"), "c.txt");
        assert_eq!(rel("/a/b/c.txt", "/a/b/"), "c.txt");
        assert_eq!(rel("/a/b/c.txt", "/a/d"), "../b/c.txt");
        assert_eq!(rel("/a", "/a"), ".");
    }

    #[test]
    fn statuses() {
        use crate::testing::signal_description;

        let code = |c: i32| ExitStatus::from_raw(c << 8);
        assert_eq!(describe_status(code(0)), "finished");
        assert_eq!(describe_status(code(2)), "exited abnormally with code 2");
        for sig in [libc::SIGKILL, libc::SIGINT] {
            assert_eq!(
                describe_status(ExitStatus::from_raw(sig)),
                signal_description(sig).to_lowercase()
            );
        }
        assert_eq!(
            describe_status(ExitStatus::from_raw(libc::SIGSEGV | 0x80)),
            format!(
                "{} (core dumped)",
                signal_description(libc::SIGSEGV).to_lowercase()
            )
        );
        assert_eq!(strsignal(libc::SIGTERM), signal_description(libc::SIGTERM));
    }
}
