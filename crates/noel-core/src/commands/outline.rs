//! Outline folding in Markdown, as markdown-ts-mode has it with
//! `outline-minor-mode` and `outline-minor-mode-cycle` on (outline.el):
//! `TAB` on a heading cycles what its subtree shows (`outline-cycle`),
//! and `S-TAB` on one what the whole buffer shows (`outline-cycle-buffer`).
//! Off a heading, `TAB` does nothing, as markdown-ts-mode's own binding
//! of it doesn't, and `S-TAB` is undefined.
//!
//! The headings are markdown-ts-mode's tree-sitter outline's: each section
//! that starts with an ATX heading, at a depth that counts the sections it
//! is in. Hidden text is a fold, as outline.el's overlays with `invisible
//! outline` are: a range of the text kept by markers, shown as `...`
//! (design §13.3). After each command, point inside a fold moves to its
//! start or end, whichever way the command moved it, as Emacs's command
//! loop moves it out of invisible text.

use std::ops::Range;

use noel_text::{Insertion, MarkerId, Text};

use crate::buffer::{Buffer, BufferId};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::key::{Key, KeyCode, Mods};

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "markdown-ts-outline-cycle",
            markdown_ts_outline_cycle,
            n,
            "",
            "Cycle visibility of the heading at point.\nOn a heading, call `outline-cycle'.  Otherwise do nothing."
        ),
        cmd!(
            "outline-cycle",
            outline_cycle,
            n,
            "&optional EVENT",
            "Cycle visibility state of the current heading line's body.\n\nThis cycles the visibility of the current heading line's subheadings\nand body between `hide all', `headings only' and `show all'.\n\n`Hide all' means hide all the subheadings and their bodies.\n`Headings only' means show the subheadings, but not their bodies.\n`Show all' means show all the subheadings and their bodies."
        ),
        cmd!(
            "outline-next-heading",
            outline_next_heading,
            n,
            "",
            "Move to the next (possibly invisible) heading line."
        ),
        cmd!(
            "outline-previous-heading",
            outline_previous_heading,
            n,
            "",
            "Move to the previous (possibly invisible) heading line."
        ),
        cmd!(
            "outline-up-heading",
            outline_up_heading,
            n,
            "ARG &optional INVISIBLE-OK",
            "Move to the visible heading line of which the present line is a subheading.\nWith argument, move up ARG levels.\nIf INVISIBLE-OK is non-nil, also consider invisible lines."
        ),
        cmd!(
            "outline-forward-same-level",
            outline_forward_same_level,
            n,
            "ARG",
            "Move forward to the ARG'th subheading at same level as this one.\nStop at the first and last subheadings of a superior heading."
        ),
        cmd!(
            "outline-backward-same-level",
            outline_backward_same_level,
            n,
            "ARG",
            "Move backward to the ARG'th subheading at same level as this one.\nStop at the first and last subheadings of a superior heading."
        ),
        cmd!(
            "outline-cycle-buffer",
            outline_cycle_buffer,
            n,
            "&optional LEVEL",
            "Cycle visibility state of the body lines of the whole buffer.\n\nThis cycles the visibility of all the subheadings and bodies of all\nthe heading lines in the buffer.  It cycles them between `hide all',\n`headings only' and `show all'.\n\nWith a prefix argument, show headings up to that LEVEL."
        ),
    ]
}

/// A stretch of hidden text: an outline overlay's extent. Text inserted
/// at its start goes before it, so typing at the end of a folded heading
/// types into the heading (outline.el's `front-advance`).
#[derive(Clone, Copy, Debug)]
pub struct Fold {
    pub start: MarkerId,
    pub end: MarkerId,
}

/// What `outline-cycle-buffer` showed last (`outline--cycle-buffer-state`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CycleBuffer {
    #[default]
    ShowAll,
    TopLevel,
    AllHeadings,
}

/// The folds of `buf`, as ranges, sorted. A fold whose text is gone is
/// left out, as an overlay with `evaporate` is deleted.
fn ranges(buf: &Buffer) -> Vec<Range<usize>> {
    let t = &buf.text;
    let mut v: Vec<Range<usize>> = buf
        .folds
        .iter()
        .map(|f| t.marker_pos(f.start)..t.marker_pos(f.end))
        .filter(|r| r.start < r.end)
        .collect();
    v.sort_by_key(|r| (r.start, r.end));
    v
}

/// The hidden stretches of `buf`, sorted, with those that touch or overlap
/// merged, each of which shows as one ellipsis.
pub fn hidden(buf: &Buffer) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for r in ranges(buf) {
        match out.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

/// What `buf` shows in place of hidden Markdown markup, but none in a
/// fold, which hides it all.
pub fn displays(buf: &Buffer) -> crate::buffer::MarkupDisplays {
    let Some(d) = buf.markup_displays() else {
        return std::sync::Arc::from([]);
    };
    if buf.folds.is_empty() {
        return d;
    }
    let folds = hidden(buf);
    d.iter()
        .filter(|(r, _)| !folds.iter().any(|f| f.start < r.end && r.start < f.end))
        .cloned()
        .collect()
}

/// The hidden stretches that make one visible line of several: folds,
/// and hidden markup over a newline.
pub fn line_joins(buf: &Buffer) -> Vec<Range<usize>> {
    let mut v = hidden(buf);
    let t = &buf.text;
    v.extend(
        displays(buf)
            .iter()
            .filter(|(r, _)| t.slice_string(r.clone()).contains('\n'))
            .map(|(r, _)| r.clone()),
    );
    v.sort_by_key(|r| r.start);
    v
}

/// Whether the character at `pos` is hidden (`outline-invisible-p`).
fn invisible_p(buf: &Buffer, pos: usize) -> bool {
    ranges(buf).iter().any(|r| r.start <= pos && pos < r.end)
}

fn new_fold(t: &mut Text, r: Range<usize>) -> Fold {
    Fold {
        start: t.add_overlay_marker(r.start, Insertion::Advance),
        end: t.add_overlay_marker(r.end, Insertion::StayBefore),
    }
}

/// Drops the folds whose text is gone (`evaporate`).
pub fn evaporate(buf: &mut Buffer) {
    let t = &mut buf.text;
    buf.folds.retain(|f| {
        let empty = t.marker_pos(f.start) >= t.marker_pos(f.end);
        if empty {
            t.remove_marker(f.start);
            t.remove_marker(f.end);
        }
        !empty
    });
}

/// Removes every fold, as when the buffer's text is replaced.
pub fn clear(buf: &mut Buffer) {
    for f in std::mem::take(&mut buf.folds) {
        buf.text.remove_marker(f.start);
        buf.text.remove_marker(f.end);
    }
    buf.outline_cycle_buffer = CycleBuffer::ShowAll;
}

/// `outline-flag-region`: shows `from..to`, trimming or splitting the
/// folds over it as `remove-overlays` does, then hides it if `hide`.
fn flag_region(buf: &mut Buffer, from: usize, to: usize, hide: bool) {
    let old = std::mem::take(&mut buf.folds);
    let t = &mut buf.text;
    let mut keep = Vec::with_capacity(old.len() + 2);
    for f in old {
        let (s, e) = (t.marker_pos(f.start), t.marker_pos(f.end));
        if s >= e || from >= to || s >= to || e <= from {
            if s < e {
                keep.push(f);
            } else {
                t.remove_marker(f.start);
                t.remove_marker(f.end);
            }
            continue;
        }
        t.remove_marker(f.start);
        t.remove_marker(f.end);
        if s < from {
            keep.push(new_fold(t, s..from));
        }
        if e > to {
            keep.push(new_fold(t, to..e));
        }
    }
    if hide && from < to {
        keep.push(new_fold(t, from..to));
    }
    buf.folds = keep;
}

/// The outline of a Markdown buffer: its headings' line starts and levels.
pub struct Outline {
    heads: Vec<(usize, usize)>,
}

impl Outline {
    pub fn of(ed: &mut Editor, b: BufferId) -> Option<Outline> {
        if ed.buf(b).mode.lang() != Some(noel_syntax::Lang::Markdown) {
            return None;
        }
        ed.update_syntax();
        let buf = ed.buf(b);
        let tree = buf.syntax.as_ref()?.tree_for(&buf.text)?;
        let mut heads: Vec<(usize, usize)> = noel_syntax::markdown::outline_headings(tree)
            .into_iter()
            .map(|(p, l)| (buf.text.bol(p), l))
            .collect();
        heads.sort();
        heads.dedup_by_key(|h| h.0);
        Some(Outline { heads })
    }

    /// The level of the heading at `pos`'s line start (`outline-level`),
    /// which treesit's outline takes as 1 off a heading.
    fn level_at(&self, buf: &Buffer, pos: usize) -> usize {
        self.level(buf.text.bol(pos)).unwrap_or(1)
    }

    /// `outline-previous-heading`: the heading before `pos`, or that of
    /// `pos`'s line if `pos` is past its start; the buffer's start if none.
    fn previous_heading(&self, buf: &Buffer, pos: usize) -> usize {
        let bol = buf.text.bol(pos);
        let limit = if pos == bol { pos } else { bol + 1 };
        self.heads
            .iter()
            .rev()
            .map(|h| h.0)
            .find(|&h| h < limit)
            .unwrap_or(0)
    }

    /// `outline-next-visible-heading` by `n` lines (backward if negative):
    /// the heading reached, or the buffer's end or start.
    fn next_visible_heading(&self, buf: &Buffer, pos: usize, n: i64) -> (usize, bool) {
        let t = &buf.text;
        let mut pos = if n < 0 { t.bol(pos) } else { t.eol(pos) };
        let mut found = false;
        for _ in 0..n.unsigned_abs() {
            loop {
                let next = if n < 0 {
                    self.heads.iter().rev().map(|h| h.0).find(|&h| h < pos)
                } else {
                    self.heads.iter().map(|h| h.0).find(|&h| h > pos)
                };
                found = next.is_some();
                pos = next.unwrap_or(if n < 0 { 0 } else { buf.len() });
                if !found || !invisible_p(buf, pos) {
                    break;
                }
            }
            if !found {
                break;
            }
        }
        (pos, found)
    }

    /// `outline-get-next-sibling` from heading `h`.
    fn next_sibling(&self, buf: &Buffer, h: usize) -> Option<usize> {
        let level = self.level_at(buf, h);
        let (mut pos, _) = self.next_visible_heading(buf, h, 1);
        while pos < buf.len() && self.level_at(buf, pos) > level {
            pos = self.next_visible_heading(buf, pos, 1).0;
        }
        (pos < buf.len() && self.level_at(buf, pos) >= level).then_some(pos)
    }

    /// `outline-get-last-sibling` from heading `h`.
    fn last_sibling(&self, buf: &Buffer, h: usize) -> Option<usize> {
        let level = self.level_at(buf, h);
        let (mut pos, _) = self.next_visible_heading(buf, h, -1);
        if pos == h || !self.on_heading(buf, pos, false) {
            return None;
        }
        while self.level_at(buf, pos) > level && pos > 0 {
            pos = self.next_visible_heading(buf, pos, -1).0;
        }
        (self.level_at(buf, pos) >= level).then_some(pos)
    }

    /// The level of the heading whose line starts at `bol`.
    fn level(&self, bol: usize) -> Option<usize> {
        self.heads
            .binary_search_by_key(&bol, |h| h.0)
            .ok()
            .map(|i| self.heads[i].1)
    }

    /// `outline-on-heading-p`: whether `pos`'s line is a heading, and
    /// unless `invisible_ok`, one that shows.
    fn on_heading(&self, buf: &Buffer, pos: usize, invisible_ok: bool) -> bool {
        let bol = buf.text.bol(pos);
        self.level(bol).is_some() && (invisible_ok || !invisible_p(buf, bol))
    }

    /// `outline-back-to-heading`: the start of `pos`'s line if it is a
    /// heading that shows, or else of the nearest one before it; `None`
    /// before the first.
    fn back_to_heading(&self, buf: &Buffer, pos: usize) -> Option<usize> {
        let bol = buf.text.bol(pos);
        if self.on_heading(buf, bol, false) {
            return Some(bol);
        }
        self.heads
            .iter()
            .rev()
            .map(|h| h.0)
            .find(|&h| h < bol && !invisible_p(buf, h))
    }

    /// `outline-next-heading`: the next heading after `pos`'s, or the
    /// buffer's end.
    fn next_heading(&self, buf: &Buffer, pos: usize) -> usize {
        self.heads
            .iter()
            .map(|h| h.0)
            .find(|&h| h > pos)
            .unwrap_or(buf.len())
    }

    /// `outline-end-of-heading`: the end of the heading's line.
    fn end_of_heading(&self, buf: &Buffer, pos: usize) -> usize {
        buf.text.eol(pos)
    }

    /// `outline-end-of-subtree` for heading `h`: the end of the line
    /// before the next heading at its level or above, or the end of the
    /// buffer's last line.
    fn end_of_subtree(&self, buf: &Buffer, h: usize) -> usize {
        let level = self.level(h).unwrap_or(1);
        let len = buf.len();
        let mut cur = h;
        let mut first = true;
        while cur < len && (first || self.level(cur).is_some_and(|l| l > level)) {
            first = false;
            cur = self.next_heading(buf, cur);
        }
        // `outline--end-of-previous`.
        if cur >= len {
            if len > 0 && buf.text.byte_at(len - 1) == Some(b'\n') {
                len - 1
            } else {
                len
            }
        } else {
            cur - 1
        }
    }

    fn flag_subtree(&self, buf: &mut Buffer, h: usize, hide: bool) {
        let from = self.end_of_heading(buf, h);
        let to = self.end_of_subtree(buf, h);
        flag_region(buf, from, to, hide);
    }

    /// `outline-show-heading`: shows heading `h`'s line and the newline
    /// before it.
    fn show_heading(&self, buf: &mut Buffer, h: usize) {
        let to = self.end_of_heading(buf, h);
        flag_region(buf, h.saturating_sub(1), to, false);
    }

    /// The headings `outline-map-region` calls its function for, between
    /// `beg` and `end`.
    fn in_region(&self, beg: usize, end: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut it = self.heads.iter().map(|h| h.0).filter(|&h| h >= beg);
        if let Some(first) = it.next().filter(|&h| h <= end) {
            out.push(first);
            out.extend(it.take_while(|&h| h < end));
        }
        out
    }

    /// `outline-show-children`: shows heading `h`'s subheadings one level
    /// down, or down to the next heading's level.
    fn show_children(&self, buf: &mut Buffer, h: usize) {
        let start = self.level(h).unwrap_or(1);
        let next = self.next_heading(buf, h);
        let delta = match self.level(next) {
            Some(l) if next < buf.len() => l.saturating_sub(start).max(1),
            _ => 1,
        };
        let target = start + delta;
        let end = self.end_of_subtree(buf, h);
        let end = if end >= buf.len() { buf.len() } else { end + 1 };
        for hh in self.in_region(h, end) {
            if self.level(hh).is_some_and(|l| l <= target) {
                self.show_heading(buf, hh);
            }
        }
    }

    /// `outline-hide-sublevels`: hides everything but the headings at
    /// `levels` or above.
    fn hide_sublevels(&self, buf: &mut Buffer, levels: usize) {
        let len = buf.len();
        let mut beg = if self.on_heading(buf, 0, true) {
            0
        } else {
            self.next_heading(buf, 0)
        };
        let ends_line = len == 0 || buf.text.byte_at(len - 1) == Some(b'\n');
        let mut end = if ends_line {
            len.saturating_sub(1)
        } else {
            len
        };
        if end < beg {
            std::mem::swap(&mut beg, &mut end);
        }
        flag_region(buf, beg, end, true);
        for h in self.in_region(beg, end) {
            if self.level(h).is_some_and(|l| l <= levels) {
                self.show_heading(buf, h);
            }
        }
        if ends_line && len > 0 && invisible_p(buf, len - 1) {
            flag_region(buf, len - 1, len, false);
        }
    }

    /// `outline-next-preface`: just before the heading after `pos`, or the
    /// end of the buffer's last line.
    fn next_preface(&self, buf: &Buffer, pos: usize) -> usize {
        let len = buf.len();
        let q = if pos < len { pos + 1 } else { pos };
        match self.heads.iter().map(|h| h.0).find(|&h| h >= q) {
            Some(h) => h - 1,
            None if len > 0 && buf.text.byte_at(len - 1) == Some(b'\n') => len - 1,
            None => len,
        }
    }

    /// `outline-hide-region-body` for the whole buffer: hides every body,
    /// not the headings.
    fn hide_bodies(&self, buf: &mut Buffer) {
        let len = buf.len();
        let mut pt = if self.on_heading(buf, 0, false) {
            self.end_of_heading(buf, 0)
        } else {
            self.next_preface(buf, 0)
        };
        while pt < len {
            let q = self.next_preface(buf, pt);
            flag_region(buf, pt, q, true);
            pt = q;
            if pt < len {
                let two =
                    buf.text.char_at(pt) == Some('\n') && buf.text.char_at(pt + 1) == Some('\n');
                pt += if two { 2 } else { 1 };
                pt = self.end_of_heading(buf, pt);
            }
        }
    }

    /// `outline--cycle-state` for heading `h`.
    fn cycle_state(&self, buf: &Buffer, h: usize) -> State {
        let heading_end = self.end_of_heading(buf, h);
        let end = self.end_of_subtree(buf, h);
        let ov: Vec<Range<usize>> = ranges(buf)
            .into_iter()
            .filter(|r| r.start < end && r.end > h)
            .filter(|r| self.on_heading(buf, r.start, true))
            .collect();
        let Some(first) = ov.first() else {
            return State::ShowAll;
        };
        let len = buf.len();
        let to_end = (end == len && len == first.end + 1) || first.end == end;
        if to_end && first.start == heading_end {
            State::HideAll
        } else {
            State::HeadingsOnly
        }
    }

    /// `outline-show-entry`: shows heading `h`'s body, and the heading.
    fn show_entry(&self, buf: &mut Buffer, h: usize) {
        let q = self.next_preface(buf, h);
        let len = buf.len();
        let q = if len - q == 1 { len } else { q };
        flag_region(buf, h.saturating_sub(1), q, false);
    }

    /// `outline-show-entry-and-parents`: shows the text at `pos`, opening
    /// the folded headings over it from the outside in, each with its
    /// subheadings and body.
    fn show_entry_and_parents(&self, buf: &mut Buffer, pos: usize) {
        let mut prior = None;
        loop {
            let folds = hidden(buf);
            let line = crate::display::layout::vis_bol_in(&buf.text, pos, &folds);
            let Some(h) = self.back_to_heading(buf, line) else {
                return;
            };
            if prior == Some(h) {
                return;
            }
            prior = Some(h);
            let eol = buf.text.eol(h);
            if !invisible_p(buf, eol) {
                return;
            }
            self.show_children(buf, h);
            self.show_entry(buf, h);
        }
    }

    /// `outline-has-subheading-p`.
    fn has_subheading(&self, buf: &Buffer, h: usize) -> bool {
        self.next_heading(buf, h) < self.end_of_subtree(buf, h)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    HideAll,
    HeadingsOnly,
    ShowAll,
}

/// `markdown-ts-outline-cycle` (`TAB` in Markdown).
pub fn markdown_ts_outline_cycle(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    // markdown-ts-in-table-mode's TAB.
    if crate::commands::mdtable::in_table(ed) {
        return crate::commands::mdtable::next_cell(ed, false);
    }
    let b = ed.current;
    let Some(o) = Outline::of(ed, b) else {
        return Ok(());
    };
    if o.on_heading(ed.buf(b), ed.point(), false) {
        return outline_cycle(ed, arg);
    }
    Ok(())
}

/// `outline-cycle`.
pub fn outline_cycle(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    let Some(o) = Outline::of(ed, b) else {
        return Ok(());
    };
    let pos = ed.point();
    let Some(h) = o.back_to_heading(ed.buf(b), pos) else {
        return Ok(());
    };
    let buf = ed.buf_mut(b);
    let msg = match o.cycle_state(buf, h) {
        State::HideAll if o.has_subheading(buf, h) => {
            o.show_children(buf, h);
            "Only headings"
        }
        State::HideAll | State::HeadingsOnly => {
            o.flag_subtree(buf, h, false);
            "Show all"
        }
        State::ShowAll => {
            o.flag_subtree(buf, h, true);
            "Hide all"
        }
    };
    ed.message(msg);
    ed.needs_redisplay = true;
    Ok(())
}

/// The current buffer's outline, or an error outside Markdown.
fn outline(ed: &mut Editor) -> Result<Outline, CmdError> {
    let b = ed.current;
    Outline::of(ed, b).ok_or_else(|| CmdError::user("Not in an outline"))
}

/// `outline-next-heading`.
pub fn outline_next_heading(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let o = outline(ed)?;
    let to = o.next_heading(ed.cur(), ed.point());
    ed.set_point(to);
    Ok(())
}

/// `outline-previous-heading`.
pub fn outline_previous_heading(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let o = outline(ed)?;
    let to = o.previous_heading(ed.cur(), ed.point());
    ed.set_point(to);
    Ok(())
}

/// The heading of point's line or above it that shows, as
/// `outline-back-to-heading` finds it, or its error.
fn back_to_heading(ed: &Editor, o: &Outline) -> Result<usize, CmdError> {
    o.back_to_heading(ed.cur(), ed.point())
        .ok_or_else(|| CmdError::user("Before first heading"))
}

/// `outline-up-heading`: up `arg` levels, setting the mark first unless
/// the command before was this one.
pub fn outline_up_heading(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let o = outline(ed)?;
    if ed.last_command != Some("outline-up-heading") {
        let pt = ed.point();
        ed.push_mark(pt, false, false);
    }
    let h = back_to_heading(ed, &o)?;
    ed.set_point(h);
    let buf = ed.cur();
    let mut start_level = o.level_at(buf, h);
    if start_level <= 1 {
        return Err(CmdError::user("Already at top level of the outline"));
    }
    let mut pos = h;
    let mut n = arg.count();
    while start_level > 1 && n > 0 && pos > 0 {
        let mut level = start_level;
        while level >= start_level && pos > 0 {
            pos = o.next_visible_heading(buf, pos, -1).0;
            level = o.level_at(buf, pos);
        }
        start_level = level;
        n -= 1;
    }
    ed.set_point(pos);
    Ok(())
}

/// `outline-forward-same-level`.
pub fn outline_forward_same_level(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let o = outline(ed)?;
    let mut pos = back_to_heading(ed, &o)?;
    ed.set_point(pos);
    for _ in 0..arg.count().max(0) {
        pos = o
            .next_sibling(ed.cur(), pos)
            .ok_or_else(|| CmdError::user("No following same-level heading"))?;
        ed.set_point(pos);
    }
    Ok(())
}

/// `outline-backward-same-level`.
pub fn outline_backward_same_level(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let o = outline(ed)?;
    let mut pos = back_to_heading(ed, &o)?;
    ed.set_point(pos);
    for _ in 0..arg.count().max(0) {
        pos = o
            .last_sibling(ed.cur(), pos)
            .ok_or_else(|| CmdError::user("No previous same-level heading"))?;
        ed.set_point(pos);
    }
    Ok(())
}

/// Whether section heading `h`'s subtree is folded: its line's end is
/// hidden (`markdown-ts--section-folded-p`).
pub fn heading_folded(buf: &Buffer, h: usize) -> bool {
    invisible_p(buf, buf.text.eol(h))
}

/// Hides or shows the subtree of the heading on `pos`'s line, if it is
/// one, as `outline-hide-subtree` and `outline-show-subtree` do.
pub fn set_subtree_hidden(ed: &mut Editor, pos: usize, hide: bool) {
    let b = ed.current;
    let Some(o) = Outline::of(ed, b) else {
        return;
    };
    let buf = ed.buf_mut(b);
    if o.on_heading(buf, pos, false) {
        let h = buf.text.bol(pos);
        o.flag_subtree(buf, h, hide);
    }
}

/// The heading after `pos`'s (`outline-next-heading`), in the current
/// buffer's outline.
pub fn next_heading_after(ed: &mut Editor, pos: usize) -> usize {
    let b = ed.current;
    match Outline::of(ed, b) {
        Some(o) => o.next_heading(ed.buf(b), pos),
        None => ed.buf(b).len(),
    }
}

/// `outline-cycle-buffer`. Typed as `S-TAB` off a heading, it is
/// undefined, as outline-minor-mode binds the key only on headings.
pub fn outline_cycle_buffer(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if crate::commands::mdtable::in_table(ed) {
        return crate::commands::mdtable::next_cell(ed, true);
    }
    let b = ed.current;
    let Some(o) = Outline::of(ed, b) else {
        return crate::commands::control::undefined(ed, arg);
    };
    let s_tab = Key {
        code: KeyCode::Tab,
        mods: Mods::SHIFT,
    };
    if ed.this_command_keys.last() == Some(&s_tab) && !o.on_heading(ed.buf(b), ed.point(), false) {
        return crate::commands::control::undefined(ed, arg);
    }
    let top = o.heads.iter().map(|h| h.1.max(1)).min();
    let buf = ed.buf_mut(b);
    let msg = if !arg.is_none() {
        let level = arg.count().max(1) as usize;
        o.hide_sublevels(buf, level);
        buf.outline_cycle_buffer = CycleBuffer::AllHeadings;
        format!("All headings up to level {level}")
    } else {
        match (buf.outline_cycle_buffer, top) {
            (CycleBuffer::ShowAll, Some(top)) => {
                o.hide_sublevels(buf, top);
                buf.outline_cycle_buffer = CycleBuffer::TopLevel;
                "Top level headings".to_string()
            }
            (CycleBuffer::ShowAll | CycleBuffer::TopLevel, _) => {
                let len = buf.len();
                flag_region(buf, 0, len, false);
                o.hide_bodies(buf);
                buf.outline_cycle_buffer = CycleBuffer::AllHeadings;
                "All headings".to_string()
            }
            (CycleBuffer::AllHeadings, _) => {
                let len = buf.len();
                flag_region(buf, 0, len, false);
                buf.outline_cycle_buffer = CycleBuffer::ShowAll;
                "Show all".to_string()
            }
        }
    };
    ed.message(msg);
    ed.needs_redisplay = true;
    Ok(())
}

/// After a successful command, motion into a fold stops at the edge
/// point entered. Motion from an edge or inside the fold continues
/// to the edge in that direction. Thus `C-f` at a folded heading's
/// end goes past the fold, and `C-c C-n` from above stops at its start.
/// A search reveals a match in Markdown's folds, as in Emacs's
/// `outline-isearch-open-invisible`. Emacs hides it again when the
/// search moves on. Noel keeps it visible.
pub fn adjust_point(ed: &mut Editor, before: Option<usize>) {
    let b = ed.current;
    if ed.buf(b).folds.is_empty() && !ed.buf(b).hide_markup {
        return;
    }
    evaporate(ed.buf_mut(b));
    let searching =
        ed.isearch.is_some() || ed.this_command.is_some_and(|c| c.starts_with("isearch"));
    if searching {
        let pt = ed.point();
        if (invisible_p(ed.buf(b), pt) || pt > 0 && invisible_p(ed.buf(b), pt - 1))
            && let Some(o) = Outline::of(ed, b)
        {
            o.show_entry_and_parents(ed.buf_mut(b), pt);
            ed.needs_redisplay = true;
        }
        return;
    }
    let buf = ed.buf_mut(b);
    let pt = buf.point();
    let len = buf.len();
    let markup = displays(buf);
    if let Some(r) = hidden(buf).into_iter().find(|r| r.start < pt && pt < r.end) {
        let to = match before {
            // Edits such as transposing a folded heading with the next
            // line can move the fold across the old point. Leave it in
            // the direction of motion, as when starting at its edge.
            Some(last) if last == pt => return,
            Some(last) if r.start <= last && last <= r.end => {
                if pt > last {
                    r.end
                } else {
                    r.start
                }
            }
            Some(last) if last < r.start => r.start,
            _ => r.end,
        };
        ed.set_point(to);
        return;
    }
    // Hidden markup, and what shows in its place: out the way point
    // moved; text that is just hidden shows its two ends at one column,
    // so a move from one to the other goes a character further, as
    // Emacs's does for invisible text without an ellipsis.
    // Next to each other, hidden ranges are one run of invisible text.
    let mut runs: Vec<(Range<usize>, bool)> = Vec::new();
    for (r, shown) in markup.iter() {
        let empty = shown.is_empty();
        match runs.last_mut() {
            Some((last, true)) if empty && last.end == r.start => last.end = r.end,
            _ => runs.push((r.clone(), empty)),
        }
    }
    let Some((r, empty)) = runs.into_iter().find(|(r, _)| r.start < pt && pt < r.end) else {
        return;
    };
    let back = before.is_some_and(|last| pt < last);
    let mut to = if back { r.start } else { r.end };
    if empty {
        if before == Some(r.start) && to == r.end && r.end < len {
            to = r.end + 1;
        } else if before == Some(r.end) && to == r.start && r.start > 0 {
            to = r.start - 1;
        }
    }
    ed.set_point(to);
}

/// Shows the fold over `pos`, if any, as isearch opens invisible text a
/// match is in (`outline-isearch-open-invisible`).
pub fn reveal(buf: &mut Buffer, pos: usize) {
    if let Some(r) = hidden(buf)
        .into_iter()
        .find(|r| r.start <= pos && pos < r.end)
    {
        flag_region(buf, r.start, r.end, false);
    }
}
