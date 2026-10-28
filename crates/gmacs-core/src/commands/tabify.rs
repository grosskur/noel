//! `untabify` and `tabify`, as Emacs's tabify.el has them: tabs in the
//! region become spaces, or runs of spaces become tabs where they can,
//! the text keeping its columns. With a prefix argument, the whole
//! buffer.

use gmacs_text::{Insertion, Regex};

use crate::cmd;
use crate::command::{CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::edit::indent_string_with;
use crate::display::layout::{current_column, move_to_column};
use crate::editor::Editor;
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "untabify",
            untabify,
            n,
            "START END &optional ARG",
            "Convert all tabs in region to multiple spaces, preserving columns.\nIf called interactively with prefix ARG, convert for the entire\nbuffer.\n\nThe variable `tab-width' controls the spacing of tab stops."
        ),
        cmd!(
            "tabify",
            tabify,
            n,
            "START END &optional ARG",
            "Convert multiple spaces in region to tabs when possible.\nA group of spaces is partially replaced by tabs\nwhen this can be done without changing the column they end at.\nIf called interactively with prefix ARG, convert for the entire\nbuffer.\n\nThe variable `tab-width' controls the spacing of tab stops."
        ),
    ]
}

/// The region, or with a prefix argument the whole buffer.
fn bounds(ed: &Editor, arg: PrefixArg) -> Result<(usize, usize), crate::command::CmdError> {
    if arg.is_none() {
        let r = ed.region_or_error()?;
        Ok((r.start, r.end))
    } else {
        Ok((0, ed.cur().len()))
    }
}

/// Replaces `range` with `s` as Emacs's deleting and then inserting at
/// its start does, so that a marker at its end ends up before `s`.
fn delete_and_insert(ed: &mut Editor, range: std::ops::Range<usize>, s: &str) -> CmdResult {
    let start = range.start;
    ed.replace(range, "")?;
    ed.replace(start..start, s)
}

pub fn untabify(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let (start, end) = bounds(ed, arg)?;
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let col = current_column(&ed.cur().text, ed.point(), tw);
    // Where the region ends, as the text changes before it.
    let end = ed.cur_mut().text.add_marker(end, Insertion::StayBefore);
    let mut pos = start;
    let result = (|| -> CmdResult {
        loop {
            let t = &ed.cur().text;
            let e = t.marker_pos(end);
            let Some((tab, _)) = t
                .chars_from(pos)
                .take_while(|&(p, _)| p < e)
                .find(|&(_, c)| c == '\t')
            else {
                return Ok(());
            };
            let tabs_end = t
                .chars_from(tab)
                .take_while(|&(p, c)| p < e && c == '\t')
                .last()
                .map_or(tab, |(p, _)| p + 1);
            let spaces = " ".repeat(current_column(t, tabs_end, tw) - current_column(t, tab, tw));
            delete_and_insert(ed, tab..tabs_end, &spaces)?;
            pos = tab + spaces.len();
        }
    })();
    ed.cur_mut().text.remove_marker(end);
    result?;
    // Point keeps its column.
    let t = &ed.cur().text;
    let (p, _) = move_to_column(t, t.bol(ed.point()), col, tw);
    ed.set_point(p);
    Ok(())
}

pub fn tabify(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let (start, end) = bounds(ed, arg)?;
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    // `tabify-regexp`: a space and more blank space.
    let re = Regex::new(" [ \t]+", false).expect("tabify's regexp compiles");
    let end = ed.cur_mut().text.add_marker(end, Insertion::StayBefore);
    let mut pos = start;
    let result = (|| -> CmdResult {
        loop {
            let t = &ed.cur().text;
            let e = t.marker_pos(end);
            let Some(m) = (pos <= e).then(|| t.search_forward(&re, pos, e)).flatten() else {
                return Ok(());
            };
            let (beg_col, end_col) = (
                current_column(t, m.start(), tw),
                current_column(t, m.end(), tw),
            );
            // Blank space within one tab stop can't use a tab.
            if end_col / tw == beg_col / tw {
                pos = m.end();
                continue;
            }
            let new = indent_string_with(beg_col, end_col, true, tw);
            delete_and_insert(ed, m.range(), &new)?;
            pos = m.start() + new.len();
        }
    })();
    ed.cur_mut().text.remove_marker(end);
    result
}
