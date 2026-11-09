//! Formatting on save (design §19).
//!
//! A buffer's formatter is a program that reads the buffer's text on its
//! standard input and prints it formatted. Saving runs it after the
//! "changed on disk" question and before writing (§17.3), and
//! `M-x format-buffer` runs it alone. It runs in the file's directory,
//! with `{file}` in its arguments standing for the file's path. Its
//! output is applied as a line diff, hunk by hunk from the end, so point,
//! the mark and window starts move with the edits as they do with
//! `gofmt-before-save`'s RCS patch, and one `undo` takes the formatting
//! back. Hunks are narrowed to what changed within their lines (see
//! [`edits`]), which keeps markers on reindented lines in place.
//!
//! A language's formatter is the project config's
//! `[language.NAME.format-on-save]`, once the project file is trusted
//! (§20), or else the user config's; as in Emacs, there is none
//! otherwise. The project config can turn the user's off with
//! `format-on-save = false`.
//!
//! What noel says follows go-mode's `gofmt`: `Applied NAME`, `Buffer is already formatted`
//! (go-mode's "gofmted"), and on failure `Could not apply NAME`, with the
//! formatter's errors after a `NAME errors:` line in `*NAME Errors*`, in
//! compilation mode, and the unformatted text saved. As in go-mode and
//! dprint.el, the name the formatter gives its input (`<standard input>`)
//! becomes the file's name, so the errors point at the file. `C-g` and
//! the timeout (`noel-format-timeout`) cancel the formatter and the
//! save, as a quit or an error in `before-save-hook` does. A formatter
//! that can't be started doesn't stop the save, although in Emacs its
//! error would: the error, in Emacs's words, is shown after `Wrote`.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::process::{Program, SyncError, exit_code, run_sync};
use crate::settings::s;
use crate::window::WindowId;

pub fn commands() -> Vec<CommandSpec> {
    vec![cmd!(
        "format-buffer",
        format_buffer,
        CmdFlags::CHANGES,
        "",
        "Format the current buffer with its language's formatter, without saving.\nThe formatter is the one saving runs: see `[language.NAME.format-on-save]'\nin the config."
    )]
}

/// A `format-on-save` entry in a config file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatOnSave {
    /// `format-on-save = false`, or an empty command: no formatter.
    Off,
    /// A program and its arguments; `quiet`, it runs only if installed and
    /// says only `NAME failed`, as a `before-save-hook` that checks
    /// `executable-find` first does.
    Command { argv: Vec<String>, quiet: bool },
    /// `{ eglot = true }`: the buffer's language server formats it, as
    /// `eglot-format-buffer` in `before-save-hook` does (design §27.8).
    Eglot,
}

/// Reads a `format-on-save` value: `false`, or a table with a `command`
/// list and optionally `quiet`.
pub fn parse_format_on_save(
    v: &toml::Value,
    ctx: &str,
    warnings: &mut Vec<String>,
) -> Option<FormatOnSave> {
    let t = match v {
        toml::Value::Boolean(false) => return Some(FormatOnSave::Off),
        toml::Value::Table(t) => t,
        _ => {
            warnings.push(format!(
                "{ctx}: ‘format-on-save’ must be false or a table such as {{ command = [\"goimports\"] }}"
            ));
            return None;
        }
    };
    let ctx = format!("{ctx}.format-on-save");
    let mut command = None;
    let mut quiet = false;
    if let Some(e) = t.get("eglot") {
        return match e.as_bool() {
            Some(true) => Some(FormatOnSave::Eglot),
            Some(false) => Some(FormatOnSave::Off),
            None => {
                warnings.push(format!("{ctx}: ‘eglot’ must be true or false"));
                None
            }
        };
    }
    for (k, v) in t {
        if k == "quiet" {
            match v.as_bool() {
                Some(b) => quiet = b,
                None => warnings.push(format!("{ctx}: ‘quiet’ must be true or false")),
            }
            continue;
        }
        if k != "command" {
            warnings.push(format!("{ctx}: unknown key ‘{k}’"));
            continue;
        }
        let argv = v.as_array().and_then(|a| {
            a.iter()
                .map(|x| x.as_str().map(String::from))
                .collect::<Option<Vec<_>>>()
        });
        match argv {
            Some(argv) => command = Some(argv),
            None => {
                warnings.push(format!("{ctx}: ‘command’ must be a list of strings"));
                return None;
            }
        }
    }
    match command {
        Some(argv) if argv.is_empty() => Some(FormatOnSave::Off),
        Some(argv) => Some(FormatOnSave::Command { argv, quiet }),
        None => {
            warnings.push(format!("{ctx}: ‘command’ is missing"));
            None
        }
    }
}

/// Buffer `b`'s formatter, before `{file}` is expanded, or `None` if it
/// has none. A project config's formatter counts only once the project
/// file is trusted, which this asks about the first time.
pub fn buffer_formatter(ed: &mut Editor, b: BufferId) -> Result<Option<Vec<String>>, CmdError> {
    Ok(formatter_entry(ed, b)?.map(|(argv, _)| argv))
}

/// [`buffer_formatter`], and whether it runs quietly.
fn formatter_entry(ed: &mut Editor, b: BufferId) -> Result<Option<(Vec<String>, bool)>, CmdError> {
    let Some(lang) = ed.buf(b).mode.lang() else {
        return Ok(None);
    };
    let entry = match crate::project::format_on_save(ed, b)? {
        Some(f) => Some(f),
        None => ed
            .settings
            .user_format_on_save
            .get(lang.info().name)
            .cloned(),
    };
    Ok(match entry {
        Some(FormatOnSave::Command { argv, quiet }) => Some((argv, quiet)),
        Some(FormatOnSave::Off | FormatOnSave::Eglot) | None => None,
    })
}

/// Whether buffer `b`'s language server formats it on saving.
fn formats_with_eglot(ed: &mut Editor, b: BufferId) -> Result<bool, CmdError> {
    let Some(lang) = ed.buf(b).mode.lang() else {
        return Ok(false);
    };
    let entry = match crate::project::format_on_save(ed, b)? {
        Some(f) => Some(f),
        None => ed
            .settings
            .user_format_on_save
            .get(lang.info().name)
            .cloned(),
    };
    Ok(entry == Some(FormatOnSave::Eglot))
}

/// How a formatter run ended, short of an error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Formatted {
    /// The output differed from the buffer and was applied.
    Changed,
    /// The output was the buffer's text.
    Unchanged,
    /// The formatter failed; its errors are in `*NAME Errors*`.
    Failed,
    /// The formatter couldn't be started, for this reason, in Emacs's
    /// words: `Searching for program: No such file or directory, NAME`.
    NotStarted(String),
}

/// The name a formatter goes by in messages and its error buffer: its
/// program's file name.
pub fn formatter_name(argv: &[String]) -> String {
    let p = argv.first().map(String::as_str).unwrap_or("");
    Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string())
}

/// The buffer a formatter's errors go to (design §19).
pub fn error_buffer_name(name: &str) -> String {
    format!("*{name} Errors*")
}

/// How long the line diff may take before it settles for bigger hunks.
const DIFF_TIMEOUT: Duration = Duration::from_secs(1);

/// Runs formatter `argv` on buffer `b` and applies its output, saying
/// what happened as go-mode does, or with `quiet` as the author's
/// goimports hook does: nothing when it works, and only `NAME failed`
/// when it doesn't.
pub fn format_with(
    ed: &mut Editor,
    b: BufferId,
    argv: &[String],
    quiet: bool,
) -> Result<Formatted, CmdError> {
    let name = formatter_name(argv);
    let file = ed.buf(b).file.as_ref().map(|f| f.path.clone());
    let program = expand(argv, file.as_deref())?;
    let dir = file
        .as_deref()
        .and_then(Path::parent)
        .filter(|d| d.is_dir())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| ed.buf(b).default_directory.clone());
    let old = ed.buf(b).contents();
    let secs = ed.get_in::<s::FormatTimeout>(b);
    let timeout = (secs > 0).then(|| Duration::from_secs(secs as u64));
    let input = Some(old.clone().into_bytes());
    let out = match run_sync(ed, &Program::Argv(program), &dir, input, false, timeout) {
        Ok(out) => out,
        Err(SyncError::Start(why)) => return Ok(Formatted::NotStarted(why)),
        Err(SyncError::Quit) => return Err(CmdError::Quit),
        Err(SyncError::Timeout) => {
            return Err(CmdError::user(format!(
                "{name} timed out after {secs} second{}",
                if secs == 1 { "" } else { "s" }
            )));
        }
    };
    let new = match out.status {
        Some(st) if st.success() => match String::from_utf8(out.stdout) {
            // A formatter that prints nothing for real text was misused
            // (`dprint fmt` without `--stdin`); taking its output would
            // empty the buffer.
            Ok(new) if new.is_empty() && !old.trim().is_empty() => {
                Err(format!("{name} printed nothing\n"))
            }
            Ok(new) => Ok(new),
            Err(_) => Err(format!("{name} printed text that isn't UTF-8\n")),
        },
        Some(st) => {
            let mut why = String::from_utf8_lossy(&out.stderr).into_owned();
            if why.trim().is_empty() {
                why = String::from_utf8_lossy(&out.stdout).into_owned();
            }
            if why.trim().is_empty() {
                why = format!("{name} exited abnormally with code {}\n", exit_code(st));
            }
            Err(why)
        }
        None => Err(format!("{name} didn't report how it exited\n")),
    };
    match new {
        Ok(new) => {
            let changed = apply(ed, b, &old, &new)?;
            kill_error_buffer(ed, &name);
            if quiet {
                return Ok(if changed {
                    Formatted::Changed
                } else {
                    Formatted::Unchanged
                });
            }
            if changed {
                ed.message(format!("Applied {name}"));
                Ok(Formatted::Changed)
            } else {
                ed.message("Buffer is already formatted");
                Ok(Formatted::Unchanged)
            }
        }
        Err(_) if quiet => {
            ed.message(format!("{name} failed"));
            Ok(Formatted::Failed)
        }
        Err(errors) => {
            ed.message(format!("Could not apply {name}"));
            show_errors(ed, b, &name, file.as_deref(), &errors);
            Ok(Formatted::Failed)
        }
    }
}

/// Expands `{file}` in a formatter's arguments.
fn expand(argv: &[String], file: Option<&Path>) -> Result<Vec<String>, CmdError> {
    if argv.is_empty() {
        return Err(CmdError::user("The formatter has no command"));
    }
    argv.iter()
        .map(|a| match file {
            _ if !a.contains("{file}") => Ok(a.clone()),
            Some(f) => Ok(a.replace("{file}", &f.to_string_lossy())),
            None => Err(CmdError::user(
                "Buffer does not seem to be associated with any file",
            )),
        })
        .collect()
}

/// Turns `b`'s text, `old`, into `new` with the edits of [`edits`], last
/// first. Returns whether anything changed.
fn apply(ed: &mut Editor, b: BufferId, old: &str, new: &str) -> Result<bool, CmdError> {
    let edits = edits(old, new, DIFF_TIMEOUT);
    if edits.is_empty() {
        return Ok(false);
    }
    if ed.buf(b).is_read_only() {
        return Err(ed.read_only_error(b));
    }
    ed.check_supersession(b)?;
    // Window starts at the start of a line stay at the start of one,
    // though the line they were on may have been joined to another.
    let starts: Vec<(WindowId, bool)> = ed
        .windows_showing(b)
        .into_iter()
        .map(|w| {
            let st = ed.window_start(w);
            (w, ed.buf(b).text.bol(st) == st)
        })
        .collect();
    let text = &mut ed.buf_mut(b).text;
    // The edits lie on character boundaries of the text as it was, and
    // the text is writable, so replacing can't fail.
    let applied: Result<(), _> = edits
        .into_iter()
        .rev()
        .try_for_each(|(from, to)| text.replace(from, &new[to]).map(drop));
    for (w, at_bol) in starts {
        let st = ed.window_start(w);
        let bol = ed.buf(b).text.bol(st);
        if at_bol && bol != st {
            ed.set_window_start(w, bol);
        }
    }
    ed.needs_redisplay = true;
    applied.map_err(|e| ed.text_error(b, e))?;
    Ok(true)
}

/// The edits that turn `old` into `new`, in order: a byte range of
/// `old` and the byte range of `new` that replaces it.
///
/// They come from a diff of the lines in which lines that differ only in
/// whitespace count as equal, as reindented lines do; those are then
/// edited one by one. Each edit leaves out the text its start and end
/// have in common with what replaces it, so a marker in a line the
/// formatter changed stays on the same character unless that character
/// changed, where `gofmt`'s RCS patch would move it to the start of the
/// hunk. A diff that takes longer than `timeout` makes do with bigger
/// hunks.
pub fn edits(old: &str, new: &str, timeout: Duration) -> Vec<(Range<usize>, Range<usize>)> {
    if old == new {
        return Vec::new();
    }
    let lines = |s: &str| -> (Vec<String>, Vec<usize>) {
        let mut keys = Vec::new();
        let mut starts = vec![0];
        for l in s.split_inclusive('\n') {
            keys.push(l.chars().filter(|c| !c.is_whitespace()).collect());
            starts.push(starts.last().unwrap() + l.len());
        }
        (keys, starts)
    };
    let ((ok, o), (nk, n)) = (lines(old), lines(new));
    let deadline = std::time::Instant::now().checked_add(timeout);
    let ops = similar::capture_diff_slices_deadline(similar::Algorithm::Myers, &ok, &nk, deadline);
    let mut out = Vec::new();
    // Replaces lines `from` of `old` with lines `to` of `new`, leaving
    // out what they have in common at their ends.
    let mut push = |from: Range<usize>, to: Range<usize>| {
        let (from, to) = (o[from.start]..o[from.end], n[to.start]..n[to.end]);
        let (a, b) = (&old[from.clone()], &new[to.clone()]);
        let mut p = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
        while !a.is_char_boundary(p) || !b.is_char_boundary(p) {
            p -= 1;
        }
        let max = (a.len() - p).min(b.len() - p);
        let mut s = a
            .bytes()
            .rev()
            .zip(b.bytes().rev())
            .take(max)
            .take_while(|(x, y)| x == y)
            .count();
        while !a.is_char_boundary(a.len() - s) || !b.is_char_boundary(b.len() - s) {
            s -= 1;
        }
        if p + s < a.len() || p + s < b.len() {
            out.push((from.start + p..from.end - s, to.start + p..to.end - s));
        }
    };
    // The lines changed since the last equal ones.
    let mut hunk: Option<(Range<usize>, Range<usize>)> = None;
    for op in ops {
        let (or, nr) = (op.old_range(), op.new_range());
        if op.tag() != similar::DiffTag::Equal {
            hunk = Some(match hunk {
                Some((h, k)) => (h.start..or.end, k.start..nr.end),
                None => (or, nr),
            });
            continue;
        }
        if let Some((h, k)) = hunk.take() {
            push(h, k);
        }
        for (i, j) in or.zip(nr) {
            push(i..i + 1, j..j + 1);
        }
    }
    if let Some((h, k)) = hunk {
        push(h, k);
    }
    out
}

/// Fills `*NAME Errors*` with a failed formatter's errors, in
/// compilation mode in the file's directory, and shows it.
fn show_errors(ed: &mut Editor, b: BufferId, name: &str, file: Option<&Path>, errors: &str) {
    let mut body = format!("{name} errors:\n");
    match file.and_then(Path::file_name) {
        Some(f) => {
            let f = f.to_string_lossy();
            body.push_str(
                &errors
                    .replace("<standard input>", &f)
                    .replace("<stdin>", &f),
            );
        }
        None => body.push_str(errors),
    }
    if !body.ends_with('\n') {
        body.push('\n');
    }
    let dir: PathBuf = ed.buf(b).default_directory.clone();
    let eb = ed.get_buffer_create(
        &error_buffer_name(name),
        BufferKind::Special,
        Mode::Compilation,
    );
    let buf = ed.buf_mut(eb);
    buf.mode = Mode::Compilation;
    buf.default_directory = dir;
    buf.text.set_undo_enabled(false);
    buf.set_contents(&body);
    buf.text.set_read_only(true);
    buf.text.set_modified(false);
    let dir = buf.default_directory.clone();
    crate::compile::parse_buffer(ed, eb, dir);
    let (w, _) = crate::commands::windows::display_buffer(ed, eb);
    ed.set_window_start(w, 0);
    ed.set_window_point(w, 0);
}

/// After a success, the errors of an earlier failure go away, with the
/// window that was made for them (`gofmt--kill-error-buffer`).
fn kill_error_buffer(ed: &mut Editor, name: &str) {
    let Some(eb) = ed.find_buffer(&error_buffer_name(name)) else {
        return;
    };
    for w in ed.windows_showing(eb) {
        crate::commands::windows::quit_window_restore(ed, w);
    }
    crate::commands::buffers::kill_buffer_internal(ed, eb);
}

/// Step 3 of saving `b` (design §17.3): runs its formatter, if it has
/// one. A quit, the timeout or another error stops the save. Returns
/// what to say once the file is written, if the formatter couldn't be
/// started.
pub fn before_save(ed: &mut Editor, b: BufferId) -> Result<Option<String>, CmdError> {
    if formats_with_eglot(ed, b)? {
        crate::lsp::refactor::format_before_save(ed, b)?;
        return Ok(None);
    }
    let Some((argv, quiet)) = formatter_entry(ed, b)? else {
        return Ok(None);
    };
    match format_with(ed, b, &argv, quiet)? {
        Formatted::NotStarted(why) if !quiet => Ok(Some(why)),
        _ => Ok(None),
    }
}

pub fn format_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    let Some(argv) = buffer_formatter(ed, b)? else {
        return Err(CmdError::user(format!(
            "No formatter for {} buffers",
            ed.buf(b).mode.name()
        )));
    };
    match format_with(ed, b, &argv, false)? {
        Formatted::NotStarted(why) => Err(CmdError::user(why)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Applies the edits to `old` as `apply` does.
    fn patch(old: &str, new: &str, timeout: Duration) -> String {
        let mut s = old.to_string();
        for (from, to) in edits(old, new, timeout).into_iter().rev() {
            s.replace_range(from, &new[to]);
        }
        s
    }

    #[test]
    fn edits_cover_only_changed_lines() {
        let old = "a\nb\nc\nd\n";
        let new = "a\nB\nc\nd\ne\n";
        assert_eq!(
            edits(old, new, DIFF_TIMEOUT),
            vec![(2..3, 2..3), (8..8, 8..10)]
        );
        assert!(edits(old, old, DIFF_TIMEOUT).is_empty());
        for (old, new) in [
            (old, new),
            ("", "x\n"),
            ("x\n", ""),
            ("a\nb", "a\nb\n"),
            ("a\nb\n", "a\nb"),
            ("1\n2\n3\n", "0\n1\n3\n4\n"),
            ("é\nü\n", "ü\né\n"),
            ("aé\n", "aè\n"),
            ("xé\n", "é\n"),
        ] {
            assert_eq!(patch(old, new, DIFF_TIMEOUT), new, "{old:?} -> {new:?}");
        }
    }

    #[test]
    fn edits_leave_common_text_alone() {
        // Reindenting replaces only the indentation, line by line.
        let old = "{\n    a(1)\n    b(2)\n}\n";
        let new = "{\n\ta(1)\n\tb(2)\n}\n";
        assert_eq!(
            edits(old, new, DIFF_TIMEOUT),
            vec![(2..6, 2..3), (11..15, 8..9)]
        );
        // Joining lines replaces what's between the parts that stay.
        let old = "f(a,\n  b)\n";
        let new = "f(a, b)\n";
        assert_eq!(edits(old, new, DIFF_TIMEOUT), vec![(4..6, 4..4)]);
        assert_eq!(
            edits("x:=1\n", "x := 1\n", DIFF_TIMEOUT),
            vec![(1..3, 1..5)]
        );
        // A reindented block with a line added keeps the lines paired.
        let old = "if a {\n  b()\n  c()\n}\n";
        let new = "if a {\n\tb()\n\n\tc()\n}\n";
        assert_eq!(
            edits(old, new, DIFF_TIMEOUT),
            vec![(7..9, 7..8), (13..13, 12..13), (13..15, 13..14)]
        );
    }

    #[test]
    fn a_slow_diff_still_patches() {
        let old: String = (0..20_000).map(|i| format!("{i}\n")).collect();
        let new: String = (0..20_000)
            .map(|i| format!("  {}\n", i * 7 % 20_000))
            .collect();
        assert_eq!(patch(&old, &new, Duration::ZERO), new);
        assert_eq!(patch(&old, &new, Duration::from_millis(50)), new);
    }

    #[test]
    fn parses_config_entries() {
        let parse = |s: &str| {
            let t: toml::Table = s.parse().unwrap();
            let mut w = Vec::new();
            let r = parse_format_on_save(&t["format-on-save"], "[language.go]", &mut w);
            (r, w)
        };
        let cmd = |argv: &[&str], quiet| FormatOnSave::Command {
            argv: argv.iter().map(|a| a.to_string()).collect(),
            quiet,
        };
        assert_eq!(
            parse("format-on-save = { command = [\"gofmt\", \"-s\"] }"),
            (Some(cmd(&["gofmt", "-s"], false)), vec![])
        );
        assert_eq!(
            parse("format-on-save = { command = [\"goimports\"], quiet = true }"),
            (Some(cmd(&["goimports"], true)), vec![])
        );
        assert_eq!(
            parse("format-on-save = false"),
            (Some(FormatOnSave::Off), vec![])
        );
        assert_eq!(
            parse("format-on-save = { command = [] }"),
            (Some(FormatOnSave::Off), vec![])
        );
        let (r, w) = parse("format-on-save = { command = \"gofmt\" }");
        assert_eq!(r, None);
        assert_eq!(
            w,
            ["[language.go].format-on-save: ‘command’ must be a list of strings"]
        );
        let (r, w) = parse("format-on-save = true");
        assert_eq!(r, None);
        assert_eq!(w.len(), 1);
        let (r, w) = parse("format-on-save = { cmd = [\"x\"] }");
        assert_eq!(r, None);
        assert_eq!(w.len(), 2, "{w:?}");
    }
}
