//! `compilation-mode`: running the compile command into `*compilation*`
//! with the oracle Emacs's header, footer and mode-line status.

use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::ExitStatus;

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, ReadOpts};
use crate::process::{ProcId, ProcKind, Process, Program, Start, signal_group};
use crate::settings::{SettingId, Value, s};

/// What a compilation buffer knows about its compilation.
#[derive(Clone, Debug)]
pub struct Compilation {
    /// The command and directory, which `recompile` runs again. A buffer
    /// noel filled itself, such as a formatter's errors, has no command.
    pub command: Option<String>,
    pub dir: PathBuf,
    /// When it started, for the duration in the footer.
    pub started: std::time::Instant,
    /// The numbers of errors, warnings and informational messages so far
    /// (`compilation-num-errors-found` and the others).
    pub counts: [usize; 3],
    /// The messages found so far, in order.
    pub messages: Vec<crate::compile::CompileMsg>,
    /// The last message visited (`compilation-current-error`).
    pub current: Option<usize>,
    /// Where the `=>` arrow is: the start of the current message's line
    /// (`overlay-arrow-position`).
    pub arrow: Option<usize>,
    /// The end of the lines parsed for messages so far.
    pub parsed: usize,
    /// What earlier lines told the parser: `make`'s directories, the
    /// severity a rustc location belongs to.
    pub parser: crate::compile::patterns::Parser,
    /// ANSI colors: the escape sequences in output arriving, and the
    /// colors of runs of text, sorted and not overlapping.
    pub sgr: crate::compile::sgr::SgrFilter,
    pub colors: Vec<(std::ops::Range<usize>, crate::compile::sgr::Attrs)>,
    /// Whether the first message at `compilation-skip-threshold` or above
    /// is still to move point to it (`compilation-auto-jump-to-next`).
    pub auto_jump: bool,
}

impl Compilation {
    fn new(command: Option<String>, dir: PathBuf, parsed: usize) -> Compilation {
        Compilation {
            command,
            dir,
            started: std::time::Instant::now(),
            counts: [0; 3],
            messages: Vec::new(),
            current: None,
            arrow: None,
            parsed,
            parser: Default::default(),
            sgr: Default::default(),
            colors: Vec::new(),
            auto_jump: false,
        }
    }

    /// The ANSI colors at `pos`.
    pub fn color_at(&self, pos: usize) -> Option<&crate::compile::sgr::Attrs> {
        let i = self.colors.partition_point(|(r, _)| r.end <= pos);
        self.colors
            .get(i)
            .filter(|(r, _)| r.start <= pos)
            .map(|(_, a)| a)
    }
}

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "compile",
            compile,
            CmdFlags::NONE,
            "COMMAND &optional COMINT",
            "Compile the program including the current buffer.\nModified buffers are saved first, and the command in `compile-command'\nruns in the current directory, with its output in *compilation*.  With a\nprefix argument, or when `compilation-read-command' is non-nil, ask for\nthe command first."
        ),
        cmd!(
            "recompile",
            recompile,
            CmdFlags::NONE,
            "&optional EDIT-COMMAND",
            "Run the last compilation again, in the same directory.\nWith a prefix argument, edit the command first."
        ),
        cmd!(
            "kill-compilation",
            kill_compilation,
            CmdFlags::NONE,
            "",
            "Interrupt the process of the current compilation."
        ),
    ]
}

/// The name of a compilation buffer.
pub const BUFFER: &str = "*compilation*";

pub fn compile(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let default = crate::project::compile_command(ed, ed.current)?;
    let command = if ed.get::<s::CompilationReadCommand>() || !arg.is_none() {
        read_command(ed, &default)?
    } else {
        default.clone()
    };
    if command != default {
        ed.set_setting(SettingId::CompileCommand, Value::Str(command.clone()));
    }
    save_buffers(ed)?;
    let dir = ed.cur().default_directory.clone();
    compilation_start(ed, command, dir)
}

/// `compilation-read-command`: the command, with `initial` to edit.
fn read_command(ed: &mut Editor, initial: &str) -> Result<String, CmdError> {
    ed.read_from_minibuffer(
        "Compile command: ",
        ReadOpts {
            initial: initial.to_string(),
            history: Some(HistKind::Compile),
            ..ReadOpts::default()
        },
    )
}

/// Saves modified buffers first, asking only with
/// `compilation-ask-about-save`.
fn save_buffers(ed: &mut Editor) -> CmdResult {
    let ask = ed.get::<s::CompilationAskAboutSave>();
    crate::commands::files::save_some_buffers_impl(ed, !ask, false)?;
    Ok(())
}

pub fn recompile(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    save_buffers(ed)?;
    let (mut command, dir) = match &ed.cur().compilation {
        Some(Compilation {
            command: Some(command),
            dir,
            ..
        }) => (command.clone(), dir.clone()),
        _ => {
            let dir = ed
                .find_buffer(BUFFER)
                .and_then(|b| ed.buf(b).compilation.as_ref())
                .map(|c| c.dir.clone())
                .unwrap_or_else(|| ed.cur().default_directory.clone());
            (crate::project::compile_command(ed, ed.current)?, dir)
        }
    };
    if !arg.is_none() {
        command = read_command(ed, &command)?;
    }
    compilation_start(ed, command, dir)
}

pub fn kill_compilation(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = compilation_buffer(ed);
    match b.and_then(|b| ed.procs.for_buffer(b)) {
        Some(p) => {
            signal_group(p.pgid, libc::SIGINT);
            Ok(())
        }
        // Emacs names the current buffer's mode here.
        None => Err(CmdError::user(format!(
            "The {} process is not running",
            ed.cur().mode.name().to_lowercase()
        ))),
    }
}

/// The compilation buffer commands act on: the current buffer if it is
/// one, else `*compilation*`.
pub fn compilation_buffer(ed: &Editor) -> Option<BufferId> {
    if ed.cur().compilation.is_some() {
        return Some(ed.current);
    }
    ed.find_buffer(BUFFER)
}

/// `compilation-start`: runs `command` in `dir` with its output in
/// `*compilation*`, which is shown but not selected. From a compilation
/// buffer, such as one `C-x x u` renamed, the output goes there instead
/// (`compilation-buffer-name`).
pub fn compilation_start(ed: &mut Editor, command: String, dir: PathBuf) -> CmdResult {
    let b = if ed.cur().mode == Mode::Compilation && ed.cur().compilation.is_some() {
        ed.current
    } else {
        ed.get_buffer_create(BUFFER, BufferKind::Special, Mode::Compilation)
    };
    if let Some(p) = ed.procs.for_buffer(b) {
        let id = p.id;
        if !ed.yes_or_no_p("A compilation process is running; kill it?")? {
            return Err(CmdError::user(format!(
                "Cannot have two processes in ‘{}’ at once",
                ed.buf(b).name
            )));
        }
        ed.delete_process(id);
    }
    let mut dir_str = ed.abbreviate(&dir);
    if !dir_str.ends_with('/') {
        dir_str.push('/');
    }
    let header = format!(
        "-*- mode: compilation; default-directory: {} -*-\nCompilation started at {}\n\n{command}\n",
        prin1_string(&dir_str),
        // Without the year, as compile.el takes the time.
        &crate::display::modeline::current_time_string()[..19],
    );
    {
        let buf = ed.buf_mut(b);
        buf.mode = Mode::Compilation;
        buf.default_directory = dir.clone();
        buf.text.set_undo_enabled(false);
        buf.props.clear();
        buf.with_writable(|t| {
            let len = t.len();
            t.replace(0..len, &header)
        })
        .map_err(|e| CmdError::Internal(e.into()))?;
        buf.text.set_point(0);
        buf.text.set_read_only(true);
        buf.text.set_modified(false);
        // The header is noel's, not output (`compilation-annotation`):
        // it has no messages or faces.
        buf.compilation = Some(Compilation::new(
            Some(command.clone()),
            dir.clone(),
            header.len(),
        ));
    }
    set_mode_line(ed, b, (":run", "compilation-mode-line-run"));
    // With compilation-scroll-output, point starts at the end, so that it
    // follows the output; with `first-error', until the first error.
    let scroll = ed.get::<s::CompilationScrollOutput>();
    let follow = if scroll == "nil" { 0 } else { ed.buf(b).len() };
    ed.buf_mut(b).text.set_point(follow);
    if let Some(c) = ed.buf_mut(b).compilation.as_mut() {
        c.auto_jump = scroll == "first-error";
    }
    let (w, _) = crate::commands::windows::display_buffer(ed, b);
    ed.set_window_start(w, 0);
    ed.set_window_point(w, follow);
    set_window_height(ed, w);
    ed.start_process(Start {
        name: "compilation".to_string(),
        kind: ProcKind::Compilation,
        program: Program::Shell(command),
        dir,
        buffer: b,
    })?;
    Ok(())
}

/// Puts buffer `b`, which noel filled with tool output, in compilation
/// mode with its messages found, relative to `dir`, so that `next-error`
/// can visit them.
pub fn parse_buffer(ed: &mut Editor, b: BufferId, dir: PathBuf) {
    let buf = ed.buf_mut(b);
    buf.mode = Mode::Compilation;
    buf.props.clear();
    buf.compilation = Some(Compilation::new(None, dir, 0));
    crate::compile::parse_new_lines(ed, b);
}

/// `compilation-set-window-height`: a compilation window that shares the
/// frame's width with others above or below gets
/// `compilation-window-height` lines, its mode line included.
fn set_window_height(ed: &mut Editor, w: crate::window::WindowId) {
    let height = ed.get::<s::CompilationWindowHeight>();
    if height <= 0 || ed.tree.leaves().len() < 2 || !ed.tree.is_full_width(w) {
        return;
    }
    let Some(rect) = ed.tree.rect(w) else {
        return;
    };
    let dir = crate::window::Dir::Vertical;
    let min = ed.min_size();
    let delta = height as i32 - rect.h as i32;
    if ed.tree.resize(w, dir, delta, min).is_err() {
        let (grow, shrink) = ed.tree.max_delta(w, dir, min);
        let _ = ed
            .tree
            .resize(w, dir, if delta > 0 { grow } else { -shrink }, min);
    }
    ed.needs_redisplay = true;
}

/// Sets the compilation buffer's mode-line status: `status` and its face,
/// then the message counts.
fn set_mode_line(ed: &mut Editor, b: BufferId, status: (&str, &'static str)) {
    let counts = ed.buf(b).compilation.as_ref().map_or([0; 3], |c| c.counts);
    let mut parts = vec![
        (status.0.to_string(), Some(status.1)),
        (" [".to_string(), None),
    ];
    for (i, face) in [
        "compilation-error",
        "compilation-warning",
        "compilation-info",
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            parts.push((" ".to_string(), None));
        }
        parts.push((counts[i].to_string(), Some(face)));
    }
    parts.push(("]".to_string(), None));
    ed.buf_mut(b).mode_line_process = parts;
    ed.needs_redisplay = true;
}

/// `compilation-filter`: inserts output at the process mark. Point, and
/// the point of each window showing the buffer, moves along with the
/// output if it was at the mark. Output leaves the buffer modified, as
/// it shows in the mode line (`%*`).
pub fn filter(ed: &mut Editor, _id: ProcId, b: BufferId, mark: noel_text::MarkerId, text: &str) {
    let Some(c) = ed.buf_mut(b).compilation.as_mut() else {
        insert_output(ed, b, mark, text);
        return;
    };
    let filtered = c.sgr.push(text);
    let at = ed.buf(b).text.marker_pos(mark);
    insert_output(ed, b, mark, &filtered.text);
    // Carriage returns rewrite the line, so colors are kept only for
    // output that has none.
    if !filtered.text.contains('\r')
        && let Some(c) = ed.buf_mut(b).compilation.as_mut()
    {
        let shift = |r: &std::ops::Range<usize>| at + r.start..at + r.end;
        c.colors
            .extend(filtered.runs.iter().map(|(r, a)| (shift(r), *a)));
    }
    let before = ed.buf(b).compilation.as_ref().map(|c| c.counts);
    crate::compile::parse_new_lines(ed, b);
    if ed.buf(b).compilation.as_ref().map(|c| c.counts) != before {
        set_mode_line(ed, b, (":run", "compilation-mode-line-run"));
    }
}

/// Inserts `text` at `mark` in `b`, interpreting carriage returns as a
/// terminal would (`comint-carriage-motion`): `\r\n` is a newline, and a
/// lone `\r` starts the line over.
pub fn insert_output(ed: &mut Editor, b: BufferId, mark: noel_text::MarkerId, text: &str) {
    let at = ed.buf(b).text.marker_pos(mark);
    let followers: Vec<_> = ed
        .windows_showing(b)
        .into_iter()
        .filter(|&w| ed.window_point(w) == at)
        .collect();
    let point_follows = ed.buf(b).text.point() == at;
    let buf = ed.buf_mut(b);
    let _ = buf.with_writable(|t| -> Result<(), noel_text::TextError> {
        let text = text.replace("\r\n", "\n");
        let mut rest = text.as_str();
        while let Some(i) = rest.find('\r') {
            let (before, after) = rest.split_at(i);
            let pos = t.marker_pos(mark);
            t.replace(pos..pos, before)?;
            // Back to the start of the line: what follows overwrites it.
            let end = t.marker_pos(mark);
            let bol = t.bol(end);
            t.replace(bol..end, "")?;
            rest = &after[1..];
        }
        let pos = t.marker_pos(mark);
        t.replace(pos..pos, rest)?;
        Ok(())
    });
    let end = ed.buf(b).text.marker_pos(mark);
    if point_follows {
        ed.buf_mut(b).text.set_point(end);
    }
    for w in followers {
        ed.set_window_point(w, end);
    }
    ed.needs_redisplay = true;
}

/// `compilation-sentinel`: writes how the compilation ended at the end of
/// the buffer and in its mode line, and says so in the echo area.
pub fn sentinel(ed: &mut Editor, p: &Process, status: ExitStatus) {
    let b = p.buffer;
    // Killed with its buffer: nothing to write in.
    if !ed.buffers.contains_key(b) {
        ed.needs_redisplay = true;
        return;
    }
    let (word, code, face) = describe_exit(status);
    let elapsed = ed
        .buf(b)
        .compilation
        .as_ref()
        .map_or(0.0, |c| c.started.elapsed().as_secs_f64());
    let duration = if elapsed < 10.0 {
        format!("{elapsed:.2} s")
    } else if elapsed < 60.0 {
        format!("{elapsed:.1} s")
    } else {
        let s = elapsed as u64;
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    };
    let footer = format!(
        "Compilation {word} at {}, duration {duration}\n",
        &crate::display::modeline::current_time_string()[..19]
    );
    // An escape sequence the output left unfinished is text after all.
    let rest = ed
        .buf_mut(b)
        .compilation
        .as_mut()
        .map(|c| c.sgr.finish().text)
        .unwrap_or_default();
    if !rest.is_empty() {
        let _ = ed.buf_mut(b).with_writable(|t| {
            let len = t.len();
            t.replace(len..len, &rest)
        });
    }
    // Point, and the points of windows, at the end follow the footer;
    // others stay where they are (`compilation-handle-exit`).
    let omax = ed.buf(b).len();
    let followers: Vec<_> = ed
        .windows_showing(b)
        .into_iter()
        .filter(|&w| ed.window_point(w) == omax)
        .collect();
    let point_follows = ed.buf(b).text.point() == omax;
    // The last line ends here even without a newline; the footer isn't
    // output.
    let _ = ed.buf_mut(b).with_writable(|t| {
        let len = t.len();
        t.replace(len..len, "\n")
    });
    crate::compile::parse_new_lines(ed, b);
    let buf = ed.buf_mut(b);
    let _ = buf.with_writable(|t| {
        let len = t.len();
        t.replace(len..len, &footer)
    });
    // The footer is never a message, but has faces.
    crate::compile::parse_new_lines(ed, b);
    let end = ed.buf(b).len();
    if point_follows {
        ed.buf_mut(b).text.set_point(end);
    }
    for w in followers {
        ed.set_window_point(w, end);
    }
    let kind = if status.signal().is_some() {
        "signal"
    } else {
        "exit"
    };
    set_mode_line(ed, b, (&format!(":{kind} [{code}]"), face));
    ed.message(format!("Compilation {word}"));
}

/// How Emacs describes a process's end: the word for the message, the
/// number in the mode line, and the mode line's face.
fn describe_exit(status: ExitStatus) -> (String, i32, &'static str) {
    match (status.code(), status.signal()) {
        (Some(0), _) => ("finished".into(), 0, "compilation-mode-line-exit"),
        (Some(c), _) => (
            format!("exited abnormally with code {c}"),
            c,
            "compilation-mode-line-fail",
        ),
        (None, Some(sig)) => {
            let word = match sig {
                libc::SIGINT => "interrupt",
                libc::SIGKILL => "killed",
                libc::SIGTERM => "terminated",
                libc::SIGSEGV => "segmentation fault",
                libc::SIGHUP => "hangup",
                libc::SIGQUIT => "quit",
                libc::SIGABRT => "abort",
                libc::SIGPIPE => "broken pipe",
                _ => "signal",
            };
            (word.into(), sig, "compilation-mode-line-fail")
        }
        (None, None) => ("finished".into(), 0, "compilation-mode-line-exit"),
    }
}

/// `prin1-to-string` of a string: quoted, with `"` and `\` escaped.
pub fn prin1_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

impl Editor {
    /// Kills process `id` and forgets it without running its sentinel, as
    /// `delete-process` does when a new compilation replaces it.
    pub fn delete_process(&mut self, id: ProcId) {
        if let Some(p) = self.procs.procs.remove(&id) {
            if p.running() {
                signal_group(p.pgid, libc::SIGKILL);
            }
            if let Some(b) = self.buffers.get_mut(p.buffer) {
                b.text.remove_marker(p.mark);
            }
        }
    }

    /// Hangs up on process `id` as killing its buffer does
    /// (`kill_buffer_processes`): `SIGHUP` to its group while its output
    /// hasn't ended, even once it has exited, for what it left running in
    /// the background. The process is kept, without its buffer's mark,
    /// until it ends and its sentinel runs.
    pub fn hang_up_process(&mut self, id: ProcId) {
        if let Some(p) = self.procs.procs.get(&id) {
            if !p.output_ended() {
                signal_group(p.pgid, libc::SIGHUP);
            }
            let (b, mark) = (p.buffer, p.mark);
            if let Some(b) = self.buffers.get_mut(b) {
                b.text.remove_marker(mark);
            }
        }
    }
}
