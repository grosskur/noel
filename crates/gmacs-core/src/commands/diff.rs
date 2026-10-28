//! Diffs of a buffer against its file, as Emacs's diff.el makes them:
//! `diff-buffer-with-file`, which `save-some-buffers`'s `d` answer uses
//! too, and the keys of a read-only `*Diff*` buffer from diff-mode.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::process::{Program, exit_code, run_sync, sync_error};

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "diff-buffer-with-file",
            diff_buffer_with_file,
            n,
            "&optional BUFFER",
            "Show the differences between a buffer and its file in *Diff*.\nThis runs the external program `diff'."
        ),
        cmd!(
            "diff-hunk-next",
            diff_hunk_next,
            n,
            "&optional COUNT",
            "Go to the next COUNT'th hunk."
        ),
        cmd!(
            "diff-hunk-prev",
            diff_hunk_prev,
            n,
            "&optional COUNT",
            "Go to the previous COUNT'th hunk."
        ),
    ]
}

const BUFFER: &str = "*Diff*";

/// What a `*Diff*` buffer compares, so `g` can run the diff again.
#[derive(Clone, Debug)]
pub struct DiffSource {
    pub file: PathBuf,
    pub buffer: BufferId,
}

/// `shell-quote-argument` for a POSIX shell: a backslash before every
/// character but those of portable file names, and newlines in quotes.
fn shell_quote(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\n' => out.push_str("'\n'"),
            '-' | '_' | '.' | '/' => out.push(c),
            c if c.is_ascii_alphanumeric() => out.push(c),
            c => {
                out.push('\\');
                out.push(c);
            }
        }
    }
    out
}

/// Whether `diff` takes `--label`, asked once (`diff-check-labels`).
fn diff_takes_labels() -> bool {
    static LABELS: OnceLock<bool> = OnceLock::new();
    *LABELS.get_or_init(|| {
        std::process::Command::new("diff")
            .arg("--help")
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("--label"))
    })
}

/// Writes buffer `b`'s text, as saving would encode it, to a new
/// temporary file only the user can read (`diff-file-local-copy`).
fn temp_copy(ed: &Editor, b: BufferId) -> Result<PathBuf, CmdError> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let buf = ed.buf(b);
    let dir = std::env::temp_dir();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let mut n = std::process::id() as u64 ^ nanos;
    for _ in 0..100 {
        let name: String = (0..6)
            .map(|_| {
                const CHARS: &[u8] =
                    b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
                n = n
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                CHARS[(n >> 33) as usize % CHARS.len()] as char
            })
            .collect();
        let path = dir.join(format!("buffer-content-{name}"));
        let f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path);
        match f {
            Ok(mut f) => {
                let format = buf.file.as_ref().map(|f| f.format).unwrap_or_default();
                let mut w = std::io::BufWriter::new(&mut f);
                let written =
                    gmacs_text::encode(buf.text.rope(), format, &mut w).and_then(|_| w.flush());
                if let Err(e) = written {
                    drop(w);
                    let _ = std::fs::remove_file(&path);
                    return Err(CmdError::user(format!("Writing {}: {e}", path.display())));
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(CmdError::user(format!("Creating {}: {e}", path.display()))),
        }
    }
    Err(CmdError::user("Cannot create a temporary file"))
}

/// Runs `diff -u FILE BUFFER` in `dir`, comparing a file with buffer `b`,
/// and puts the command and its output in `target`, or `*Diff*`, which it
/// returns (`diff-no-select`).
pub fn diff_no_select(
    ed: &mut Editor,
    file: &Path,
    b: BufferId,
    dir: PathBuf,
    target: Option<BufferId>,
) -> Result<BufferId, CmdError> {
    let copy = temp_copy(ed, b)?;
    let mut args = Vec::new();
    if diff_takes_labels() {
        args.push("--label".to_string());
        args.push(file.display().to_string());
        args.push("--label".to_string());
        args.push(format!("#<buffer {}>", ed.buf(b).name));
    }
    args.push(file.display().to_string());
    args.push(copy.display().to_string());
    let mut command = String::from("diff -u");
    for a in &args {
        command.push(' ');
        command.push_str(&shell_quote(a));
    }
    let out = run_sync(ed, &Program::Shell(command.clone()), &dir, None, true, None);
    let _ = std::fs::remove_file(&copy);
    let out = out.map_err(sync_error)?;
    let status = match out.status.map(exit_code) {
        Some(0) => " (no differences)",
        Some(2) => " (diff error)",
        _ => "",
    };
    let text = format!(
        "{command}\n{}\nDiff finished{status}.  {}\n",
        String::from_utf8_lossy(&out.stdout),
        crate::display::modeline::current_time_string()
    );
    let d = match target {
        Some(d) => d,
        None => ed.get_buffer_create(
            BUFFER,
            BufferKind::Special,
            Mode::Lang(gmacs_syntax::Lang::Diff),
        ),
    };
    // Emacs erases the buffer and inserts the diff, which leaves it
    // modified and every window showing it at the start.
    let buf = ed.buf_mut(d);
    buf.set_contents(&text);
    buf.text.set_read_only(true);
    buf.default_directory = dir;
    buf.diff_source = Some(DiffSource {
        file: file.to_path_buf(),
        buffer: b,
    });
    for w in ed.windows_showing(d) {
        ed.set_window_start(w, 0);
        ed.set_window_point(w, 0);
    }
    Ok(d)
}

/// Runs the diff that buffer `d` shows again, for `revert-buffer` there.
pub fn revert_diff(ed: &mut Editor, d: BufferId) -> Option<CmdResult> {
    let src = ed.buf(d).diff_source.clone()?;
    if !ed.buffers.contains_key(src.buffer) {
        return Some(Err(CmdError::user("Selecting deleted buffer")));
    }
    let dir = ed.buf(d).default_directory.clone();
    Some(diff_no_select(ed, &src.file, src.buffer, dir, Some(d)).map(|_| ()))
}

pub fn diff_buffer_with_file(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let name = ed.cur().name.clone();
    let chosen = ed.read_buffer("Buffer", Some(&name), true)?;
    let b = ed
        .find_buffer(&chosen)
        .ok_or_else(|| CmdError::user(format!("No such buffer {chosen}")))?;
    let Some(file) = ed.buf(b).file.as_ref().map(|f| f.path.clone()) else {
        return Err(CmdError::user("Buffer is not visiting a file"));
    };
    // The diff runs in the chosen buffer's directory, as Emacs runs it
    // with that buffer current.
    let dir = ed.buf(b).default_directory.clone();
    let d = diff_no_select(ed, &file, b, dir, None)?;
    crate::commands::windows::display_buffer(ed, d);
    Ok(())
}

// ----------------------------------------------------------------
// Hunks (`diff-hunk-next`, `diff-hunk-prev`), in unified diffs, the
// kind `diff -u` writes.

/// The starts of the hunk header lines (`@@ -1,3 +1,4 @@`), with their
/// ends.
fn hunk_headers(t: &gmacs_text::Text) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < t.len() {
        let eol = t.eol(pos);
        if t.byte_at(pos) == Some(b'@') && unified_header_end(&t.slice_string(pos..eol)).is_some() {
            out.push((pos, eol));
        }
        pos = eol + 1;
    }
    out
}

/// The length of a unified hunk header at the start of `line`:
/// `@@ -N[,N] +N[,N] @@`.
fn unified_header_end(line: &str) -> Option<usize> {
    let rest = line.strip_prefix("@@ -")?;
    let range = |s: &str| -> Option<usize> {
        let digits = s.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let s2 = &s[digits..];
        if let Some(r) = s2.strip_prefix(',') {
            let more = r.bytes().take_while(u8::is_ascii_digit).count();
            if more == 0 {
                return None;
            }
            Some(digits + 1 + more)
        } else {
            Some(digits)
        }
    };
    let a = range(rest)?;
    let rest2 = rest[a..].strip_prefix(" +")?;
    let b = range(rest2)?;
    rest2[b..].strip_prefix(" @@")?;
    Some(4 + a + 2 + b + 3)
}

/// The end of the hunk whose header starts at `start`: the start of the
/// first line after it that isn't a context, added, removed or
/// "\ No newline" line.
fn hunk_end(t: &gmacs_text::Text, start: usize) -> usize {
    let mut pos = t.eol(start) + 1;
    while pos < t.len() {
        match t.char_at(pos) {
            Some(' ' | '+' | '-' | '\\') => pos = t.eol(pos) + 1,
            _ => return pos,
        }
    }
    t.len()
}

pub fn diff_hunk_next(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let count = arg.count();
    if count < 0 {
        return hunk_prev(ed, -count);
    }
    if count == 0 {
        return Ok(());
    }
    let t = &ed.cur().text;
    let pt = ed.point();
    let headers = hunk_headers(t);
    let at_header = headers.iter().any(|&(s, _)| s == pt);
    // A header at point counts as the first one found, as Emacs's search
    // from point finds it.
    let count = (if at_header { count + 1 } else { count }) as usize;
    let ahead: Vec<usize> = headers
        .iter()
        .map(|&(s, _)| s)
        .filter(|&s| s >= pt)
        .collect();
    let target = match ahead.get(count - 1) {
        Some(&s) => s,
        None if at_header => {
            ed.set_point(hunk_end(t, pt));
            return Ok(());
        }
        None => return Err(CmdError::user("No next hunk")),
    };
    ed.set_point(target);
    // As easy-mmode's navigation does, but not in a keyboard macro: a
    // hunk whose end isn't in view goes to the middle of the window
    // (`(recenter '(0))`, which is `C-u C-l`), unless that would scroll
    // back.
    let end = hunk_end(&ed.cur().text, target);
    let w = ed.selected;
    let visible = ed.win(w).rows.iter().any(|r| r.start <= end && end < r.end)
        || ed
            .win(w)
            .rows
            .last()
            .is_some_and(|r| r.end == end && end == ed.cur().len());
    if !visible && ed.kmacro.depth == 0 {
        let start = ed.window_start(w);
        crate::commands::scroll::recenter(ed, None);
        if ed.window_start(w) < start {
            ed.set_window_start(w, start);
        }
    }
    Ok(())
}

pub fn diff_hunk_prev(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let count = arg.count();
    if count < 0 {
        return diff_hunk_next(ed, PrefixArg::Num(-count));
    }
    hunk_prev(ed, count)
}

fn hunk_prev(ed: &mut Editor, count: i64) -> CmdResult {
    if count == 0 {
        return Ok(());
    }
    let pt = ed.point();
    // A search backward finds headers that end before point; a header's
    // match runs to the end of its line.
    let behind: Vec<usize> = hunk_headers(&ed.cur().text)
        .into_iter()
        .filter(|&(_, end)| end <= pt)
        .map(|(s, _)| s)
        .collect();
    let i = behind.len().checked_sub(count as usize);
    match i.and_then(|i| behind.get(i)) {
        Some(&s) => {
            ed.set_point(s);
            Ok(())
        }
        None => Err(CmdError::user("No previous hunk")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_as_shell_quote_argument_does() {
        assert_eq!(shell_quote(""), "''");
        assert_eq!(shell_quote("/tmp/a-b_c.txt"), "/tmp/a-b_c.txt");
        assert_eq!(shell_quote("#<buffer t.txt>"), "\\#\\<buffer\\ t.txt\\>");
        assert_eq!(shell_quote("a\nb"), "a'\n'b");
    }

    #[test]
    fn finds_unified_hunk_headers() {
        assert_eq!(unified_header_end("@@ -1,3 +1,4 @@"), Some(15));
        assert_eq!(unified_header_end("@@ -1 +1 @@ fn main()"), Some(11));
        assert_eq!(unified_header_end("@@ -1,3 +1,4"), None);
        assert_eq!(unified_header_end("--- a"), None);
    }
}
