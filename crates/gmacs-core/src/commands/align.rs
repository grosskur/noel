//! `align-regexp`, as Emacs's align.el has it: in the lines of the
//! region, the text a regexp matches is lined up by changing the blank
//! space before it. With a prefix argument it asks which group is that
//! space, how much of it to leave, and whether to line up each match on
//! a line rather than the first.

use gmacs_text::{Insertion, MarkerId, Regex};

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::edit::indent_string;
use crate::display::layout::{current_column, move_to_column};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, ReadOpts};
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    vec![cmd!(
        "align-regexp",
        align_regexp,
        CmdFlags::NONE,
        "BEG END REGEXP &optional GROUP SPACING REPEAT",
        "Align the current region using an ad-hoc rule read from the minibuffer.\nBEG and END mark the limits of the region.  Interactively, this function\nprompts for the regular expression REGEXP to align with.\n\nThe text before each match is lined up by the blank space before the\nmatch, at least one space more than the longest. With a prefix\nargument, it also asks for the group of REGEXP to change (justify if\nnegative), the spacing (or column if negative), and whether to repeat\nthroughout the line."
    )]
}

/// `align-default-spacing`.
const DEFAULT_SPACING: i64 = 1;

/// How many characters a region must have for align to say it is done
/// (`align-large-region`).
const LARGE_REGION: usize = 10000;

pub fn align_regexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let r = ed.region_or_error()?;
    let (regexp, group, spacing, repeat) = if arg.is_none() {
        let re = ed.read_string("Align regexp: ", None, HistKind::Minibuffer)?;
        (format!("\\(\\s-*\\){re}"), 1, DEFAULT_SPACING, false)
    } else {
        let read = |ed: &mut Editor, prompt: &str, initial: &str, history| {
            let opts = ReadOpts {
                initial: initial.to_string(),
                history: Some(history),
                ..Default::default()
            };
            ed.read_from_minibuffer(prompt, opts)
        };
        let re = read(
            ed,
            "Complex align using regexp: ",
            "\\(\\s-*\\) ",
            HistKind::AlignRegexp,
        )?;
        let group = read(
            ed,
            "Parenthesis group to modify (justify if negative): ",
            "1",
            HistKind::Minibuffer,
        )?;
        let spacing = read(
            ed,
            "Amount of spacing (or column if negative): ",
            &DEFAULT_SPACING.to_string(),
            HistKind::Minibuffer,
        )?;
        let repeat = ed.y_or_n_p("Repeat throughout line?")?;
        (re, string_to_int(&group), string_to_int(&spacing), repeat)
    };
    let rule = Rule {
        regex: Regex::new(&regexp, ed.get::<s::CaseFoldSearch>())
            .map_err(|e| crate::commands::replace::invalid_regexp(&e))?,
        group: group.unsigned_abs() as usize,
        justify: group < 0,
        spacing: if spacing >= 0 {
            spacing
        } else {
            DEFAULT_SPACING
        },
        column: (spacing < 0).then(|| spacing.unsigned_abs() as usize),
        repeat,
    };
    let large = {
        let t = &ed.cur().text;
        t.char_index(r.end) - t.char_index(r.start) >= LARGE_REGION
    };
    align_region(ed, r, &rule)?;
    if large {
        ed.message("Aligning...done");
    }
    Ok(())
}

/// The integer `string-to-number` reads at the start of `s`, or 0.
fn string_to_int(s: &str) -> i64 {
    let s = s.trim_start();
    let (neg, digits) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let n: i64 = digits
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap_or(0);
    if neg { -n } else { n }
}

/// What `align-regexp` makes of its arguments.
struct Rule {
    regex: Regex,
    /// The group whose blank space is changed.
    group: usize,
    /// Whether the text after the space is right-justified in the group.
    justify: bool,
    spacing: i64,
    /// A fixed column, instead of one space past the widest.
    column: Option<usize>,
    /// Whether every match on a line is lined up, each with the ones at
    /// the same place on the other lines.
    repeat: bool,
}

/// A match's group, at markers that advance: where the space starts, the
/// end of its blank space when justifying, and its end.
struct Area {
    beg: MarkerId,
    blank_end: Option<MarkerId>,
    end: MarkerId,
}

/// `align-region` for one rule over the region as one section: finds the
/// matches, the first of each line or all of them, and lines up those at
/// the same place on their lines.
fn align_region(ed: &mut Editor, r: std::ops::Range<usize>, rule: &Rule) -> CmdResult {
    let end_mark = ed.cur_mut().text.add_marker(r.end, Insertion::Advance);
    let mut markers = vec![end_mark];
    // For each place on a line, its areas, the last line's first.
    let mut regions: Vec<Vec<Area>> = Vec::new();
    let mut eol = None;
    let mut same = false;
    let mut index = 0;
    let mut pos = r.start;
    let result = (|| -> CmdResult {
        loop {
            let t = &ed.cur().text;
            let end = t.marker_pos(end_mark);
            if pos >= end {
                break;
            }
            let search_start = pos;
            let Some(m) = t.search_forward(&rule.regex, pos, end) else {
                break;
            };
            pos = m.end();
            // A match ending a line is on that line.
            if t.bol(pos) == pos && pos > search_start {
                pos = t.prev_char_pos(pos);
            }
            if eol.is_none_or(|e| pos > e) {
                same = false;
                eol = Some(t.eol(pos));
            }
            let Some(g) = m.group(rule.group) else {
                return Err(CmdError::user(format!(
                    "No match for subexpression {}",
                    rule.group
                )));
            };
            let text = &mut ed.cur_mut().text;
            let area = Area {
                beg: text.add_marker(g.start, Insertion::Advance),
                blank_end: None,
                end: text.add_marker(g.end, Insertion::Advance),
            };
            markers.extend([area.beg, area.end]);
            index = if same { index + 1 } else { 0 };
            match regions.get_mut(index) {
                Some(areas) => areas.insert(0, area),
                None => regions.push(vec![area]),
            }
            same = true;
            let t = &ed.cur().text;
            if !rule.repeat && t.bol(pos) != pos {
                pos = (t.eol(pos) + 1).min(t.len());
            }
            if pos == search_start {
                pos = t.next_char_pos(pos);
            }
        }
        for mut areas in std::mem::take(&mut regions) {
            align_areas(ed, &mut areas, rule, &mut markers)?;
        }
        Ok(())
    })();
    let text = &mut ed.cur_mut().text;
    for m in markers {
        text.remove_marker(m);
    }
    result
}

/// `align-areas`: lines up `areas` at one column, one space more than
/// the widest text before them (or the rule's column), changing the space
/// in each that isn't there already.
fn align_areas(
    ed: &mut Editor,
    areas: &mut [Area],
    rule: &Rule,
    markers: &mut Vec<MarkerId>,
) -> CmdResult {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let col_at = |ed: &Editor, m: MarkerId| {
        let t = &ed.cur().text;
        current_column(t, t.marker_pos(m), tw)
    };
    let mut col = rule.column.unwrap_or(0);
    let mut width = 0;
    let mut ecol = None;
    let mut change = false;
    for a in areas.iter_mut() {
        if rule.column.is_none() {
            col = col.max(col_at(ed, a.beg));
        }
        if !change {
            let c = col_at(ed, a.end);
            match ecol {
                Some(e) if e != c => change = true,
                Some(_) => {}
                None => ecol = Some(c),
            }
        }
        if rule.justify {
            // The blank space at the start of the group, if it isn't all.
            let t = &ed.cur().text;
            let (b, e) = (t.marker_pos(a.beg), t.marker_pos(a.end));
            let blank = t
                .chars_from(b)
                .take_while(|&(p, c)| p < e && (c == ' ' || c == '\t'))
                .last()
                .map_or(b, |(p, c)| p + c.len_utf8());
            if blank != e {
                let bcol = current_column(t, blank, tw);
                let m = ed.cur_mut().text.add_marker(blank, Insertion::Advance);
                markers.push(m);
                a.blank_end = Some(m);
                width = width.max(col_at(ed, a.end) - bcol);
            }
        }
    }
    if rule.column.is_none() {
        col = adjust_col(ed, col, rule.spacing) + width;
    }
    change = change || ecol.is_some_and(|e| e != col);
    if !change {
        return Ok(());
    }
    for a in areas.iter() {
        let t = &ed.cur().text;
        let (at, gocol) = match a.blank_end {
            Some(be) => {
                let ecol = col_at(ed, a.end);
                let bcol = col_at(ed, be);
                (t.marker_pos(be), col as i64 - (ecol as i64 - bcol as i64))
            }
            None => (t.marker_pos(a.end), col as i64),
        };
        let cur = current_column(t, at, tw) as i64;
        if gocol < 0 || cur == gocol {
            continue;
        }
        if cur < gocol {
            // `delete-horizontal-space` back from it, then `indent-to`.
            let from = t
                .chars_before(at)
                .take_while(|&(_, c)| c == ' ' || c == '\t')
                .last()
                .map_or(at, |(p, _)| p);
            ed.replace(from..at, "")?;
            indent_at(ed, from, gocol as usize)?;
        } else {
            let endcol = col_at(ed, a.blank_end.unwrap_or(a.end));
            let abuts = gocol as usize <= col_at(ed, a.beg);
            let here = if abuts {
                ed.cur().text.marker_pos(a.beg)
            } else {
                move_to_column_force(ed, at, gocol as usize)?
            };
            let there = move_to_column_force(ed, here, endcol)?;
            ed.replace(here..there, "")?;
            if abuts {
                let c = current_column(&ed.cur().text, here, tw);
                let to = adjust_col(ed, c, rule.spacing);
                indent_at(ed, here, to)?;
            }
        }
    }
    Ok(())
}

/// `align-adjust-col-for-rule`: `spacing` past `col`, or with
/// `align-to-tab-stop`, which is `indent-tabs-mode`, `spacing` tab stops
/// past it.
fn adjust_col(ed: &Editor, col: usize, spacing: i64) -> usize {
    if spacing <= 0 {
        return col;
    }
    if !ed.get::<s::IndentTabsMode>() {
        return col + spacing as usize;
    }
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    (0..spacing).fold(col, |c, _| (c / tw + 1) * tw)
}

/// `indent-to` at `pos`: blank space from its column to `column`.
fn indent_at(ed: &mut Editor, pos: usize, column: usize) -> CmdResult {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let from = current_column(&ed.cur().text, pos, tw);
    let s = indent_string(ed, from, column);
    ed.replace(pos..pos, &s)
}

/// `move-to-column` with FORCE on the line of `pos`: the position at
/// column `col`, a tab it would land in the middle of made spaces, or the
/// line made long enough with blank space.
fn move_to_column_force(ed: &mut Editor, pos: usize, col: usize) -> Result<usize, CmdError> {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let bol = t.bol(pos);
    let (p, reached) = move_to_column(t, bol, col, tw);
    if reached == col {
        return Ok(p);
    }
    if reached < col {
        indent_at(ed, p, col)?;
        let t = &ed.cur().text;
        return Ok(move_to_column(t, t.bol(p), col, tw).0);
    }
    if t.char_before(p) == Some('\t') {
        // Spaces before the tab up to `col`, and in the tab's place blank
        // space to where it reached, as `indent-to` makes it.
        let tab = p - 1;
        let before = current_column(t, tab, tw);
        let spaces = " ".repeat(col - before);
        ed.replace(tab..tab, &spaces)?;
        let goal = tab + spaces.len();
        ed.replace(goal..goal + 1, "")?;
        indent_at(ed, goal, reached)?;
        return Ok(goal);
    }
    Ok(p)
}
