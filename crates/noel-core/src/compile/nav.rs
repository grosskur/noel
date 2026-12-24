//! Moving through a compilation's messages (design §18): `next-error`,
//! `previous-error`, `first-error`, `compile-goto-error`, and the motion
//! commands of `*compilation*`, as the oracle Emacs has them on a terminal.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::buffer::BufferId;
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::settings::s;
use crate::window::WindowId;

pub use crate::compile::patterns::Severity;

/// A message found in a compilation buffer.
#[derive(Clone, Debug)]
pub struct CompileMsg {
    /// The message's line in the compilation buffer, without its newline.
    pub span: Range<usize>,
    /// Where on the line the message starts (`compilation-message`), as
    /// `compilation-next-error` moves to it.
    pub pos: usize,
    /// Where the text with the `compilation-message` property ends.
    pub end: usize,
    pub severity: Severity,
    /// The rule that matched, by Emacs's name.
    pub rule: &'static str,
    /// The file as written, if the message names one.
    pub file: Option<String>,
    /// Where to look for a relative `file`: `make`'s directories, the
    /// innermost first, then the compilation's.
    pub dirs: Vec<PathBuf>,
    /// The numbers as written: 1-based lines and columns, the end column
    /// inclusive.
    pub line: Option<usize>,
    pub col: Option<usize>,
    pub end_line: Option<usize>,
    pub end_col: Option<usize>,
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
            "next-error-this-buffer-no-select",
            next_error_this_buffer_no_select,
            CmdFlags::NONE,
            "&optional N",
            "Move point to the next error in the current buffer and show its source\nin another window, staying here."
        ),
        cmd!(
            "previous-error-this-buffer-no-select",
            previous_error_this_buffer_no_select,
            CmdFlags::NONE,
            "&optional N",
            "Move point to the previous error in the current buffer and show its\nsource in another window, staying here."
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
            "compilation-next-file",
            compilation_next_file,
            CmdFlags::NONE,
            "N",
            "Move point to the next error for a different file than the current one.\nPrefix arg N says how many files to move forwards (or backwards, if negative)."
        ),
        cmd!(
            "compilation-previous-file",
            compilation_previous_file,
            CmdFlags::NONE,
            "N",
            "Move point to the previous error for a different file than the current one.\nPrefix arg N says how many files to move backwards (or forwards, if negative)."
        ),
        cmd!(
            "next-error-follow-minor-mode",
            next_error_follow_minor_mode,
            CmdFlags::NONE,
            "&optional ARG",
            "Minor mode for compilation and diff modes.\nWhen turned on, cursor motion in the compilation or diff buffer causes\nautomatic display of the corresponding source code location."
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
pub const HIGHLIGHT: Duration = Duration::from_millis(500);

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
    let has = |b: BufferId| {
        ed.buffers.get(b).is_some_and(|x| {
            x.compilation.is_some() || x.lsp_listing.is_some() || x.occur.is_some()
        }) || crate::lsp::flymake::next_error_here(ed, b)
    };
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
    step_by(ed, b, from, n, false)
}

/// [`step`], counting with `different_file` only a message for a file
/// other than the one before it, the first after the message on point's
/// line (`compilation-loop`).
fn step_by(
    ed: &Editor,
    b: BufferId,
    from: From,
    n: i64,
    different_file: bool,
) -> Result<usize, CmdError> {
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
    if n == 0 {
        let here = match from {
            From::Start => None,
            From::Current => c.current,
            From::Point => at_point(),
        };
        return here.ok_or_else(|| CmdError::user("No error here"));
    }
    // The message whose text point is in (`(get-text-property pt
    // 'compilation-message)`), which a motion from point is from.
    let on = || c.messages.iter().position(|m| m.pos <= pt && pt < m.end);
    // Where to look forward from and back from: after or before the
    // message the motion is from, or off one, after or before point.
    let (forward_from, back_to) = match from {
        From::Start => (0, 0),
        From::Current => c.current.map_or((0, 0), |i| (i + 1, i)),
        From::Point => match on() {
            Some(i) => (i + 1, i),
            None => (
                c.messages
                    .iter()
                    .position(|m| m.pos > pt)
                    .unwrap_or(c.messages.len()),
                c.messages.iter().filter(|m| m.end <= pt).count(),
            ),
        },
    };
    // The file of the message before, as a file and directory.
    let file = |i: usize| {
        let m = &c.messages[i];
        Some((m.file.clone(), m.dirs.first().cloned()))
    };
    let mut last = on().and_then(file);
    let mut new_file = |i: &usize| {
        if !different_file {
            return true;
        }
        let f = file(*i);
        let same = f == last;
        last = f;
        !same
    };
    if n > 0 {
        let found = (forward_from..c.messages.len())
            .filter(counts)
            .filter(&mut new_file)
            .nth(n as usize - 1);
        found.ok_or_else(|| {
            CmdError::user(if ed.procs.for_buffer(b).is_some() {
                "No more errors yet"
            } else {
                "Past last error"
            })
        })
    } else {
        (0..back_to)
            .rev()
            .filter(counts)
            .filter(&mut new_file)
            .nth((-n) as usize - 1)
            .ok_or_else(|| CmdError::user("Moved back before first error"))
    }
}

fn visit_listing(ed: &mut Editor, b: BufferId, n: i64, reset: bool) -> CmdResult {
    if ed.buf(b).occur.is_some() {
        crate::commands::occur::next_error(ed, b, n, reset)
    } else {
        crate::lsp::next_error(ed, b, n, reset, true)
    }
}

/// Visits message `n` steps away in the next-error buffer and says where
/// the locus came from, as `next-error` does with `next-error-verbose`.
fn next_error_n(ed: &mut Editor, n: i64, from: From, word: &str) -> CmdResult {
    let b = find_buffer(ed)?;
    if ed.buf(b).compilation.is_none() {
        visit_listing(ed, b, n, from == From::Start)?;
        ed.next_error_last_buffer = Some(b);
        let name = ed.buf(b).name.clone();
        ed.message(format!("{word} locus from {name}"));
        return Ok(());
    }
    if from == From::Start {
        // Reset even when the count takes us outside the list. The next
        // M-g n then starts at the first message.
        ed.buf_mut(b).compilation.as_mut().unwrap().current = None;
    }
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
    next_error_n(ed, arg.count(), From::Start, "First")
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
    if ed.buf(b).compilation.is_none() {
        // flymake's and xref's `next-error-function`s pop to the source,
        // selecting it, and `save-selected-window` comes back without
        // recording: the source's buffer ends up first in the list.
        visit_listing(ed, b, n, false)?;
        ed.next_error_last_buffer = Some(b);
        let name = ed.buf(b).name.clone();
        ed.select_window_norecord(sel);
        let word = if n < 0 { "Previous" } else { "Next" };
        ed.message(format!("{word} locus from {name}"));
        return Ok(());
    }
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

/// `next-error-this-buffer-no-select`: the current buffer becomes the
/// `next-error` buffer (`next-error-select-buffer`), then
/// `next-error-no-select`.
pub fn next_error_this_buffer_no_select(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.next_error_last_buffer = Some(ed.current);
    no_select(ed, arg.count())
}

pub fn previous_error_this_buffer_no_select(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.next_error_last_buffer = Some(ed.current);
    no_select(ed, -arg.count())
}

/// Moves point in the compilation buffer by `n` messages, or with
/// `different_file` by `n` files.
fn move_in_buffer(ed: &mut Editor, n: i64, different_file: bool) -> CmdResult {
    let b = ed.current;
    if ed.cur().compilation.is_none() {
        return Err(CmdError::user("Not in a compilation buffer"));
    }
    let i = step_by(ed, b, From::Point, n, different_file)?;
    let start = ed.cur().compilation.as_ref().unwrap().messages[i].pos;
    ed.set_point(start);
    Ok(())
}

pub fn compilation_next_error(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_in_buffer(ed, arg.count(), false)
}

pub fn compilation_previous_error(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_in_buffer(ed, -arg.count(), false)
}

/// `compilation-next-file` (`M-}`).
pub fn compilation_next_file(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_in_buffer(ed, arg.count(), true)
}

/// `compilation-previous-file` (`M-{`): to the last message of the file
/// before.
pub fn compilation_previous_file(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_in_buffer(ed, -arg.count(), true)
}

/// `next-error-follow-minor-mode` (`C-c C-f`): toggles, or with a prefix
/// argument turns on if positive, the buffer's following of the message
/// or hunk point is on.
pub fn next_error_follow_minor_mode(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let b = ed.cur_mut();
    let on = match arg {
        PrefixArg::None => !b.next_error_follow,
        _ => arg.count() > 0,
    };
    b.next_error_follow = on;
    let state = if on { "enabled" } else { "disabled" };
    ed.message(format!(
        "Next-Error-Follow minor mode {state} in current buffer"
    ));
    ed.needs_redisplay = true;
    Ok(())
}

/// `next-error-follow-mode-post-command-hook`: after a command leaves
/// point on another line of a buffer following, `next-error-no-select 0`
/// there, any error ignored. In a compilation buffer the message's source
/// shows in another window. In a diff, as `diff-next-error` has it in
/// the oracle Emacs under `next-error-no-select`, the diff goes to another
/// window, and from there the hunk's source to the window that was
/// selected, which stays so.
pub fn follow(ed: &mut Editor) {
    let b = ed.current;
    let buf = ed.buf(b);
    if !buf.next_error_follow {
        return;
    }
    let line = buf.text.line_of(buf.point());
    if buf.next_error_follow_line == Some(line) {
        return;
    }
    ed.buf_mut(b).next_error_follow_line = Some(line);
    let name = ed.buf(b).name.clone();
    let shown = if ed.buf(b).compilation.is_some() {
        let sel = ed.selected;
        let shown = step(ed, b, From::Point, 0).and_then(|i| goto_locus(ed, b, i, false));
        if ed.windows.contains_key(sel) {
            ed.select_window(sel);
        }
        shown.is_ok()
    } else if ed.buf(b).mode == crate::buffer::Mode::Lang(noel_syntax::Lang::Diff) {
        let sel = ed.selected;
        let w = crate::commands::windows::pop_to_buffer_other_window(ed, b);
        ed.select_window(w);
        let shown = crate::commands::diff::diff_goto_source(ed, PrefixArg::None).is_ok();
        if ed.windows.contains_key(sel) {
            ed.select_window(sel);
        }
        shown
    } else {
        false
    };
    if shown {
        ed.next_error_last_buffer = Some(b);
        ed.message(format!("Current locus from {name}"));
    }
}

pub fn compilation_display_error(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let sel = ed.selected;
    let result = compile_goto_error(ed, arg);
    // C-o visits just like RET but restores the selected window, leaving
    // the source first in the buffer list.
    if ed.windows.contains_key(sel) {
        ed.select_window_norecord(sel);
    }
    result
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
    ed.set_window_point(w, msg.pos);
    if w == ed.selected {
        ed.buf_mut(b).text.set_point(msg.pos);
    }
    {
        let c = ed.buf_mut(b).compilation.as_mut().unwrap();
        c.current = Some(i);
        c.arrow = Some(msg.span.start);
    }
    let path = find_file(ed, b, &msg)?;
    let fb = crate::files::find_file_noselect(ed, &path)?;
    if from_compilation || w == ed.selected || !select {
        let other = crate::commands::windows::pop_to_buffer_other_window(ed, fb);
        ed.select_window(other);
    } else {
        crate::commands::buffers::switch_to_buffer_in_selected(ed, fb);
    }
    let pos = locus_position(ed, fb, msg.line, msg.col, false);
    ed.set_point(pos);
    let end = match msg
        .end_line
        .or(msg.end_col.and(Some(msg.line.unwrap_or(1))))
    {
        Some(l) => {
            let e = locus_position(ed, fb, Some(l), msg.end_col, true);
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

/// Where line `line` and column `col` (as a message writes them) are in
/// buffer `b`: a column counts screen columns with a tab stop every 8
/// (`compilation-error-screen-columns`), except in Go buffers, where
/// go-mode makes it count characters; without one, the line's first
/// non-blank character. `end` is for an end column, which is inclusive.
fn locus_position(
    ed: &Editor,
    b: BufferId,
    line: Option<usize>,
    col: Option<usize>,
    end: bool,
) -> usize {
    let t = &ed.buf(b).text;
    let line = line.unwrap_or(1).max(1) - 1;
    let bol = if line < t.line_count() {
        t.line_start(line)
    } else {
        t.len()
    };
    let eol = t.eol(bol);
    let Some(col) = col else {
        return if end {
            eol
        } else {
            crate::commands::motion::skip_whitespace(t, bol, eol)
        };
    };
    // `compilation-first-column` is 1; an end column is past the last.
    let col = if end { col } else { col.saturating_sub(1) };
    if ed.buf(b).mode.lang() == Some(noel_syntax::Lang::Go) {
        t.chars_from(bol)
            .take_while(|&(p, _)| p < eol)
            .nth(col)
            .map_or(eol, |(p, _)| p)
    } else {
        crate::display::layout::move_to_column(t, bol, col, 8).0
    }
}

/// `compilation-find-file`: the message's file, in the first of its
/// directories that has it. A `go test` message's file is in its
/// package's directory, named on a later result line. Otherwise ask
/// where it is.
fn find_file(ed: &mut Editor, b: BufferId, msg: &CompileMsg) -> Result<PathBuf, CmdError> {
    let file = msg.file.clone().unwrap_or_else(|| "*unknown*".to_string());
    for d in &msg.dirs {
        let p = d.join(&file);
        if p.exists() {
            return Ok(p);
        }
    }
    if msg.rule == "go-test"
        && let Some(dir) = go_package_dir(ed, b, msg)
        && dir.join(&file).exists()
    {
        return Ok(dir.join(&file));
    }
    let dir = msg.dirs.first().cloned().unwrap_or_default();
    let name = Path::new(&file)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let answer = ed.read_file_name(
        &format!("Find this error in (default {name}): "),
        Some(dir.clone()),
        Some(dir.join(&file)),
        true,
        None,
    )?;
    Ok(if answer.is_dir() {
        answer.join(&name)
    } else {
        answer
    })
}

/// The directory of the package a `go test` message is about: the one on
/// the next result line, found through the `go.mod` above the
/// compilation's directory.
fn go_package_dir(ed: &Editor, b: BufferId, msg: &CompileMsg) -> Option<PathBuf> {
    let t = &ed.buf(b).text;
    let mut bol = msg.span.end + 1;
    let path = loop {
        if bol >= t.len() {
            return None;
        }
        let eol = t.eol(bol);
        let line = t.slice_string(bol..eol);
        if let Some(crate::compile::patterns::GoTestLine::Package { path, .. }) =
            crate::compile::patterns::go_test_line(&line)
        {
            break path.to_string();
        }
        bol = eol + 1;
    };
    let start = msg.dirs.last()?;
    let root = start.ancestors().find(|d| d.join("go.mod").exists())?;
    let gomod = std::fs::read_to_string(root.join("go.mod")).ok()?;
    let module = gomod
        .lines()
        .find_map(|l| l.trim().strip_prefix("module "))?
        .trim()
        .trim_matches('"');
    let rest = path.strip_prefix(module)?.trim_start_matches('/');
    Some(root.join(rest))
}

/// Reads the lines of compilation buffer `b` that ended since the last
/// call: their faces, their messages, and the counts.
pub fn parse_new_lines(ed: &mut Editor, b: BufferId) {
    let threshold = ed.get_in::<s::CompilationSkipThreshold>(b);
    let mut jump = None;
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
        let text = t.slice_string(pos..eol);
        let line = c.parser.line(&text);
        // A message over two lines, found on its second: the first gets
        // its faces again, and the message starts there.
        if let Some(rev) = line.revise {
            let mut start = pos;
            for _ in 0..rev.back {
                start = t.bol(start.saturating_sub(1));
            }
            let end = t.eol(start);
            while buf.props.last().is_some_and(|(r, _)| r.start >= start) {
                buf.props.pop();
            }
            for (r, faces) in rev.spans {
                buf.props
                    .push((start + r.start..start + r.end, faces.into_iter().collect()));
            }
            let m = rev.message;
            let rest = line
                .messages
                .iter()
                .find(|m| m.continues)
                .map_or(end, |m| pos + m.range.end);
            c.counts[2 - m.severity.level() as usize] += 1;
            if c.auto_jump && i64::from(m.severity.level()) >= threshold {
                c.auto_jump = false;
                jump = Some(start);
            }
            let mut dirs: Vec<PathBuf> = m.dir.iter().map(|d| c.dir.join(d)).collect();
            for d in c.parser.directories().iter().rev() {
                let d = c.dir.join(d);
                if !dirs.contains(&d) {
                    dirs.push(d);
                }
            }
            dirs.push(c.dir.clone());
            c.messages.push(CompileMsg {
                span: start..end,
                pos: start + m.range.start,
                end: rest,
                severity: m.severity,
                rule: m.rule,
                file: m.file,
                dirs,
                line: m.line,
                col: m.column,
                end_line: m.end_line,
                end_col: m.end_column,
            });
        }
        for (r, faces) in line.spans {
            buf.props
                .push((pos + r.start..pos + r.end, faces.into_iter().collect()));
        }
        for m in line.messages.into_iter().filter(|m| !m.continues) {
            c.counts[2 - m.severity.level() as usize] += 1;
            if c.auto_jump && i64::from(m.severity.level()) >= threshold {
                c.auto_jump = false;
                jump = Some(pos);
            }
            let mut dirs: Vec<PathBuf> = m.dir.iter().map(|d| c.dir.join(d)).collect();
            for d in c.parser.directories().iter().rev() {
                let d = c.dir.join(d);
                if !dirs.contains(&d) {
                    dirs.push(d);
                }
            }
            dirs.push(c.dir.clone());
            c.messages.push(CompileMsg {
                span: pos..eol,
                pos: pos + m.range.start,
                end: pos + m.range.end,
                severity: m.severity,
                rule: m.rule,
                file: m.file,
                dirs,
                line: m.line,
                col: m.column,
                end_line: m.end_line,
                end_col: m.end_column,
            });
        }
        pos = eol + 1;
    }
    c.parsed = pos;
    // `compilation-auto-jump`: point, and the window's, go to the message.
    if let Some(p) = jump {
        buf.text.set_point(p);
        if let Some(&w) = ed.windows_showing(b).first() {
            ed.set_window_point(w, p);
        }
    }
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
