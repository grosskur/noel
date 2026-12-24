//! Occur lists matching lines without changing the source buffer. Source
//! markers follow edits, while navigation in the listing uses byte offsets.
use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, format_prompt};
use noel_text::{Insertion, MarkerId, Match, Regex, Text};
use std::ops::Range;

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "occur",
            occur,
            n,
            "REGEXP &optional NLINES REGION",
            "List lines matching REGEXP in *Occur*.\nA numeric prefix adds context lines, a negative one only before each match.\nWith C-u, collect matching text instead. An active region limits the search."
        ),
        cmd!(
            "occur-mode-goto-occurrence",
            visit,
            n,
            "",
            "Visit the source of this occurrence."
        ),
        cmd!(
            "occur-mode-goto-occurrence-other-window",
            visit_other,
            n,
            "",
            "Visit the source of this occurrence in another window."
        ),
        cmd!(
            "occur-mode-display-occurrence",
            show,
            n,
            "",
            "Show this occurrence without selecting its window."
        ),
        cmd!(
            "occur-next",
            next,
            n,
            "&optional N",
            "Move to the next match in the Occur buffer."
        ),
        cmd!(
            "occur-prev",
            prev,
            n,
            "&optional N",
            "Move to the preceding match in the Occur buffer."
        ),
        cmd!(
            "occur-revert-function",
            refresh,
            n,
            "&rest IGNORED",
            "Repeat this Occur search on the current source text."
        ),
    ]
}

#[derive(Clone)]
struct Query {
    pattern: String,
    context: i64,
    collect: Option<String>,
}

pub struct Results {
    source: BufferId,
    query: Query,
    region: Option<(MarkerId, MarkerId)>,
    lines: Vec<(usize, MarkerId)>,
    ends: Vec<usize>,
}

impl Results {
    pub fn markers(&self, source: BufferId) -> impl Iterator<Item = MarkerId> + '_ {
        self.lines
            .iter()
            .map(|&(_, m)| m)
            .chain(self.region.into_iter().flat_map(|(a, b)| [a, b]))
            .filter(move |_| source == self.source)
    }
}

pub fn clear(ed: &mut Editor, b: BufferId) {
    if let Some(r) = ed.buf_mut(b).occur.take()
        && let Some(src) = ed.buffers.get_mut(r.source)
    {
        for m in r.markers(r.source) {
            src.text.remove_marker(m);
        }
    }
}

/// Advance at least one character after a zero-width match.
pub(super) fn matches(
    t: &Text,
    re: &Regex,
    r: Range<usize>,
    mut check: impl FnMut() -> CmdResult,
) -> Result<Vec<Match>, CmdError> {
    let mut out = Vec::new();
    let mut pos = r.start;
    while pos < r.end {
        check()?;
        let Some(m) = t.search_forward(re, pos, r.end) else {
            break;
        };
        if m.start() >= r.end {
            break;
        }
        pos = if m.start() == m.end() {
            t.next_char_pos(m.end())
        } else {
            m.end()
        };
        out.push(m);
    }
    Ok(out)
}

fn occur(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let region = super::replace::use_region(ed);
    let pattern = super::replace::read_regexp(ed, "List lines matching regexp")?;
    let re = super::replace::line_regex(ed, &pattern)?;
    let collect = if arg.is_raw() {
        Some(if re.groups() > 0 {
            ed.read_string(
                &format_prompt("Regexp to collect", Some("\\1")),
                Some("\\1"),
                HistKind::Regexp,
            )?
        } else {
            "\\&".into()
        })
    } else {
        None
    };
    let query = Query {
        pattern,
        context: if arg.is_none() { 0 } else { arg.count() },
        collect,
    };
    list(ed, ed.current, query, region, &re)
}

pub(super) fn live_matches(
    ed: &Editor,
    source: BufferId,
    re: &Regex,
    range: Range<usize>,
) -> Result<Vec<Match>, CmdError> {
    let quit = ed.frontend.quit_flag();
    matches(&ed.buf(source).text, re, range, || {
        if quit
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
        {
            Err(CmdError::Quit)
        } else {
            Ok(())
        }
    })
}

fn list(
    ed: &mut Editor,
    source: BufferId,
    query: Query,
    region: Option<Range<usize>>,
    re: &Regex,
) -> CmdResult {
    let src = ed.buf(source);
    let t = &src.text;
    let range = region.as_ref().map_or_else(
        || t.point_min()..t.point_max(),
        |r| t.clip(r.start)..t.clip(r.end),
    );
    let found = live_matches(ed, source, re, range.clone())?;
    let pattern = crate::compile::mode::prin1_string(&query.pattern);
    let n = found.len();
    let count = match n {
        0 => "no matches".to_string(),
        1 => "1 match".to_string(),
        _ => format!("{n} matches"),
    };
    let message = format!("Searched 1 buffer; {count} for {pattern}");
    // On refresh keep the same results buffer even when it was
    // renamed. Never replace a file or user edits on a name collision.
    let refresh = ed.current != source;
    let reuse = if refresh {
        Some(ed.current)
    } else {
        ed.find_buffer("*Occur*")
    }
    .filter(|&b| {
        let buf = ed.buf(b);
        b != source && buf.occur.is_some() && buf.file.is_none() && !buf.is_modified()
    });
    if n == 0 {
        if refresh && reuse.is_some() {
            super::buffers::kill_buffer_internal(ed, ed.current);
        }
        ed.message(message);
        return Ok(());
    }
    let mut text = String::new();
    let mut lines = Vec::new();
    let mut ends = Vec::new();
    let mut props = Vec::new();
    if let Some(template) = &query.collect {
        for m in &found {
            lines.push((text.len(), m.start()));
            text.push_str(&crate::replace::substitute(template, m, t)?);
            ends.push(text.len());
            text.push('\n');
        }
    } else {
        let mut by_line = std::collections::BTreeMap::<usize, Vec<Range<usize>>>::new();
        for m in &found {
            let last = t.line_of(if m.end() == m.start() {
                m.start()
            } else {
                t.prev_char_pos(m.end())
            });
            for l in t.line_of(m.start())..=last {
                let start = m.start().max(t.line_start(l));
                let end = m.end().min(t.line_end(l));
                by_line.entry(l).or_default().push(start..end);
            }
        }
        let total = by_line.len();
        let detail = if n == total {
            String::new()
        } else {
            format!(" in {total} line{}", if total == 1 { "" } else { "s" })
        };
        text = format!("{count}{detail} for {pattern} in buffer: {}", src.name);
        if region.is_some() {
            text.push_str(&format!(
                " within region: {}-{}",
                t.char_index(range.start) + 1,
                t.char_index(range.end) + 1
            ));
        }
        text.push('\n');
        props.push((
            0..text.len(),
            smallvec::smallvec!["list-matching-lines-buffer-name-face"],
        ));
        let before = query.context.unsigned_abs() as usize;
        let after = query.context.max(0) as usize;
        let min = t.line_of(range.start);
        let max = t.line_of(t.prev_char_pos(range.end));
        let mut written = None;
        for &line in by_line.keys() {
            let first = line.saturating_sub(before).max(min);
            let last = line.saturating_add(after).min(max);
            let start = if let Some(prev) = written {
                if query.context != 0 && first > prev {
                    text.push_str("-------\n");
                }
                first.max(prev + 1)
            } else {
                first
            };
            for l in start..=last {
                let bol = t.line_start(l).max(range.start);
                let end = t.line_end(l).min(range.end);
                let prefix = text.len();
                if let Some(ms) = by_line.get(&l) {
                    text.push_str(&format!("{:>7}:", l + 1));
                    lines.push((prefix, ms[0].start));
                    for m in ms {
                        let r = text.len() + m.start - bol..text.len() + m.end - bol;
                        if !r.is_empty() {
                            props.push((r.clone(), smallvec::smallvec!["match"]));
                        }
                        ends.push(r.end);
                    }
                } else {
                    text.push_str("       :");
                }
                props.push((prefix..prefix + 8, smallvec::smallvec!["shadow"]));
                text.push_str(&t.slice_string(bol..end));
                text.push('\n');
            }
            written = Some(last);
        }
    }
    let b = reuse.unwrap_or_else(|| ed.create_buffer("*Occur*", BufferKind::Special, Mode::Occur));
    clear(ed, b);
    let t = &mut ed.buf_mut(source).text;
    let lines = lines
        .into_iter()
        .map(|(row, p)| (row, t.add_marker(p, Insertion::StayBefore)))
        .collect();
    let region = region.map(|r| {
        (
            t.add_marker(r.start, Insertion::StayBefore),
            t.add_marker(r.end, Insertion::Advance),
        )
    });
    let pos = if query.collect.is_some() {
        text.len()
    } else {
        0
    };
    let buf = ed.buf_mut(b);
    buf.mode = Mode::Occur;
    buf.set_contents(&text);
    buf.text.mark_saved();
    props.sort_by_key(|(r, _)| r.start);
    buf.text.set_undo_enabled(false);
    buf.text.set_read_only(true);
    buf.props = props;
    buf.occur = Some(Results {
        source,
        query,
        region,
        lines,
        ends,
    });
    buf.text.set_point(pos);
    let (w, _) = super::windows::display_buffer(ed, b);
    ed.set_window_point(w, pos);
    ed.next_error_last_buffer = Some(b);
    ed.message(message);
    Ok(())
}

fn results(ed: &Editor, b: BufferId) -> Result<&Results, CmdError> {
    ed.buf(b)
        .occur
        .as_ref()
        .ok_or_else(|| CmdError::user("Not in an Occur buffer"))
}

fn refresh(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let r = results(ed, ed.current)?;
    let source = r.source;
    let src = ed
        .buffers
        .get(source)
        .ok_or_else(|| CmdError::user("Buffer has been deleted"))?;
    let region = r
        .region
        .map(|(a, b)| src.text.marker_pos(a)..src.text.marker_pos(b));
    let query = r.query.clone();
    let re = super::replace::line_regex_in(ed, source, &query.pattern)?;
    list(ed, source, query, region, &re)
}

fn visit_line(ed: &mut Editor, b: BufferId, line: usize, other: bool) -> CmdResult {
    let r = results(ed, b)?;
    let source = r.source;
    let &(_, marker) = r
        .lines
        .iter()
        .find(|(p, _)| *p == line)
        .ok_or_else(|| CmdError::user("No occurrence on this line"))?;
    let src = ed
        .buffers
        .get(source)
        .ok_or_else(|| CmdError::user("Buffer for this occurrence was killed"))?;
    let p = src.text.marker_pos(marker);
    if let Some(w) = ed.windows_showing(source).into_iter().next() {
        ed.select_window(w);
    } else if other {
        let w = super::windows::pop_to_buffer_other_window(ed, source);
        ed.select_window(w);
    } else {
        super::buffers::switch_to_buffer_in_selected(ed, source);
    }
    ed.set_point(ed.cur().text.clip(p));
    Ok(())
}
fn visit(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    visit_line(ed, ed.current, ed.cur().text.bol(ed.point()), false)
}
fn visit_other(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    visit_line(ed, ed.current, ed.cur().text.bol(ed.point()), true)
}
fn show(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let old = ed.selected;
    visit_other(ed, arg)?;
    ed.select_window_norecord(old);
    Ok(())
}

fn match_position(ends: &[usize], p: usize, n: i64) -> Option<usize> {
    let index = if n < 0 {
        ends.partition_point(|&e| e < p)
            .checked_sub(n.unsigned_abs() as usize)
    } else {
        ends.partition_point(|&e| e <= p)
            .checked_add(n.saturating_sub(1).max(0) as usize)
    };
    index.and_then(|i| ends.get(i)).copied()
}

// The listing is normally read-only. After C-x C-q, an edit can leave
// a recorded match end inside a character until the listing is refreshed.
fn listing_position(t: &Text, pos: usize) -> usize {
    t.rope().floor_char_boundary(t.clip(pos))
}

fn move_match(ed: &mut Editor, n: i64) -> CmdResult {
    let ends = &results(ed, ed.current)?.ends;
    let pos = match_position(ends, ed.point(), n).ok_or_else(|| {
        CmdError::user(if n < 0 {
            "No earlier matches"
        } else {
            "No more matches"
        })
    })?;
    ed.set_point(listing_position(&ed.cur().text, pos));
    Ok(())
}
fn next(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_match(ed, arg.count())
}
fn prev(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_match(ed, -arg.count())
}

pub fn next_error(ed: &mut Editor, b: BufferId, n: i64, reset: bool) -> CmdResult {
    let win = ed.windows_showing(b).into_iter().next();
    let buf = ed.buf(b);
    let p = if reset {
        buf.text.point_min()
    } else {
        buf.point()
    };
    // Skip this result line, then count individual matches, including
    // those sharing the same line. A zero count just visits this line.
    let target = if n == 0 {
        p
    } else {
        let ends = &results(ed, b)?.ends;
        let start = if n < 0 {
            buf.text.bol(p)
        } else {
            buf.text.eol(p)
        };
        let Some(pos) = match_position(ends, start, n) else {
            // A short search leaves the Occur buffer at the last hit
            // it reached, without moving the other window's point.
            let last = if n < 0 {
                ends.first().copied().filter(|&pos| pos < start)
            } else {
                ends.last().copied().filter(|&pos| pos > start)
            };
            let pos = listing_position(&buf.text, last.unwrap_or(start));
            ed.buf_mut(b).text.set_point(pos);
            return Err(CmdError::user("No more matches"));
        };
        listing_position(&buf.text, pos)
    };
    let line = buf.text.bol(target);
    if let Some(w) = win {
        ed.set_window_point(w, target);
    }
    ed.buf_mut(b).text.set_point(target);
    visit_line(ed, b, line, true)
}

#[cfg(test)]
mod tests {
    use crate::testing::Harness;

    // The batch oracle cannot inspect the file association and
    // modified state of a non-current buffer.
    #[test]
    fn results_leave_a_file_named_occur_alone() {
        let mut h = Harness::new()
            .file("*Occur*", "draft")
            .file("source.txt", "found\n")
            .keys("x C-x C-f s o u r c e . t x t RET M-s o f RET C-x o");
        let results = h.ed.current;
        assert_eq!(h.ed.cur().name, "*Occur*<2>");
        h.type_keys("g");
        assert_eq!(h.ed.current, results);
        assert!(h.text().contains("found"));
        let draft = h.ed.buf(h.ed.find_buffer("*Occur*").unwrap());
        assert!(draft.file.is_some());
        assert!(draft.is_modified());
        assert_eq!(draft.text.slice_string(0..draft.len()), "xdraft");
        assert!(h.ed.find_buffer("*Occur*<3>").is_none());
    }
}
