//! Rectangles use display columns on *logical* lines. Edits are made
//! separately on each line to preserve markers outside the rectangle.

use std::ops::{Range, RangeInclusive};

use noel_text::Text;

use crate::buffer::{Buffer, BufferId};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::display::layout::{current_column, move_to_column};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, ReadOpts};
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    let c = CmdFlags::CHANGES;
    vec![
        cmd!(
            "rectangle-mark-mode",
            rectangle_mark_mode,
            CmdFlags::NONE,
            "&optional ARG",
            "Toggle rectangular selection. If the mark is inactive, set it at point."
        ),
        cmd!(
            "kill-rectangle",
            kill_rectangle,
            c,
            "START END",
            "Delete and save the rectangle between point and mark for yank-rectangle."
        ),
        cmd!(
            "copy-rectangle-as-kill",
            copy_rectangle_as_kill,
            CmdFlags::NONE,
            "START END",
            "Save the rectangle between point and mark for yank-rectangle."
        ),
        cmd!(
            "delete-rectangle",
            delete_rectangle,
            c,
            "START END &optional FILL",
            "Delete the rectangle between point and mark."
        ),
        cmd!(
            "yank-rectangle",
            yank_rectangle,
            c,
            "",
            "Insert the last killed rectangle with its upper left corner at point."
        ),
        cmd!(
            "open-rectangle",
            open_rectangle,
            c,
            "START END &optional FILL",
            "Insert a blank rectangle, moving the original text to the right."
        ),
        cmd!(
            "clear-rectangle",
            clear_rectangle,
            c,
            "START END &optional FILL",
            "Replace text inside the rectangle with spaces."
        ),
        cmd!(
            "string-rectangle",
            string_rectangle,
            c,
            "START END STRING &optional DELETE",
            "Replace each row of the rectangle with STRING."
        ),
        cmd!(
            "string-insert-rectangle",
            string_insert_rectangle,
            c,
            "START END STRING",
            "Insert STRING on each line at the rectangle's left edge."
        ),
        cmd!(
            "delete-whitespace-rectangle",
            delete_whitespace_rectangle,
            c,
            "START END &optional FILL",
            "Delete horizontal whitespace beginning at the rectangle's left edge."
        ),
        cmd!(
            "rectangle-number-lines",
            rectangle_number_lines,
            c,
            "START END START-AT &optional FORMAT",
            "Insert line numbers at the rectangle's left edge. With a prefix, ask for start and format."
        ),
    ]
}

pub(crate) struct Rectangle {
    lines: RangeInclusive<usize>,
    left: usize,
    right: usize,
    tw: usize,
}

impl Rectangle {
    pub(crate) fn new(buf: &Buffer, r: Range<usize>, tw: usize) -> Self {
        let t = &buf.text;
        let s = current_column(t, if t.point() == r.end { r.start } else { r.end }, tw);
        let e = buf
            .rectangle_column
            .unwrap_or_else(|| current_column(t, t.point(), tw));
        Self {
            lines: t.line_of(r.start)..=t.line_of(r.end),
            left: s.min(e),
            right: s.max(e),
            tw,
        }
    }

    fn region(ed: &Editor) -> Result<Self, CmdError> {
        Ok(Self::new(
            ed.cur(),
            ed.region_or_error()?,
            ed.get::<s::TabWidth>().max(1) as usize,
        ))
    }

    /// Screen columns selected on this row. Includes partial tabs and
    /// padding after the end of a short line.
    pub(crate) fn columns(&self, t: &Text, pos: usize, first: usize) -> Range<usize> {
        if !self.lines.contains(&t.line_of(pos)) {
            return 0..0;
        }
        self.left.saturating_sub(first)..self.right.saturating_sub(first)
    }

    fn each(
        &self,
        ed: &mut Editor,
        mut f: impl FnMut(&mut Editor, usize, usize) -> CmdResult,
    ) -> CmdResult {
        // A quoted newline in a replacement creates additional lines.
        let mut extra = 0;
        for (i, line) in self.lines.clone().enumerate() {
            if i % 256 == 0 {
                ed.check_quit()?;
            }
            let t = &ed.cur().text;
            let count = t.line_count();
            let start = t.clip(t.line_start(line + extra));
            f(ed, start, i)?;
            extra += ed.cur().text.line_count() - count;
        }
        Ok(())
    }
}

fn rectangle_mark_mode(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let active = ed.region_active();
    let enable = if arg.is_none() {
        !ed.cur().rectangle_mark
    } else {
        arg.count() > 0
    };
    if enable && !active {
        ed.push_mark(ed.point(), true, true);
        ed.message("Mark set (rectangle mode)");
    } else {
        let state = if enable { "enabled" } else { "disabled" };
        ed.message(format!("Rectangle-Mark mode {state} in current buffer"));
    }
    ed.cur_mut().rectangle_mark = enable;
    ed.cur_mut().rectangle_column = None;
    ed.needs_redisplay = true;
    Ok(())
}

/// Where to insert text at a column, including spaces to pad a short
/// line or to reach a column within a tab.
fn insertion(t: &Text, start: usize, col: usize, tw: usize) -> (usize, usize) {
    let (p, c) = move_to_column(t, start, col, tw);
    if c > col && t.char_before(p) == Some('\t') {
        (p - 1, col.saturating_sub(current_column(t, p - 1, tw)))
    } else {
        (p, col.saturating_sub(c))
    }
}

fn extract_rows(
    ed: &mut Editor,
    delete: bool,
    save: bool,
    fill: bool,
) -> Result<Vec<String>, CmdError> {
    let rect = Rectangle::region(ed)?;
    let mut rows = Vec::new();
    rect.each(ed, |ed, start, _| {
        let t = &ed.cur().text;
        let (s, a) = move_to_column(t, start, rect.left, rect.tw);
        let (e, b) = move_to_column(t, start, rect.right, rect.tw);
        let left = a > rect.left && t.char_before(s) == Some('\t');
        let right = b > rect.right && t.char_before(e) == Some('\t');
        if save {
            let mut row = " ".repeat(a.saturating_sub(rect.left).min(if delete {
                rect.right - rect.left
            } else {
                usize::MAX
            }));
            let end = if right && e > s { e - 1 } else { e };
            row.push_str(&t.slice_string(s..end));
            if e > s || a < rect.right {
                let col = if right {
                    current_column(t, end, rect.tw)
                } else {
                    b
                };
                row.push_str(&" ".repeat(rect.right.saturating_sub(col.max(rect.left))));
            }
            rows.push(row);
        }
        if delete {
            let first = s - usize::from(left);
            let prefix = if left || fill {
                insertion(t, start, rect.left, rect.tw).1
            } else {
                0
            };
            let suffix = if right { b - rect.right } else { 0 };
            if first < e {
                ed.delete_region(first..e)?;
            }
            if prefix + suffix > 0 {
                ed.insert_at(first, &" ".repeat(prefix + suffix))?;
            }
        }
        Ok(())
    })?;
    ed.deactivate_mark = true;
    Ok(rows)
}

pub(super) fn extract(ed: &mut Editor, delete: bool) -> Result<Vec<String>, CmdError> {
    extract_rows(ed, delete, true, false)
}

pub(super) fn copy_to_register(ed: &mut Editor, cut: bool) -> Result<Vec<String>, CmdError> {
    let rows = extract(ed, false)?;
    if cut {
        edit(ed, Rectangle::region(ed)?, Edit::Cut, false)?;
    }
    Ok(rows)
}

fn kill_rectangle(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    ed.killed_rectangle = extract(ed, true)?;
    Ok(())
}

fn copy_rectangle_as_kill(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    ed.killed_rectangle = extract(ed, false)?;
    Ok(())
}

pub(super) fn delete_rectangle(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    extract_rows(ed, true, false, !arg.is_none())?;
    Ok(())
}

/// Only these inserted spans, including padding and newlines, can be
/// removed by yank-pop. Text between them belongs to the user.
pub(crate) struct Yank {
    buffer: BufferId,
    tick: u64,
    // Restore a split tab when the next yank replaces this one.
    spans: Vec<(Range<usize>, &'static str)>,
    had_undo: bool,
    modified: bool,
}

impl Yank {
    pub(super) fn remove(mut self, ed: &mut Editor) -> CmdResult {
        if ed.current != self.buffer || ed.cur().text.tick() != self.tick {
            return Err(CmdError::user("Previous command was not a yank"));
        }
        if self
            .spans
            .iter()
            .any(|(r, _)| r.start < ed.point_min() || r.end > ed.text_len())
        {
            return Err(CmdError::user(
                "Changes to be undone are outside visible portion of buffer",
            ));
        }
        for (span, original) in self.spans.iter().rev() {
            ed.replace(span.clone(), original)?;
        }
        if !self.modified {
            ed.cur_mut().text.set_modified(false);
        }
        if !self.had_undo {
            if let Some((span, _)) = self.spans.first() {
                ed.set_point(span.start);
            }
            // A repeated yank-pop still has no text left to undo.
            self.spans.clear();
            self.tick = ed.cur().text.tick();
            ed.rectangle_yank = Some(self);
            return Err(CmdError::user("No further undo information"));
        }
        Ok(())
    }
}

pub(super) fn insert(ed: &mut Editor, rows: &[String]) -> Result<Yank, CmdError> {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let col = current_column(&ed.cur().text, ed.point(), tw);
    let had_undo = ed.cur().text.undo_entries().next().is_some();
    let modified = ed.cur().text.is_modified();
    let mut spans = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        if i % 256 == 0 {
            ed.check_quit()?;
        }
        if i != 0 {
            let end = ed.cur().text.line_limit(ed.point());
            if end == ed.text_len() {
                // Advancing through a zero-width rectangle at the
                // empty final line has no text or padding to insert.
                if row.is_empty() && col == 0 && ed.point() == end {
                    continue;
                }
                ed.insert_at(end, "\n")?;
                spans.push((end..end + 1, ""));
            }
            ed.set_point(end + 1);
        }
        let start = ed.cur().text.line_beginning(ed.point());
        let (pos, pad) = insertion(&ed.cur().text, start, col, tw);
        ed.set_point(pos);
        let mut trailing = 0;
        if pad != 0 {
            // Inside an existing tab, Emacs splits it and reindents
            // the remainder according to indent-tabs-mode.
            if !ed.get::<s::IndentTabsMode>() && ed.cur().text.char_at(pos) == Some('\t') {
                trailing = tw - col % tw;
                ed.replace(pos..pos + 1, &" ".repeat(trailing))?;
                ed.set_point(pos);
            }
            // Extending a short line uses the destination buffer's
            // tab stops, even when the last tab adds only one column.
            super::indent::indent_to(ed, col, 0)?;
        }
        ed.insert(row)?;
        spans.push((
            pos..ed.point() + trailing,
            if trailing == 0 { "" } else { "\t" },
        ));
    }
    Ok(Yank {
        buffer: ed.current,
        tick: ed.cur().text.tick(),
        spans,
        had_undo,
        modified,
    })
}

fn yank_rectangle(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    ed.push_mark(ed.point(), false, false);
    insert(ed, &ed.killed_rectangle.clone())?;
    Ok(())
}

enum Edit<'a> {
    Cut,
    Clear,
    Open,
    Whitespace,
    String(&'a str),
    Insert(&'a str),
    Number(i64, &'a str),
}

fn edit(ed: &mut Editor, rect: Rectangle, op: Edit<'_>, fill: bool) -> CmdResult {
    let mut first = None;
    let mut last = ed.point();
    rect.each(ed, |ed, start, i| {
        let t = &ed.cur().text;
        let (s, pad) = insertion(t, start, rect.left, rect.tw);
        let eol = t.line_limit(start);
        if s == eol && !fill {
            first.get_or_insert(s);
            return Ok(());
        }
        first.get_or_insert(s + pad);
        let mut end = s;
        let mut text = " ".repeat(pad);
        match op {
            Edit::Cut | Edit::Clear | Edit::String(_) => {
                let (e, col) = move_to_column(t, start, rect.right, rect.tw);
                end = if col > rect.right && t.char_before(e) == Some('\t') {
                    e - 1
                } else {
                    e
                };
                if let Edit::String(value) = op {
                    text.push_str(value);
                } else if matches!(op, Edit::Clear) {
                    let right = if fill {
                        rect.right
                    } else {
                        rect.right.min(col)
                    };
                    text.push_str(&" ".repeat(right.saturating_sub(rect.left)));
                }
            }
            Edit::Open => text.push_str(&" ".repeat(rect.right - rect.left)),
            Edit::Whitespace => {
                while end < eol && matches!(t.byte_at(end), Some(b' ' | b'\t')) {
                    end += 1;
                }
            }
            Edit::Insert(value) => text.push_str(value),
            Edit::Number(n, format) => {
                text.push_str(&format_number(format, n.saturating_add(i as i64))?)
            }
        }
        if end > s {
            ed.delete_region(s..end)?;
        }
        if !text.is_empty() {
            ed.insert_at(s, &text)?;
        }
        last = s + text.len();
        Ok(())
    })?;
    match op {
        Edit::Open => ed.set_point(first.unwrap_or(last)),
        Edit::String(_) => ed.set_point(last),
        _ => {}
    }
    Ok(())
}

fn open_rectangle(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    edit(ed, Rectangle::region(ed)?, Edit::Open, !arg.is_none())
}

fn clear_rectangle(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    edit(ed, Rectangle::region(ed)?, Edit::Clear, !arg.is_none())
}

fn delete_whitespace_rectangle(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    edit(ed, Rectangle::region(ed)?, Edit::Whitespace, !arg.is_none())
}

fn string_rectangle(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    ed.region_or_error()?;
    let value = ed.read_string("String rectangle: ", None, HistKind::Minibuffer)?;
    edit(ed, Rectangle::region(ed)?, Edit::String(&value), true)
}

fn string_insert_rectangle(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    ed.region_or_error()?;
    let value = ed.read_string("String insert rectangle: ", None, HistKind::Minibuffer)?;
    edit(ed, Rectangle::region(ed)?, Edit::Insert(&value), true)
}

fn rectangle_number_lines(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.region_or_error()?;
    let n: i64 = if arg.is_none() {
        1
    } else {
        ed.read_string(
            "Number to count from (default 1): ",
            Some("1"),
            HistKind::Minibuffer,
        )?
        .trim()
        .parse()
        .map_err(|_| CmdError::user("Please enter a number"))?
    };
    let rect = Rectangle::region(ed)?;
    let width = n
        .saturating_add((rect.lines.end() - rect.lines.start()) as i64)
        .to_string()
        .len();
    let initial = format!("%{width}d ");
    let format = if arg.is_none() {
        initial
    } else {
        ed.read_from_minibuffer(
            "Format string: ",
            ReadOpts {
                initial,
                ..ReadOpts::default()
            },
        )?
    };
    edit(ed, Rectangle::region(ed)?, Edit::Number(n, &format), true)
}

fn format_number(format: &str, n: i64) -> Result<String, CmdError> {
    let mut result = String::new();
    let mut it = format.chars().peekable();
    let mut used = false;
    while let Some(c) = it.next() {
        if c != '%' || it.next_if_eq(&'%').is_some() {
            result.push(c);
            continue;
        }
        if used {
            return Err(CmdError::user("Not enough arguments for format string"));
        }
        used = true;
        let mut width = 0;
        let zero = it.peek() == Some(&'0');
        while let Some(c) = it.next_if(char::is_ascii_digit) {
            width = width * 10 + (c as usize - '0' as usize);
            if width > 10000 {
                return Err(CmdError::user("Format width too large"));
            }
        }
        let value = match it.next() {
            Some('d' | 's') => n.to_string(),
            Some('o') => format!("{n:o}"),
            Some('x') => format!("{n:x}"),
            Some('X') => format!("{n:X}"),
            _ => return Err(CmdError::user("Invalid format operation")),
        };
        if zero {
            result.push_str(&"0".repeat(width.saturating_sub(value.len())));
        }
        result.push_str(&format!(
            "{value:>width$}",
            width = if zero { 0 } else { width }
        ));
    }
    Ok(result)
}
