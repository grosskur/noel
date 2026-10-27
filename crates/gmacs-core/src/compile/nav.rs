//! Moving through a compilation's messages (design §18): `next-error`,
//! `previous-error`, `first-error`, `compile-goto-error`, and the motion
//! commands of `*compilation*`, as Emacs 30.1 has them on a terminal.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::buffer::BufferId;
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::settings::s;
use crate::window::WindowId;

/// How important a message is (`compilation-message`'s type).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

/// A message found in a compilation buffer.
#[derive(Clone, Debug)]
pub struct CompileMsg {
    /// The message's line in the compilation buffer, without its newline.
    pub span: Range<usize>,
    pub severity: Severity,
    pub file: String,
    /// The directory `file` is relative to.
    pub dir: PathBuf,
    /// 1-based.
    pub line: Option<usize>,
    /// 0-based, in characters.
    pub col: Option<usize>,
    pub end_line: Option<usize>,
    pub end_col: Option<usize>,
}

/// What a line of output says, if it is a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    pub severity: Severity,
    pub file: String,
    pub line: Option<usize>,
    pub col: Option<usize>,
    pub end_line: Option<usize>,
    pub end_col: Option<usize>,
    /// Faces over byte ranges of the line.
    pub faces: Vec<(Range<usize>, &'static str)>,
}

/// Recognizes `FILE:LINE:COL: ` and `FILE:LINE: ` messages.
pub fn parse_line(line: &str) -> Option<Parsed> {
    let trimmed = line.trim_start();
    let lead = line.len() - trimmed.len();
    let colon = trimmed.find(':')?;
    let file = &trimmed[..colon];
    if file.is_empty() || file.contains(' ') {
        return None;
    }
    let rest = &trimmed[colon + 1..];
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || rest.as_bytes().get(digits) != Some(&b':') {
        return None;
    }
    let line_no: usize = rest[..digits].parse().ok()?;
    let after = &rest[digits + 1..];
    let cdigits = after.bytes().take_while(u8::is_ascii_digit).count();
    let col = (cdigits > 0 && after.as_bytes().get(cdigits) == Some(&b':'))
        .then(|| after[..cdigits].parse::<usize>().ok())
        .flatten();
    let tail = if col.is_some() {
        &after[cdigits + 1..]
    } else {
        after
    };
    let severity = if tail.trim_start().starts_with("warning") {
        Severity::Warning
    } else if tail.trim_start().starts_with("note") {
        Severity::Info
    } else {
        Severity::Error
    };
    let face = match severity {
        Severity::Error => "compilation-error",
        Severity::Warning => "compilation-warning",
        Severity::Info => "compilation-info",
    };
    let fstart = lead;
    let lstart = fstart + colon + 1;
    let mut faces = vec![
        (fstart..fstart + colon, face),
        (lstart..lstart + digits, "compilation-line-number"),
    ];
    if col.is_some() {
        let cstart = lstart + digits + 1;
        faces.push((cstart..cstart + cdigits, "compilation-column-number"));
    }
    Some(Parsed {
        severity,
        file: file.to_string(),
        line: Some(line_no),
        col: col.map(|c| c.saturating_sub(1)),
        end_line: None,
        end_col: None,
        faces,
    })
}

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "next-error",
            next_error,
            CmdFlags::NONE,
            "&optional ARG RESET",
            "Visit the next compilation message and the source it is about.\nThe messages are those of the most recent compilation.  A prefix\nargument moves that many messages; \\[universal-argument] alone starts\nagain at the first."
        ),
        cmd!(
            "previous-error",
            previous_error,
            CmdFlags::NONE,
            "&optional N",
            "Visit the previous compilation message and the source it is about."
        ),
        cmd!(
            "first-error",
            first_error,
            CmdFlags::NONE,
            "&optional N",
            "Visit the first compilation message, or with an argument N, the Nth."
        ),
        cmd!(
            "compile-goto-error",
            compile_goto_error,
            CmdFlags::NONE,
            "&optional EVENT",
            "Visit the source of the message on this line of a compilation buffer."
        ),
        cmd!(
            "next-error-no-select",
            next_error_no_select,
            CmdFlags::NONE,
            "&optional N",
            "Show the source of the next message in another window, staying in\nthe compilation buffer."
        ),
        cmd!(
            "previous-error-no-select",
            previous_error_no_select,
            CmdFlags::NONE,
            "&optional N",
            "Show the source of the previous message in another window, staying\nin the compilation buffer."
        ),
        cmd!(
            "compilation-next-error",
            compilation_next_error,
            CmdFlags::NONE,
            "N &optional DIFFERENT-FILE PT",
            "Move point to the next message in the compilation buffer, without\nvisiting its source."
        ),
        cmd!(
            "compilation-previous-error",
            compilation_previous_error,
            CmdFlags::NONE,
            "N",
            "Move point to the previous message in the compilation buffer,\nwithout visiting its source."
        ),
        cmd!(
            "compilation-display-error",
            compilation_display_error,
            CmdFlags::NONE,
            "",
            "Show the source of the message at point in another window."
        ),
    ]
}

/// `next-error-highlight`: how long a visited line stays highlighted.
const HIGHLIGHT: Duration = Duration::from_millis(500);

/// A source line `next-error` highlights in `next-error` face, until the
/// next command or the deadline.
#[derive(Clone, Debug)]
pub struct Highlight {
    pub buffer: BufferId,
    pub range: Range<usize>,
    pub until: Instant,
}

/// What the motion is relative to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum From {
    /// The last message visited, or the start.
    Current,
    /// The start: `first-error`, `C-u M-g n`.
    Start,
    /// The message on point's line.
    Point,
}

/// `next-error-find-buffer`: the buffer the last `next-error` used, the
/// current one if it is a compilation buffer, one in a window, or any.
fn find_buffer(ed: &Editor) -> Result<BufferId, CmdError> {
    let has = |b: BufferId| ed.buffers.get(b).is_some_and(|b| b.compilation.is_some());
    if let Some(b) = ed.next_error_last_buffer.filter(|&b| has(b)) {
        return Ok(b);
    }
    if has(ed.current) {
        return Ok(ed.current);
    }
    let visible = ed.tree.leaves().into_iter().map(|w| ed.win(w).buffer);
    if let Some(b) = visible.into_iter().find(|&b| has(b)) {
        return Ok(b);
    }
    ed.buffer_list
        .iter()
        .copied()
        .find(|&b| has(b))
        .ok_or_else(|| CmdError::user("No buffers contain error message locations"))
}

/// The index of the message `n` messages from `from` in buffer `b`,
/// skipping those below `compilation-skip-threshold`, or the error Emacs
/// signals at either end.
fn step(ed: &Editor, b: BufferId, from: From, n: i64) -> Result<usize, CmdError> {
    let c = ed.buf(b).compilation.as_ref().unwrap();
    let threshold = match ed.get_in::<s::CompilationSkipThreshold>(b) {
        0 => Severity::Info,
        1 => Severity::Warning,
        _ => Severity::Error,
    };
    let counts = |i: &usize| c.messages[*i].severity >= threshold;
    let pt = ed.buf(b).text.point();
    let at_point = || {
        let t = &ed.buf(b).text;
        let line = t.bol(pt)..t.eol(pt);
        c.messages
            .iter()
            .position(|m| m.span.start < line.end.max(line.start + 1) && m.span.end >= line.start)
    };
    let here = match from {
        From::Start => None,
        From::Current => c.current,
        From::Point => {
            if n == 0 {
                return at_point().ok_or_else(|| CmdError::user("No error here"));
            }
            at_point().or(c.current)
        }
    };
    if n == 0 {
        return here.ok_or_else(|| CmdError::user("No error here"));
    }
    if n > 0 {
        let start = here.map_or(0, |i| i + 1);
        let found = (start..c.messages.len()).filter(counts).nth(n as usize - 1);
        found.ok_or_else(|| {
            CmdError::user(if ed.procs.for_buffer(b).is_some() {
                "No more errors yet"
            } else {
                "Past last error"
            })
        })
    } else {
        let end = here.unwrap_or(0);
        (0..end)
            .rev()
            .filter(counts)
            .nth((-n) as usize - 1)
            .ok_or_else(|| CmdError::user("Moved back before first error"))
    }
}

/// Visits message `n` steps away in the next-error buffer and says where
/// the locus came from, as `next-error` does with `next-error-verbose`.
fn next_error_n(ed: &mut Editor, n: i64, from: From, word: &str) -> CmdResult {
    let b = find_buffer(ed)?;
    let i = step(ed, b, from, n)?;
    goto_locus(ed, b, i, true)?;
    ed.next_error_last_buffer = Some(b);
    let name = ed.buf(b).name.clone();
    ed.message(format!("{word} locus from {name}"));
    Ok(())
}

pub fn next_error(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if arg.is_raw() {
        return next_error_n(ed, 1, From::Start, "First");
    }
    let n = arg.count();
    let word = match n {
        0 => "Current",
        n if n < 0 => "Previous",
        _ => "Next",
    };
    next_error_n(ed, n, From::Current, word)
}

pub fn previous_error(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = -arg.count();
    let word = if n > 0 {
        "Next"
    } else if n == 0 {
        "Current"
    } else {
        "Previous"
    };
    next_error_n(ed, n, From::Current, word)
}

pub fn first_error(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    next_error_n(ed, arg.count().max(1), From::Start, "First")
}

pub fn compile_goto_error(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    if ed.cur().compilation.is_none() {
        return Err(CmdError::user("Not in a compilation buffer"));
    }
    let i = step(ed, b, From::Point, 0)?;
    goto_locus(ed, b, i, true)?;
    ed.next_error_last_buffer = Some(b);
    let name = ed.buf(b).name.clone();
    ed.message(format!("Current locus from {name}"));
    Ok(())
}

/// Runs `next-error` but keeps the selected window, showing the source
/// in another window.
fn no_select(ed: &mut Editor, n: i64) -> CmdResult {
    let sel = ed.selected;
    let b = find_buffer(ed)?;
    let i = step(ed, b, From::Current, n)?;
    goto_locus(ed, b, i, false)?;
    ed.next_error_last_buffer = Some(b);
    let name = ed.buf(b).name.clone();
    ed.select_window(sel);
    let word = if n < 0 { "Previous" } else { "Next" };
    ed.message(format!("{word} locus from {name}"));
    Ok(())
}

pub fn next_error_no_select(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    no_select(ed, arg.count())
}

pub fn previous_error_no_select(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    no_select(ed, -arg.count())
}

/// Moves point in the compilation buffer by `n` messages.
fn move_in_buffer(ed: &mut Editor, n: i64) -> CmdResult {
    let b = ed.current;
    if ed.cur().compilation.is_none() {
        return Err(CmdError::user("Not in a compilation buffer"));
    }
    let i = step(ed, b, From::Point, n)?;
    let start = ed.cur().compilation.as_ref().unwrap().messages[i]
        .span
        .start;
    ed.set_point(start);
    Ok(())
}

pub fn compilation_next_error(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_in_buffer(ed, arg.count())
}

pub fn compilation_previous_error(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_in_buffer(ed, -arg.count())
}

pub fn compilation_display_error(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let sel = ed.selected;
    let b = ed.current;
    if ed.cur().compilation.is_none() {
        return Err(CmdError::user("Not in a compilation buffer"));
    }
    let i = step(ed, b, From::Point, 0)?;
    goto_locus(ed, b, i, false)?;
    ed.select_window(sel);
    Ok(())
}

/// `compilation-goto-locus`: shows message `i` of compilation buffer `b`
/// at the top of its window with the `=>` arrow, and its source with the
/// line highlighted. From the compilation window, or with `select` off,
/// the source goes to another window; otherwise it replaces the selected
/// window's buffer.
fn goto_locus(ed: &mut Editor, b: BufferId, i: usize, select: bool) -> CmdResult {
    let msg = ed.buf(b).compilation.as_ref().unwrap().messages[i].clone();
    let from_compilation = ed.win(ed.selected).buffer == b;
    let w = if from_compilation {
        ed.selected
    } else {
        crate::commands::windows::display_buffer(ed, b).0
    };
    // On a terminal there is no fringe: the message's line goes to the
    // top of the window, with the arrow over its first columns.
    ed.set_window_start(w, msg.span.start);
    ed.set_window_point(w, msg.span.start);
    if w == ed.selected {
        ed.buf_mut(b).text.set_point(msg.span.start);
    }
    {
        let c = ed.buf_mut(b).compilation.as_mut().unwrap();
        c.current = Some(i);
        c.arrow = Some(msg.span.start);
    }
    let path = find_file(ed, &msg)?;
    let fb = crate::files::find_file_noselect(ed, &path)?;
    if from_compilation || w == ed.selected || !select {
        let other = crate::commands::windows::pop_to_buffer_other_window(ed, fb);
        ed.select_window(other);
    } else {
        crate::commands::buffers::switch_to_buffer_in_selected(ed, fb);
    }
    let pos = locus_position(ed, fb, msg.line, msg.col);
    ed.set_point(pos);
    let end = match msg.end_line.or(msg.end_col.map(|_| msg.line.unwrap_or(1))) {
        Some(l) => {
            let e = locus_position(ed, fb, Some(l), msg.end_col);
            ed.push_mark(e, true, false);
            Some(e)
        }
        None => {
            ed.deactivate_mark_now();
            None
        }
    };
    let t = &ed.buf(fb).text;
    let hl_end = end.filter(|&e| e > pos).unwrap_or_else(|| t.eol(pos));
    ed.next_error_highlight = Some(Highlight {
        buffer: fb,
        range: pos..hl_end,
        until: Instant::now() + HIGHLIGHT,
    });
    ed.needs_redisplay = true;
    Ok(())
}

/// Where a message's line and column are in buffer `b`: the column, or
/// without one, the line's first non-blank character.
fn locus_position(ed: &Editor, b: BufferId, line: Option<usize>, col: Option<usize>) -> usize {
    let t = &ed.buf(b).text;
    let Some(line) = line else {
        return 0;
    };
    let line = line.max(1) - 1;
    let bol = if line < t.line_count() {
        t.line_start(line)
    } else {
        t.len()
    };
    match col {
        Some(c) => {
            let tw = ed.get_in::<s::TabWidth>(b).max(1) as usize;
            crate::display::layout::move_to_column(t, bol, c, tw).0
        }
        None => crate::commands::motion::skip_whitespace(t, bol, t.eol(bol)),
    }
}

/// `compilation-find-file`: the message's file, relative to the directory
/// it was reported in. If it doesn't exist, ask where it is.
fn find_file(ed: &mut Editor, msg: &CompileMsg) -> Result<PathBuf, CmdError> {
    let path = msg.dir.join(&msg.file);
    if path.exists() {
        return Ok(path);
    }
    let name = Path::new(&msg.file)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let answer = ed.read_file_name(
        &format!("Find this error in (default {name}): "),
        Some(msg.dir.clone()),
        Some(path),
        true,
        None,
    )?;
    Ok(if answer.is_dir() {
        answer.join(&name)
    } else {
        answer
    })
}

/// Records the messages on the lines of compilation buffer `b` that ended
/// since the last call: their places, faces and counts.
pub fn parse_new_lines(ed: &mut Editor, b: BufferId) {
    let buf = ed.buf_mut(b);
    let Some(c) = buf.compilation.as_mut() else {
        return;
    };
    let t = &buf.text;
    let end = t.len();
    let mut pos = c.parsed;
    while pos < end {
        let eol = t.eol(pos);
        if eol >= end {
            break;
        }
        let line = t.slice_string(pos..eol);
        if let Some(p) = parse_line(&line) {
            c.counts[match p.severity {
                Severity::Error => 0,
                Severity::Warning => 1,
                Severity::Info => 2,
            }] += 1;
            for (r, face) in &p.faces {
                buf.props.push((pos + r.start, pos + r.end, face));
            }
            c.messages.push(CompileMsg {
                span: pos..eol,
                severity: p.severity,
                file: p.file,
                dir: c.dir.clone(),
                line: p.line,
                col: p.col,
                end_line: p.end_line,
                end_col: p.end_col,
            });
        }
        pos = eol + 1;
    }
    c.parsed = pos;
}

/// The `next-error` highlight in window `w`.
pub fn highlight_faces(ed: &Editor, w: WindowId) -> Vec<(Range<usize>, &'static str)> {
    match &ed.next_error_highlight {
        Some(h) if ed.win(w).buffer == h.buffer && Instant::now() < h.until => {
            vec![(h.range.clone(), "next-error")]
        }
        _ => Vec::new(),
    }
}
