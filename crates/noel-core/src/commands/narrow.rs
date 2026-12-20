//! Buffer restrictions and page commands. Point and the mark remain in
//! absolute buffer coordinates while the accessible part changes.

use std::ops::Range;

use noel_text::{Regex, Text};

use crate::cmd;
use crate::command::{CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::transform::count_lines;
use crate::editor::Editor;
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    let ss = CmdFlags::SHIFT_SELECT;
    vec![
        cmd!(
            "narrow-to-region",
            narrow_to_region,
            n,
            "START END",
            "Limit editing and display to the text between point and mark.\nText outside the region stays in the buffer.\nMovement and searches stop at the edges of the visible text.\nSaving still writes the entire buffer, including hidden text.\nUse \\[widen] to make the entire buffer visible again."
        ),
        cmd!(
            "widen",
            widen,
            n,
            "",
            "Restore access to the entire buffer."
        ),
        cmd!(
            "narrow-to-defun",
            narrow_to_defun,
            n,
            "&optional INCLUDE-COMMENTS",
            "Make text outside current defun invisible.\nInclude preceding comments if `narrow-to-defun-include-comments' is set."
        ),
        cmd!(
            "narrow-to-page",
            narrow_to_page,
            n,
            "&optional ARG",
            "Limit editing and display to this page.\nWith ARG, move that many pages first."
        ),
        cmd!(
            "mark-page",
            mark_page,
            n,
            "&optional ARG",
            "Put point at the start and mark at the end of the current page.\nWith ARG, move that many pages first."
        ),
        cmd!(
            "forward-page",
            forward_page,
            ss,
            "&optional COUNT",
            "Move forward to the next page delimiter.  With COUNT, repeat."
        ),
        cmd!(
            "backward-page",
            backward_page,
            ss,
            "&optional COUNT",
            "Move backward to the previous page delimiter.  With COUNT, repeat."
        ),
        cmd!(
            "what-line",
            what_line,
            n,
            "",
            "Report the current line number, counting from the beginning of the buffer."
        ),
        cmd!(
            "count-lines-page",
            count_lines_page,
            n,
            "",
            "Report the number of lines on the current page, before and after point."
        ),
    ]
}

fn narrow_to_region(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let r = ed.region_or_error()?;
    ed.cur_mut().text.narrow(r);
    Ok(())
}

fn widen(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    ed.cur_mut().text.widen();
    Ok(())
}

fn narrow_to_defun(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    ed.cur_mut().text.widen();
    let pt = ed.point();
    let include_comments = ed.get::<s::NarrowToDefunIncludeComments>();
    let st = ed.structure();
    let t = st.text;
    // Look inside a definition even when point is on its first
    // character. Its start disambiguates nested definitions that end
    // on the same line. Intervening empty lines belong to the previous
    // definition, and other gaps select the next one.
    let probe = if pt == t.eol(pt) {
        pt
    } else {
        t.next_char_pos(pt)
    };
    let mut start = st.defun_line(probe, 1);
    let mut end = st.end_of_next_defun(start);
    let blank_gap = || {
        t.bol(end) == end
            && t.char_at(pt) == Some('\n')
            && t.chars_from(end)
                .take_while(|&(pos, _)| pos < pt)
                .all(|(_, c)| c == '\n')
    };
    let origin = if end <= pt && !blank_gap() {
        end = st.end_of_next_defun(pt);
        start = st.defun_line(end, 1);
        end
    } else {
        probe
    };
    if include_comments {
        start = st.beginning_of_defun_comments(origin, 1);
    }
    ed.cur_mut().text.narrow(start.min(end)..end.max(start));
    Ok(())
}

/// A page starts immediately after a delimiter. The end of the next
/// delimiter is where forward-page stops and mark-page leaves the mark.
/// Counting and narrowing instead stop just before that delimiter.
struct Pages<'a> {
    text: &'a Text,
    delimiter: Regex,
}

impl<'a> Pages<'a> {
    fn new(ed: &'a Editor) -> Result<Self, crate::command::CmdError> {
        let pattern = ed.get::<s::PageDelimiter>();
        let delimiter = Regex::new(&pattern, ed.get::<s::CaseFoldSearch>())
            .map_err(|e| super::replace::invalid_regexp(&e))?;
        Ok(Self {
            text: &ed.cur().text,
            delimiter,
        })
    }

    fn previous(&self, mut pos: usize) -> usize {
        let t = self.text;
        while let Some(m) = t.search_backward(&self.delimiter, pos, t.point_min()) {
            if t.line_beginning(m.start()) == m.start() {
                return m.end();
            }
            if m.start() <= t.point_min() {
                break;
            }
            pos = t.prev_char_pos(m.start());
        }
        t.point_min()
    }

    fn next(&self, mut pos: usize) -> Range<usize> {
        let t = self.text;
        while let Some(m) = t.search_forward(&self.delimiter, pos, t.point_max()) {
            if m.end() > pos && t.line_beginning(m.start()) == m.start() {
                return m.range();
            }
            if m.start() == t.point_max() {
                break;
            }
            pos = t.next_char_pos(m.start());
        }
        t.point_max()..t.point_max()
    }

    fn move_by(&self, mut p: usize, n: i64) -> usize {
        for _ in 0..n.unsigned_abs() {
            let q = if n > 0 {
                self.next(p).end
            } else if p > self.text.point_min() {
                self.previous(self.text.prev_char_pos(p))
            } else {
                break;
            };
            if p == q {
                break;
            }
            p = q;
        }
        p
    }

    fn bounds(&self, arg: PrefixArg) -> (usize, Range<usize>) {
        let t = self.text;
        let n = if arg.is_none() { 0 } else { arg.count() };
        let p = self.move_by(t.point(), n);
        let mut start = self.previous(p);
        if n < 0 && start > t.point_min() {
            start = self.previous(t.prev_char_pos(start));
        }
        (start, self.next(start))
    }
}

fn forward_page(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let p = Pages::new(ed)?.move_by(ed.point(), arg.count());
    ed.set_point(p);
    Ok(())
}

fn backward_page(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let p = Pages::new(ed)?.move_by(ed.point(), -arg.count());
    ed.set_point(p);
    Ok(())
}

fn mark_page(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let (start, end) = Pages::new(ed)?.bounds(arg);
    ed.set_point(start);
    ed.push_mark(end.end, true, true);
    Ok(())
}

fn narrow_to_page(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    // Page selection starts from the full buffer, so repeated
    // narrowing with a prefix can visit successive pages.
    ed.cur_mut().text.widen();
    let (mut start, end) = Pages::new(ed)?.bounds(arg);
    let t = &mut ed.cur_mut().text;
    if start > t.point_min() && start < end.start && t.char_at(start) == Some('\n') {
        start += 1;
    }
    t.narrow(start..end.start);
    Ok(())
}

fn what_line(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let t = &ed.cur().text;
    let line = t.line_of(t.point()) + 1;
    if t.point_min() == 0 {
        ed.message(format!("Line {line}"));
    } else {
        let relative = line - t.line_of(t.point_min());
        ed.message(format!("line {line} (narrowed line {relative})"));
    }
    Ok(())
}

fn count_lines_page(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let (start, end) = Pages::new(ed)?.bounds(PrefixArg::None);
    let t = &ed.cur().text;
    let n = count_lines(t, start, end.start);
    let before = count_lines(t, start, t.point());
    let after = count_lines(t, t.point(), end.start);
    let plural = if n == 1 { "" } else { "s" };
    ed.message(format!("Page has {n} line{plural} ({before} + {after})"));
    Ok(())
}
