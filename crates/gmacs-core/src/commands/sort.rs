//! Commands on the lines of the region, as Emacs's sort.el has them:
//! `sort-lines`, `reverse-region` and `delete-duplicate-lines`.

use std::collections::HashSet;

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "sort-lines",
            sort_lines,
            n,
            "REVERSE BEG END",
            "Sort the lines in the region alphabetically, by character code.\nWith a prefix argument, sort in reverse order. Lines that compare equal\nkeep their order."
        ),
        cmd!(
            "reverse-region",
            reverse_region,
            n,
            "BEG END",
            "Reverse the order of the lines in the region.\nOnly whole lines are reversed: a partial first or last line stays put."
        ),
        cmd!(
            "delete-duplicate-lines",
            delete_duplicate_lines,
            CmdFlags::CHANGES,
            "BEG END &optional REVERSE ADJACENT KEEP-BLANKS INTERACTIVE",
            "Delete all but the first copy of each line in the region.\nWith \\[universal-argument], keep the last copy instead; with two, delete only\nadjacent copies; with three, keep repeated blank lines."
        ),
    ]
}

/// The position of the start of the line after the one at `pos`, or the
/// end of the text (`forward-line`).
fn next_line(t: &gmacs_text::Text, pos: usize) -> usize {
    let e = t.eol(pos);
    if e < t.len() { e + 1 } else { e }
}

pub fn sort_lines(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let r = ed.region_or_error()?;
    if r.is_empty() {
        return Ok(());
    }
    ed.barf_if_read_only()?;
    // The region is taken as it is: a partial first or last line is a
    // line of its own. Each line is a record; the newlines between them
    // stay where they are.
    let t = &ed.cur().text;
    let mut lines = Vec::new();
    let mut pos = r.start;
    while pos < r.end {
        let e = t.eol(pos).min(r.end);
        lines.push(t.slice_string(pos..e));
        pos = if e < r.end { e + 1 } else { e };
    }
    let mut sorted = lines.clone();
    // A stable sort by character code; reversed, equal lines still keep
    // their order.
    if arg.is_none() {
        sorted.sort();
    } else {
        sorted.sort_by(|a, b| b.cmp(a));
    }
    let mut new = sorted.join("\n");
    if t.slice_string(r.start..r.end).ends_with('\n') {
        new.push('\n');
    }
    // Emacs replaces the text even when the order doesn't change, but then
    // leaves an unmodified buffer unmodified.
    let unchanged = sorted == lines;
    let was_modified = ed.cur().text.is_modified();
    ed.replace(r, &new)?;
    if unchanged && !was_modified {
        ed.cur_mut().text.set_modified(false);
    }
    Ok(())
}

pub fn reverse_region(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let r = ed.region_or_error()?;
    let t = &ed.cur().text;
    // Whole lines only: the first starts at or after the region's start,
    // and the last ends at or before its end. A region ending at the start
    // of an empty line leaves that line out.
    let beg = if t.bol(r.start) == r.start {
        r.start
    } else {
        next_line(t, r.start)
    };
    let end = if t.eol(r.end) == r.end && t.bol(r.end) != r.end {
        r.end
    } else {
        // The end of the line before, or of the first line.
        t.eol(t.bol(r.end).saturating_sub(1))
    };
    if end <= beg {
        return Err(CmdError::user("There are no full lines in the region"));
    }
    let text = t.slice_string(beg..end);
    let new: Vec<&str> = text.split('\n').rev().collect();
    ed.replace(beg..end, &new.join("\n"))
}

pub fn delete_duplicate_lines(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let r = ed.region_or_error()?;
    let reverse = arg == PrefixArg::Raw(4);
    let adjacent = arg == PrefixArg::Raw(16);
    let keep_blanks = arg == PrefixArg::Raw(64);
    // Backward from a region ending at the start of the buffer, Emacs's
    // step back onto the line before fails.
    if reverse && r.end == 0 {
        return Err(CmdError::user("Beginning of buffer"));
    }
    let b = ed.cur_mut();
    let beg = b
        .text
        .add_marker(r.start, gmacs_text::Insertion::StayBefore);
    let end = b.text.add_marker(r.end, gmacs_text::Insertion::StayBefore);
    let mut seen = HashSet::new();
    let mut prev: Option<String> = None;
    let mut count = 0;
    let result = (|| -> CmdResult {
        let t = &ed.cur().text;
        // Backward, the walk starts on the line before the region's end
        // if that's at the start of a line, and ends after the line where
        // the region starts.
        let mut pos = if reverse {
            let e = t.marker_pos(end);
            if t.bol(e) == e { e - 1 } else { e }
        } else {
            t.marker_pos(beg)
        };
        loop {
            let t = &ed.cur().text;
            let last = if reverse {
                pos <= t.marker_pos(beg) || pos == 0
            } else {
                if pos >= t.marker_pos(end) || pos >= t.len() {
                    break;
                }
                false
            };
            let bol = t.bol(pos);
            let line = t.slice_string(bol..t.eol(pos));
            let duplicate = if keep_blanks && line.is_empty() {
                None
            } else if adjacent {
                Some(prev.as_ref() == Some(&line))
            } else {
                Some(seen.contains(&line))
            };
            match duplicate {
                Some(true) => {
                    let next = next_line(t, pos);
                    ed.delete_region(bol..next)?;
                    count += 1;
                    if reverse {
                        pos = ed.cur().text.bol(bol.saturating_sub(1));
                    } else {
                        pos = bol;
                    }
                }
                found => {
                    if found.is_some() {
                        if adjacent {
                            prev = Some(line);
                        } else {
                            seen.insert(line);
                        }
                    }
                    pos = if reverse {
                        t.bol(bol.saturating_sub(1))
                    } else {
                        next_line(t, pos)
                    };
                }
            }
            if last {
                break;
            }
        }
        Ok(())
    })();
    let b = ed.cur_mut();
    b.text.remove_marker(beg);
    b.text.remove_marker(end);
    result?;
    ed.message(format!(
        "Deleted {count} {}duplicate line{}{}",
        if adjacent { "adjacent " } else { "" },
        if count == 1 { "" } else { "s" },
        if reverse { " backward" } else { "" }
    ));
    Ok(())
}
