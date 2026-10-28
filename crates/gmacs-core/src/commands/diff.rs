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
        cmd!(
            "diff-goto-source",
            diff_goto_source,
            n,
            "&optional OTHER-FILE",
            "Jump to the corresponding source line.\nWith a prefix argument, go to the old file instead of the new one."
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

// ----------------------------------------------------------------
// The source of a hunk (`diff-goto-source`).

/// `diff-goto-source` (`RET`, `o`, `C-c C-c`): goes to the text the hunk
/// at point changes, in the new file, or the old one with a prefix
/// argument, found nearest the hunk's line as it is on the side of point
/// (the new side unless point is on a removed line), or else on the
/// other. Only unified hunks are understood.
pub fn diff_goto_source(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let other = !arg.is_none();
    let t = &ed.cur().text;
    let pt = ed.point();
    let headers = hunk_headers(t);
    // The hunk point is in, or else the next one, or the last.
    let start = headers
        .iter()
        .rev()
        .find(|&&(s, _)| s <= pt && pt < hunk_end(t, s))
        .or_else(|| headers.iter().find(|&&(s, _)| s >= pt))
        .or_else(|| headers.last())
        .map(|&(s, _)| s)
        .ok_or_else(|| CmdError::user("Can't find the beginning of the hunk"))?;
    let hunk = t.slice_string(start..hunk_end(t, start));
    let offset = pt.saturating_sub(start);
    let line = t.slice_string(t.bol(pt)..t.eol(pt));
    // On a removed line, the old side first.
    let reverse = !line.starts_with(['-', '<']);
    let src = hunk_text(&hunk, reverse, offset);
    let dst = hunk_text(&hunk, !reverse, offset);
    let (old_line, new_line) =
        hunk_lines(&hunk).ok_or_else(|| CmdError::user("Can't find the hunk header"))?;
    let target = if other { old_line } else { new_line };
    let file = find_file_name(ed, start, other)?;
    let fb = crate::files::find_file_noselect(ed, &file)?;
    let ft = &ed.buf(fb).text;
    let orig = ft.line_start(
        target
            .saturating_sub(1)
            .min(ft.line_count().saturating_sub(1)),
    );
    let found = match find_text(ft, &src.0, orig) {
        Some(r) => Some((r, &src, false)),
        None => find_text(ft, &dst.0, orig).map(|r| (r, &dst, true)),
    };
    let pos = match found {
        Some((r, (_, off), _)) => r.start + off,
        None => orig + src.1,
    };
    let w = crate::commands::windows::pop_to_buffer_other_window(ed, fb);
    ed.select_window(w);
    let pos = pos.min(ed.cur().len());
    ed.set_point(pos);
    Ok(())
}

/// The text of a unified hunk's new side (`dest`), or its old side, and
/// where `offset`, a position in the hunk, is in it, as Emacs's
/// `diff-hunk-text` deleting the rest leaves it.
fn hunk_text(hunk: &str, dest: bool, offset: usize) -> (String, usize) {
    let kill = if dest { '-' } else { '+' };
    let mut out = String::new();
    let mut at = None;
    let body = hunk.find('\n').map_or(hunk.len(), |i| i + 1);
    if offset < body {
        at = Some(0);
    }
    let lines: Vec<(usize, &str)> = hunk[body..]
        .split_inclusive('\n')
        .scan(body, |pos, l| {
            let start = *pos;
            *pos += l.len();
            Some((start, l))
        })
        .collect();
    let mut last = None;
    for (i, &(start, l)) in lines.iter().enumerate() {
        let first = l.chars().next();
        let within = at.is_none() && offset >= start && offset < start + l.len();
        if first == Some(kill) || first == Some('\\') {
            // A "\ No newline at end of file" line also takes the newline
            // before it, on the side it is about.
            let next = lines.get(i + 1).and_then(|(_, l)| l.chars().next());
            if first == Some('\\')
                && last != Some(kill)
                && (next.is_none() || (last == Some('-') && next == Some('+')))
                && out.ends_with('\n')
            {
                out.pop();
            }
            if within {
                at = Some(out.len());
            }
        } else {
            if within {
                at = Some(out.len() + (offset - start).saturating_sub(1));
            }
            out.push_str(l.get(first.map_or(0, char::len_utf8)..).unwrap_or(""));
        }
        last = first;
    }
    let at = at.unwrap_or(out.len()).min(out.len());
    (out, at)
}

/// The old and new start lines of a unified hunk: `@@ -OLD,N +NEW,N @@`.
fn hunk_lines(hunk: &str) -> Option<(usize, usize)> {
    let rest = hunk.strip_prefix("@@ -")?;
    let num = |s: &str| s.split([',', ' ']).next()?.parse::<usize>().ok();
    let old = num(rest)?;
    let new = num(rest.split_once(" +")?.1)?;
    Some((old, new))
}

/// The nearest occurrence of `text` to `orig`, ignoring case, after or
/// before it (`diff-find-text`).
fn find_text(t: &gmacs_text::Text, text: &str, orig: usize) -> Option<std::ops::Range<usize>> {
    let re = gmacs_text::Regex::literal(text, true, false);
    let forward = t.search_forward(&re, orig, t.len()).map(|m| m.range());
    let back_from = t
        .rope()
        .floor_char_boundary((orig + text.len()).min(t.len()));
    let back = t.search_backward(&re, back_from, 0).map(|m| m.range());
    match (forward, back) {
        (Some(f), Some(b)) if f.start - orig > orig.saturating_sub(b.start) => Some(b),
        (Some(f), _) => Some(f),
        (None, b) => b,
    }
}

/// The file the hunk starting at `start` is about (`diff-find-file-name`):
/// for the new file, the name on an `Index:` line before it; then the new
/// file's name on its `+++` line, then the old one's on `---` (the other
/// way round for `old`); then those of the `diff` line; each tried as it
/// is and then without its leading directories; or else one asked for.
fn find_file_name(ed: &mut Editor, start: usize, old: bool) -> Result<PathBuf, CmdError> {
    let t = &ed.cur().text;
    let dir = ed.cur().default_directory.clone();
    let line = |l: usize| {
        let s = t.line_start(l);
        t.slice_string(s..t.eol(s))
    };
    let name = |s: &str| s.split('\t').next().unwrap_or("").to_string();
    let first = t.line_of(start);
    let mut names: Vec<String> = Vec::new();
    // `Index:`, back to the previous hunk.
    if !old {
        let index = (0..first)
            .rev()
            .map(line)
            .take_while(|l| !l.starts_with("@@"))
            .find_map(|l| l.strip_prefix("Index: ").map(str::to_string));
        names.extend(index);
    }
    // The file's header, and the `diff` line from where it, or the hunk,
    // is.
    let mut from = first;
    for l in (1..first).rev() {
        if let Some(new) = line(l).strip_prefix("+++ ")
            && let Some(prev) = line(l - 1).strip_prefix("--- ").map(str::to_string)
        {
            let (o, n) = (name(&prev), name(new));
            names.extend(if old { [o, n] } else { [n, o] });
            from = l - 1;
            break;
        }
    }
    let diff_line = (0..from).rev().map(line).find(|l| l.starts_with("diff "));
    if let Some(d) = diff_line {
        let files: Vec<&str> = d["diff ".len()..]
            .split_whitespace()
            .filter(|w| !w.starts_with('-'))
            .collect();
        if let [a, b] = files[..] {
            names.extend(if old { [a, b] } else { [b, a] }.map(str::to_string));
        }
    }
    let mut tries = names.clone();
    while !tries.is_empty() {
        if let Some(f) = tries.iter().map(|n| dir.join(n)).find(|p| p.is_file()) {
            return Ok(f);
        }
        tries = tries
            .iter()
            .filter_map(|n| n.split_once('/').map(|(_, rest)| rest.to_string()))
            .collect();
    }
    // Asked in the first name's directory, with its file name to start,
    // or with no name, the directory's own (`expand-file-name` of "").
    let guess = names.first().map_or(dir.clone(), |n| dir.join(n));
    let parent = guess.parent().map(Path::to_path_buf);
    let initial = guess.file_name().map(|f| f.to_string_lossy().into_owned());
    let prompt = format!("Use file {}: ", guess.display());
    ed.read_file_name(&prompt, parent, Some(guess), true, initial.as_deref())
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
