//! Diffs of a buffer against its file, as Emacs's diff.el makes them:
//! `diff-buffer-with-file`, which `save-some-buffers`'s `d` answer uses
//! too, and the keys of a read-only `*Diff*` buffer from diff-mode.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use noel_text::Text;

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
            "diff-file-next",
            diff_file_next,
            n,
            "&optional COUNT",
            "Go to the next COUNT'th file."
        ),
        cmd!(
            "diff-file-prev",
            diff_file_prev,
            n,
            "&optional COUNT",
            "Go to the previous COUNT'th file."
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
                    noel_text::encode(buf.text.rope(), format, &mut w).and_then(|_| w.flush());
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
            Mode::Lang(noel_syntax::Lang::Diff),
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
fn hunk_headers(t: &noel_text::Text) -> Vec<(usize, usize)> {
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

/// The end of the hunk whose header starts at `start` (`diff-end-of-hunk`):
/// after as many old and new lines as the header counts, an empty line
/// counting as context; or, if it has no old count, at the first line
/// that can't be in a hunk, or a file's header, before any empty lines.
fn hunk_end(t: &noel_text::Text, start: usize) -> usize {
    let header = t.slice_string(start..t.eol(start));
    // The header's match ends at its second `@@`.
    let after = start + unified_header_end(&header).unwrap_or(header.len());
    match hunk_counts(&header) {
        Some((old, new)) => counted_end(t, after, '-', old).max(counted_end(t, after, '+', new)),
        None => scanned_end(t, next_line(t, start)),
    }
}

/// The start of the line after `pos`'s, or the end of the text.
fn next_line(t: &noel_text::Text, pos: usize) -> usize {
    (t.eol(pos) + 1).min(t.len())
}

/// A unified hunk header's counts of old and new lines, if it has the old
/// one: `@@ -N,OLD +N[,NEW] @@`, `NEW` 1 if it isn't there.
fn hunk_counts(header: &str) -> Option<(usize, usize)> {
    let rest = header.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let new = rest.split_once(" @@")?.0;
    let count = |r: &str| r.split_once(',').and_then(|(_, n)| n.parse::<usize>().ok());
    Some((count(old)?, count(new).unwrap_or(1)))
}

/// Where the `n` lines of one side end, searching from `from`, on the
/// header: the line after the `n`th that starts with `side` or a space
/// or is empty, and after a "\ No newline" line that follows it. Short
/// of `n`, it is the line after the header. As Emacs's search leaves it,
/// an empty line's match ends at the start of the next, which is the one
/// whose end is then looked for.
fn counted_end(t: &noel_text::Text, from: usize, side: char, n: usize) -> usize {
    let mut at = from;
    let mut pos = next_line(t, from);
    for _ in 0..n {
        loop {
            match t.char_at(pos) {
                Some(c) if c == side || c == ' ' || c == '\n' => break,
                Some(_) => pos = next_line(t, pos),
                None => return no_newline_end(t, from),
            }
        }
        at = pos + 1;
        pos = next_line(t, pos);
    }
    no_newline_end(t, at)
}

/// The start of the line after `pos`'s, or of the one after that if it is
/// a "\ No newline" line (`(line-beginning-position (if (looking-at
/// ".*\n\\\\") 3 2))`).
fn no_newline_end(t: &noel_text::Text, pos: usize) -> usize {
    let next = next_line(t, pos);
    if t.eol(pos) < t.len() && t.char_at(next) == Some('\\') {
        next_line(t, next)
    } else {
        next
    }
}

/// The end of a hunk with no old count, from its first line: the first
/// line that doesn't start with `-`, `+`, `#`, a space or `\`, and isn't
/// empty, or that starts a file's header (`--- ` and `+++ ` lines, or
/// `*** ` and `--- ` lines, then a hunk header); then before the empty
/// lines before it, and in a git diff, before a `-- ` line before them.
fn scanned_end(t: &noel_text::Text, body: usize) -> usize {
    let line = |pos: usize| t.slice_string(pos..t.eol(pos));
    let mut pos = body;
    while pos < t.len() {
        match t.char_at(pos) {
            Some('-' | '+' | '#' | ' ' | '\\' | '\n') if !file_header_at(t, pos) => {
                pos = next_line(t, pos)
            }
            _ => break,
        }
    }
    let mut end = pos.min(t.len());
    // While the character before the one before is a newline.
    while let Some(c) = t.char_before(end)
        && t.char_before(end - c.len_utf8()) == Some('\n')
    {
        end -= c.len_utf8();
    }
    if end > 0 {
        let prev = t.bol(t.prev_char_pos(end));
        let git = || (0..t.line_count()).any(|l| line(t.line_start(l)).starts_with("diff --git"));
        if line(prev) == "-- " && git() {
            return prev;
        }
    }
    end
}

/// Whether a file's header starts at `pos` (`diff-file-header-re`): `--- `
/// and `+++ ` lines, or `*** ` and `--- ` lines, then a hunk header; or
/// another line of two characters or more that can't be in a hunk, then
/// a hunk header.
fn file_header_at(t: &noel_text::Text, pos: usize) -> bool {
    file_header(t, pos, t.len())
}

fn file_header(t: &Text, pos: usize, limit: usize) -> bool {
    let line = |p: usize| t.slice_string(p..t.eol(p).min(limit));
    if pos >= limit
        || matches!(
            t.char_at(pos),
            Some('+' | '!' | '<' | '>' | '@' | ' ' | '0'..='9' | '\n')
        )
    {
        return false;
    }
    if matches!(t.char_at(pos), Some('-' | '*'))
        && !(t.starts_with_at(pos, "--- ") || t.starts_with_at(pos, "*** "))
    {
        return false;
    }
    let mut hunk = next_line(t, pos);
    if hunk >= limit {
        return false;
    }
    match t.char_at(pos) {
        Some('-' | '*') => {
            let (a, b) = (line(pos), line(hunk));
            if !header_pair(&a, &b) {
                return false;
            }
            hunk = next_line(t, hunk);
        }
        _ if !header_single(&line(pos)) => return false,
        _ => {}
    }
    hunk < limit && unified_header_end(&line(hunk)).is_some()
}

fn header_pair(a: &str, b: &str) -> bool {
    a.len() > 4
        && b.len() > 4
        && ((a.starts_with("--- ") && b.starts_with("+++ "))
            || (a.starts_with("*** ") && b.starts_with("--- ")))
}

fn header_single(a: &str) -> bool {
    a.chars().nth(1).is_some()
        && !a.starts_with(['-', '+', '!', '<', '>', '@', '*', ' '])
        && !a.starts_with(|c: char| c.is_ascii_digit())
}

// Files in a patch. Navigation stops on headers, while diff-mode's
// defuns also take in the preceding git or Subversion metadata.
fn file_headers(t: &Text, from: usize, to: usize) -> impl DoubleEndedIterator<Item = usize> {
    (t.line_of(from)..=t.line_of(to))
        .map(|l| t.clip(t.line_start(l)))
        .filter(|&p| file_header(t, p, t.point_max()))
}

fn diff_file_next(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_file(ed, arg.count())
}

fn diff_file_prev(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_file(ed, arg.count().saturating_neg())
}

fn move_file(ed: &mut Editor, n: i64) -> CmdResult {
    if n == 0 {
        return Ok(());
    }
    let t = &ed.cur().text;
    let pt = ed.point();
    let skip = (n.unsigned_abs() - 1) as usize;
    let target = if n > 0 {
        let next = file_headers(t, pt, t.point_max())
            .filter(|&p| p > pt)
            .nth(skip);
        match next {
            Some(p) => p,
            None if pt == t.line_beginning(pt) && file_header(t, pt, t.point_max()) => {
                ed.set_point(t.point_max());
                return Ok(());
            }
            None => return Err(CmdError::user("No next file")),
        }
    } else {
        file_headers(t, t.point_min(), pt)
            .rev()
            .filter(|&p| p < pt)
            .nth(skip)
            .ok_or_else(|| CmdError::user("No previous file"))?
    };
    ed.set_point(target);
    if n > 0 {
        let end = file_end(&ed.cur().text, target);
        show_end(ed, end);
    }
    Ok(())
}

/// `diff-beginning-of-file-and-junk` accepts point anywhere in the
/// header, including its metadata. A damaged patch may have no header.
pub(super) fn file_start(t: &Text, pt: usize) -> Result<usize, CmdError> {
    let metadata = |p| file_metadata(&t.slice_string(p..t.line_limit(p)));
    let mut search = t.line_beginning(pt);
    while search < t.point_max() && metadata(search) {
        search = next_line(t, search).min(t.point_max());
    }
    let mut start = file_headers(t, t.point_min(), search)
        .next_back()
        .ok_or_else(|| CmdError::user("Can’t find the beginning of the file"))?;
    while start > t.point_min() {
        let before = t.line_beginning(start - 1);
        if !metadata(before) {
            break;
        }
        start = before;
    }
    Ok(start)
}

/// After the first hunk or file marker, a line that cannot be part of
/// the diff, or a fresh file header, starts the next section.
fn file_end(t: &Text, from: usize) -> usize {
    let mut p = if from == t.line_beginning(from) {
        from
    } else {
        next_line(t, from)
    };
    let first = p;
    let mut body = false;
    while p < t.point_max() {
        let c = t.char_at(p);
        let marker = matches!(
            c,
            Some('-' | '+' | '#' | '!' | '<' | '>' | '0'..='9' | '@' | '*' | ' ' | '\\')
        );
        if body && (!marker || (matches!(c, Some('-' | '*')) && file_header(t, p, t.point_max()))) {
            // On a blank line the non-marker is the newline itself.
            return if c == Some('\n') { p + 1 } else { p };
        }
        body |= marker;
        p = next_line(t, p);
    }
    if !body && first < t.point_max() {
        first + usize::from(t.char_at(first) == Some('\n'))
    } else {
        t.line_beginning(t.point_max())
    }
}

pub(super) fn file_ends(t: &Text, mut p: usize, count: u64) -> usize {
    for _ in 0..count {
        let end = file_end(t, p);
        if end == p {
            break;
        }
        p = end;
    }
    p
}

/// `end-of-defun` looks up the current file before moving to its end.
/// If already between files, move from point instead.
pub(super) fn defun_end(t: &Text, pt: usize, n: i64) -> Result<usize, CmdError> {
    let start = file_start(t, pt)?;
    let end = file_end(t, start);
    Ok(if n < 0 {
        if end < pt && n == -1 { end } else { start }
    } else if end > pt {
        file_ends(t, end, n.max(1) as u64 - 1)
    } else {
        file_ends(t, pt, n.max(1) as u64)
    })
}

pub(super) fn mark_file(ed: &mut Editor, n: i64) -> CmdResult {
    let pt = ed.point();
    ed.push_mark(pt, false, false);
    let t = &ed.cur().text;
    let mut start = file_start(t, pt)?;
    let mut end = file_end(t, start);
    // At the first defun, mark-defun looks up the beginning again
    // from the end it found, which may already be the next header.
    if start == t.point_min() || (n > 0 && end <= pt) {
        end = defun_end(t, pt, 1)?;
        start = file_start(t, end)?;
    }
    if n > 0 {
        end = file_ends(t, start, n as u64);
    }
    // As with other defuns, include empty lines just above the header.
    while start > t.point_min() {
        let prev = t.line_beginning(start - 1);
        if !t.slice_string(prev..start).trim().is_empty() {
            break;
        }
        start = prev;
    }
    ed.push_mark(end, false, true);
    ed.set_point(start);
    Ok(())
}

/// `diff-sanity-check-hunk` for the unified hunk whose header starts at
/// `start`: an error if its lines aren't what its header counts, but for
/// a line that lost its leading space (whitespace loss) or a line broken
/// in two (word-wrap damage), which it offers to mend. An empty line
/// counts as context while both sides have lines left; a file's header
/// right after the hunk gets an empty line before it. Point is where it
/// checks while it asks, and back where it was after.
fn sanity_check_hunk(ed: &mut Editor, start: usize) -> CmdResult {
    let pt = ed.point();
    let saved = ed
        .cur_mut()
        .text
        .add_marker(pt, noel_text::Insertion::StayBefore);
    let result = check_hunk(ed, start);
    let b = ed.cur_mut();
    let pt = b.text.marker_pos(saved);
    b.text.remove_marker(saved);
    b.text.set_point(pt);
    result
}

fn check_hunk(ed: &mut Editor, start: usize) -> CmdResult {
    let header = {
        let t = &ed.cur().text;
        t.slice_string(start..t.eol(start))
    };
    let count = |r: &str| {
        r.split_once(',')
            .map_or(Some(1), |(_, n)| n.parse::<i64>().ok())
    };
    let counts = header.strip_prefix("@@ -").and_then(|rest| {
        let (old, rest) = rest.split_once(" +")?;
        Some((count(old)?, count(rest.split_once(" @@")?.0)?))
    });
    let Some((mut before, mut after)) = counts else {
        return Err(CmdError::user(
            "Unrecognized unified diff hunk header format",
        ));
    };
    let mut pos = next_line(&ed.cur().text, start);
    loop {
        let t = &ed.cur().text;
        let line = t.slice_string(pos..t.eol(pos));
        let go_on = match t.char_at(pos) {
            Some(' ') => {
                before -= 1;
                after -= 1;
                true
            }
            Some('-') => {
                let separator = line.trim_end_matches(' ').len() >= 2
                    && line.trim_end_matches(' ').bytes().all(|b| b == b'-')
                    && line.len() - line.trim_end_matches(' ').len() <= 1;
                if separator && before == 0 && after == 0 {
                    false
                } else if before == 0 && after == 0 && file_header_at(t, pos) {
                    fix_diff(ed, pos..pos, "\n")?;
                    false
                } else {
                    before -= 1;
                    true
                }
            }
            Some('+') => {
                after -= 1;
                true
            }
            c => {
                let eolp = line.is_empty();
                if c == Some('\n') && before > 0 && after > 0 {
                    before -= 1;
                    after -= 1;
                    true
                } else if line.starts_with("\\ ") {
                    // `\ No newline at end of file`.
                    true
                } else if before == 0 && after == 0 {
                    false
                } else if before < 0 || after < 0 {
                    return Err(CmdError::user(if before == 0 || after == 0 {
                        "End of hunk ambiguously marked"
                    } else {
                        "Hunk seriously messed up"
                    }));
                } else {
                    let what = if eolp {
                        "whitespace loss"
                    } else {
                        "word-wrap damage"
                    };
                    ed.set_point(pos);
                    if !ed.y_or_n_p(&format!("Try to auto-fix {what}?"))? {
                        return Err(CmdError::user("Abort!"));
                    }
                    fix_diff(ed, pos..pos, " ")?;
                    if eolp {
                        // From the line before, to come back to this one.
                        pos = ed.cur().text.bol(pos.saturating_sub(1));
                    } else {
                        // Joined to the line before, after a space.
                        fix_diff(ed, pos - 1..pos, "")?;
                    }
                    true
                }
            }
        };
        if !go_on {
            return Ok(());
        }
        pos = next_line(&ed.cur().text, pos);
    }
}

/// Changes the diff's text even if it is read-only, as the hunk checks
/// do (`inhibit-read-only`).
fn fix_diff(ed: &mut Editor, range: std::ops::Range<usize>, s: &str) -> CmdResult {
    let b = ed.current;
    let ro = ed.buf(b).text.is_read_only();
    ed.buf_mut(b).text.set_read_only(false);
    let r = ed.replace(range, s);
    ed.buf_mut(b).text.set_read_only(ro);
    r
}

/// The hunk `diff-goto-source` is about (`diff-beginning-of-hunk`, trying
/// harder): the one whose header point is on; the next one if point is in
/// a file's header; or else the one before point, or the first.
fn hunk_at(t: &noel_text::Text, pt: usize) -> Option<usize> {
    let headers: Vec<usize> = hunk_headers(t).into_iter().map(|(s, _)| s).collect();
    let bol = t.bol(pt);
    let next = headers.iter().copied().find(|&s| s > bol);
    if headers.contains(&bol) {
        Some(bol)
    } else if in_file_header(t, bol) {
        next
    } else {
        headers.iter().rev().copied().find(|&s| s < bol).or(next)
    }
}

/// Metadata which travels with a file's header (`diff-file-junk-re`).
fn file_metadata(text: &str) -> bool {
    const JUNK: [&str; 10] = [
        "Index: ",
        "Prereq: ",
        "====================",
        "diff ",
        "index ",
        "deleted file mode",
        "new file mode",
        "new mode",
        "old mode",
        "=== modified file",
    ];
    JUNK.iter().any(|j| {
        text.get(..j.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(j))
    })
}

/// Whether the line at `bol` is in a file's header (`diff--at-diff-header-p`):
/// a file header ends within two lines of it, starting no earlier than the
/// line before; or it is a line like `diff`, `index` or `Index:` that comes
/// before one.
fn in_file_header(t: &noel_text::Text, bol: usize) -> bool {
    let line_of = |l: usize| {
        let s = t.line_start(l);
        if s >= t.len() && l > 0 {
            return None;
        }
        Some(t.slice_string(s..t.eol(s)))
    };
    let cur = t.line_of(bol);
    let text = line_of(cur).unwrap_or_default();
    if file_metadata(&text) {
        return true;
    }
    // A file header (`diff-file-header-re`): `--- ` and `+++ ` lines, or
    // `*** ` and `--- ` lines, or else another line of two characters or
    // more that can't be in a hunk, then a hunk header; searched for from
    // the line before, ending within three lines of it.
    let base = cur.saturating_sub(1);
    let header_at = |l: usize| line_of(l).is_some_and(|s| unified_header_end(&s).is_some());
    (base..=base + 2).any(|s| {
        let (Some(a), b) = (line_of(s), line_of(s + 1).unwrap_or_default()) else {
            return false;
        };
        (header_pair(&a, &b) && s + 2 <= base + 3 && header_at(s + 2))
            || (header_single(&a) && header_at(s + 1))
    })
}

// ----------------------------------------------------------------
// The source of a hunk (`diff-goto-source`).

/// `diff-goto-source` (`RET`, `o`, `C-c C-c`): goes to the text the hunk
/// at point changes, in the new file, or the old one with a prefix
/// argument, found nearest the hunk's line as it is on the side of point
/// (the new side unless point is on a removed line), or else on the
/// other; on a removed line, the new side if both are there. Only unified
/// hunks are understood.
pub fn diff_goto_source(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let other = !arg.is_none();
    let t = &ed.cur().text;
    let pt = ed.point();
    let start =
        hunk_at(t, pt).ok_or_else(|| CmdError::user("Can't find the beginning of the hunk"))?;
    let offset = pt.saturating_sub(start);
    let line = t.slice_string(t.bol(pt)..t.eol(pt));
    // On a removed line, the old side first.
    let reverse = !line.starts_with(['-', '<']);
    // Checked, and perhaps mended, before its text is taken.
    sanity_check_hunk(ed, start)?;
    let t = &ed.cur().text;
    let hunk = t.slice_string(start..hunk_end(t, start));
    let src = hunk_text(&hunk, reverse, offset);
    let dst = hunk_text(&hunk, !reverse, offset);
    let (old_line, new_line) =
        hunk_lines(&hunk).ok_or_else(|| CmdError::user("Can't find the hunk header"))?;
    let target = if other { old_line } else { new_line };
    let file = find_file_name(ed, start, other)?;
    let fb = crate::files::find_file_noselect(ed, &file)?;
    let ft = &ed.buf(fb).text;
    // `forward-line` from the start, which stops at the end.
    let n = target.saturating_sub(1);
    let orig = if n < ft.line_count() {
        ft.line_start(n)
    } else {
        ft.len()
    };
    // The text as it is, on one side and then the other, and then ignoring
    // whitespace.
    let (maybe_src, maybe_dst) = (find_text(ft, &src.0, orig), find_text(ft, &dst.0, orig));
    let found = match (maybe_src, maybe_dst) {
        (Some(_), Some(d)) if !reverse => Some((d, &dst)),
        (Some(s), _) => Some((s, &src)),
        (None, d) => d.map(|d| (d, &dst)),
    };
    let found = found
        .or_else(|| find_approx_text(ft, &src.0, orig).map(|r| (r, &src)))
        .or_else(|| find_approx_text(ft, &dst.0, orig).map(|r| (r, &dst)));
    let (from, (text, off)) = match found {
        Some((r, side)) => (r.start, side),
        None => (orig, &src),
    };
    // The offset in the hunk's text counts characters.
    let chars = text[..*off].chars().count();
    let pos = ft.chars_from(from).nth(chars).map_or(ft.len(), |(p, _)| p);
    let w = crate::commands::windows::pop_to_buffer_other_window(ed, fb);
    ed.select_window(w);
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
    let mut i = 0;
    while let Some(&(start, l)) = lines.get(i) {
        i += 1;
        let first = l.chars().next();
        let within = at.is_none() && offset >= start && offset < start + l.len();
        if first == Some('\n') {
            // Emacs deletes an empty line's newline as a prefix, and then
            // goes past the next line, joined to it, leaving it as it is.
            if within {
                at = Some(out.len());
            }
            if let Some(&(next, l)) = lines.get(i) {
                if at.is_none() && offset >= next && offset < next + l.len() {
                    at = Some(out.len() + offset - next);
                }
                out.push_str(l);
                i += 1;
            }
            last = first;
            continue;
        }
        if first == Some(kill) || first == Some('\\') {
            // A "\ No newline at end of file" line also takes the newline
            // before it, on the side it is about.
            let next = lines.get(i).and_then(|(_, l)| l.chars().next());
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

/// The nearest occurrence of `text` to `orig`, after or before it, case
/// mattering (`diff-find-text`).
fn find_text(t: &noel_text::Text, text: &str, orig: usize) -> Option<std::ops::Range<usize>> {
    let re = noel_text::Regex::literal(text, false, false);
    nearest(t, &re, text, orig)
}

/// The nearest occurrence of `text` to `orig` ignoring whitespace, as
/// whole lines (`diff-find-approx-text`): its words, ignoring case, with
/// spaces, tabs and newlines between them, before them from the start of
/// a line, and after them to the end of one. None if the regexp is too
/// big.
fn find_approx_text(
    t: &noel_text::Text,
    text: &str,
    orig: usize,
) -> Option<std::ops::Range<usize>> {
    let words: Vec<String> = text
        .split([' ', '\x0c', '\t', '\n', '\r', '\x0b'])
        .filter(|w| !w.is_empty())
        .map(crate::isearch::regexp_quote)
        .collect();
    let pattern = format!("^[ \t\n]*{}[ \t\n]*\n", words.join("[ \t\n]+"));
    let re = noel_text::Regex::new(&pattern, true).ok()?;
    nearest(t, &re, text, orig)
}

/// The match of `re` nearest `orig`: the first after it, or the last
/// before `orig` plus the length of `text`, whichever starts nearer.
fn nearest(
    t: &noel_text::Text,
    re: &noel_text::Regex,
    text: &str,
    orig: usize,
) -> Option<std::ops::Range<usize>> {
    let forward = t.search_forward(re, orig, t.len()).map(|m| m.range());
    // `(+ orig (length text))` counts characters.
    let back_from = t
        .chars_from(orig)
        .nth(text.chars().count())
        .map_or(t.len(), |(p, _)| p);
    let back = t.search_backward(re, back_from, 0).map(|m| m.range());
    // Distances in characters, the one back perhaps negative.
    let at = |p: usize| t.char_index(p) as i64;
    match (forward, back) {
        (Some(f), Some(b)) if at(f.start) - at(orig) > at(orig) - at(b.start) => Some(b),
        (Some(f), _) => Some(f),
        (None, b) => b,
    }
}

/// The files given for hunks, by the names the hunks have, and the
/// directory they were given in, for which they hold.
#[derive(Clone, Debug, Default)]
pub struct RememberedFiles {
    dir: PathBuf,
    files: Vec<(Vec<String>, PathBuf)>,
}

/// `to` with the change from `ancestor` to `from` made in it, or None
/// (`diff-merge-strings`): for `b/foo`, `b/bar` and `/a/c/foo`,
/// `/a/c/bar`. The part of `ancestor` that `from` changes, between the
/// shortest prefix and then the longest middle they can share, is
/// replaced in `to` where it is last.
fn merge_strings(ancestor: &str, from: &str, to: &str) -> Option<String> {
    let bounds: Vec<usize> = ancestor
        .char_indices()
        .map(|(i, _)| i)
        .chain([ancestor.len()])
        .collect();
    for (k, &a) in bounds.iter().enumerate() {
        for &m in bounds[k..].iter().rev() {
            let (prefix, middle, suffix) = (&ancestor[..a], &ancestor[a..m], &ancestor[m..]);
            if from.len() < prefix.len() + suffix.len()
                || !from.starts_with(prefix)
                || !from[prefix.len()..].ends_with(suffix)
            {
                continue;
            }
            let changed = &from[prefix.len()..from.len() - suffix.len()];
            let Some(at) = to.rfind(middle) else {
                continue;
            };
            return Some(format!(
                "{}{changed}{}",
                &to[..at],
                &to[at + middle.len()..]
            ));
        }
    }
    None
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
    // The file's header, and the `diff` line from where it, or the hunk,
    // is.
    let mut from = first;
    let mut header = Vec::new();
    for l in (1..first).rev() {
        if let Some(new) = line(l).strip_prefix("+++ ")
            && let Some(prev) = line(l - 1).strip_prefix("--- ").map(str::to_string)
        {
            let (o, n) = (name(&prev), name(new));
            header.extend(if old { [o, n] } else { [n, o] });
            from = l - 1;
            break;
        }
    }
    // `Index:`, back from the header to the hunk before it.
    if !old {
        let index = (0..from)
            .rev()
            .map(line)
            .take_while(|l| unified_header_end(l).is_none())
            .find_map(|l| l.strip_prefix("Index: ").map(str::to_string));
        names.extend(index);
    }
    names.extend(header);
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
    // What was given for these names, or else for others, the change in
    // the name made in what was given then, if that is a file.
    let b = ed.current;
    if ed.buf(b).diff_files.dir != dir {
        ed.buf_mut(b).diff_files = RememberedFiles {
            dir: dir.clone(),
            files: Vec::new(),
        };
    }
    let remembered = &ed.buf(b).diff_files.files;
    if let Some((_, f)) = remembered.iter().find(|(n, _)| *n == names) {
        return Ok(f.clone());
    }
    for (n, f) in remembered {
        let merged = n
            .first()
            .zip(names.first())
            .and_then(|(a, from)| merge_strings(a, from, &f.to_string_lossy()))
            .map(|m| dir.join(m));
        if let Some(m) = merged
            && m.exists()
        {
            return Ok(m);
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
    let file = ed.read_file_name(&prompt, parent, Some(guess), true, initial.as_deref())?;
    // Latest first, as Emacs pushes them.
    ed.buf_mut(b)
        .diff_files
        .files
        .insert(0, (names, file.clone()));
    Ok(file)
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
    show_end(ed, end);
    Ok(())
}

fn show_end(ed: &mut Editor, end: usize) {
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
