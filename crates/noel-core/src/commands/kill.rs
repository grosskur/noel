//! Killing and yanking (design §9.4).

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::motion::{self, forward_word_in};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, MiniScan, Require};
use crate::settings::s;

const KILL: CmdFlags = CmdFlags::KILL;

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "kill-line",
            kill_line,
            KILL,
            "&optional ARG",
            "Kill to the end of the line, or the line break if only whitespace is\nleft.  With a prefix argument N, kill N lines forward (backward if\nnegative); with 0, kill back to the start of the line."
        ),
        cmd!(
            "kill-whole-line",
            kill_whole_line,
            KILL,
            "&optional ARG",
            "Kill the whole current line, including its line break.\nWith a prefix argument, kill that many lines."
        ),
        cmd!(
            "kill-sentence",
            kill_sentence,
            KILL,
            "&optional ARG",
            "Kill to the end of the sentence, or ARG sentences forward."
        ),
        cmd!(
            "backward-kill-sentence",
            backward_kill_sentence,
            KILL,
            "&optional ARG",
            "Kill to the start of the sentence, or ARG sentences backward."
        ),
        cmd!(
            "kill-word",
            kill_word,
            KILL,
            "ARG",
            "Kill to the end of the next word; with a prefix argument, that many words."
        ),
        cmd!(
            "backward-kill-word",
            backward_kill_word,
            KILL,
            "ARG",
            "Kill back to the start of the previous word; with a prefix argument,\nthat many words."
        ),
        cmd!(
            "kill-region",
            kill_region_cmd,
            KILL,
            "BEG END &optional REGION",
            "Kill the text between point and mark, saving it in the kill ring for\n\\[yank].  Consecutive kills add to the same entry."
        ),
        cmd!(
            "kill-ring-save",
            kill_ring_save,
            CmdFlags::NONE,
            "BEG END &optional REGION",
            "Save the region in the kill ring without deleting it, and deactivate the\nmark."
        ),
        cmd!(
            "copy-region-as-kill",
            copy_region_as_kill_cmd,
            CmdFlags::NONE,
            "BEG END &optional REGION",
            "Save the region in the kill ring without deleting it."
        ),
        cmd!(
            "append-next-kill",
            append_next_kill,
            CmdFlags::NONE,
            "&optional INTERACTIVE",
            "Make the next kill command add its text to the newest kill ring entry."
        ),
        cmd!(
            "yank",
            yank,
            CmdFlags::CHANGES | CmdFlags::YANK | CmdFlags::HANDLES_PROMPT,
            "&optional ARG",
            "Insert the most recent kill at point, leaving the mark at its start.\nWith \\[universal-argument], leave point at the start and the mark at the end.  A numeric\nargument N inserts the Nth most recent kill."
        ),
        cmd!(
            "yank-pop",
            yank_pop,
            CmdFlags::YANK,
            "&optional ARG",
            "Right after a yank, replace the yanked text with the next older kill.\nOtherwise, choose a kill ring entry in the minibuffer and insert it."
        ),
    ]
}

/// `kill-new`: pushes onto the kill ring and copies to the clipboard.
pub fn kill_new(ed: &mut Editor, s: String, replace: bool) {
    let max = ed.get::<s::KillRingMax>() as usize;
    let dups = ed.get::<s::KillDoNotSaveDuplicates>();
    if ed.get::<s::Osc52Clipboard>() {
        ed.frontend.copy_to_clipboard(&s);
    }
    ed.kill_ring.push(s, replace, max, dups);
}

/// `kill-append`.
pub fn kill_append(ed: &mut Editor, s: &str, before: bool) {
    let max = ed.get::<s::KillRingMax>() as usize;
    let entry = ed.kill_ring.append(s, before, max).to_string();
    if ed.get::<s::Osc52Clipboard>() {
        ed.frontend.copy_to_clipboard(&entry);
    }
}

/// Saves `text` as a kill, appending if the last command was a kill
/// (`(eq last-command 'kill-region)`); `backward` prepends.
pub(super) fn save_kill(ed: &mut Editor, text: String, backward: bool) {
    if ed.last_command == Some("kill-region") {
        kill_append(ed, &text, backward);
    } else {
        kill_new(ed, text, false);
    }
}

/// `kill-region` between `from` (where point was) and `to`: the direction
/// decides whether an appended kill goes before or after.
pub fn kill_region_between(ed: &mut Editor, from: usize, to: usize) -> CmdResult {
    let from = ed.cur().text.clip(from);
    let to = ed.cur().text.clip(to);
    let (beg, end) = (from.min(to), from.max(to));
    let text = ed.slice(beg..end);
    if ed.cur().is_read_only() {
        save_kill(ed, text, to < from);
        ed.this_command = Some("kill-region");
        // The kill command moved point to compute the range.
        ed.set_point(to);
        return Err(ed.read_only_error(ed.current));
    }
    // `filter-buffer-substring` deletes the text inside `(save-excursion
    // (goto-char beg) ...)`, so the deletion is recorded with point at
    // its start, which is where undoing it leaves point unless the
    // command began somewhere else.
    ed.set_point(beg);
    ed.delete_region(beg..end)?;
    save_kill(ed, text, to < from);
    ed.this_command = Some("kill-region");
    ed.deactivate_mark = true;
    Ok(())
}

pub fn kill_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if let Some(scan) = ed.mini_scan() {
        let end = if arg.is_none() && scan.point < scan.input {
            scan.input
        } else if arg.is_none() {
            let t = &scan.text;
            let eol = t.line_limit(scan.point);
            if motion::skip_whitespace(t, scan.point, eol) == eol && eol < t.point_max() {
                eol + 1
            } else {
                eol
            }
        } else {
            line_from(&scan.text, scan.point, arg.count())
        };
        if end.min(scan.point) < scan.input {
            return kill_in_minibuffer(ed, &scan, scan.point, end);
        }
    }
    let pt = ed.point();
    let end = if !arg.is_none() {
        let n = arg.count();
        line_end_for(ed, n)
    } else {
        let t = &ed.cur().text;
        if pt >= t.point_max() {
            return Err(CmdError::user("End of buffer"));
        }
        // To the end of the visible line (`end-of-visible-line`), with the
        // text hidden in it.
        let folds = crate::commands::outline::line_joins(ed.cur());
        let eol = crate::display::layout::vis_eol_in(t, pt, &folds);
        let rest_blank = motion::skip_whitespace(t, pt, eol) == eol;
        if rest_blank || (ed.get::<s::KillWholeLine>() && t.line_beginning(pt) == pt) {
            if eol < t.point_max() { eol + 1 } else { eol }
        } else {
            eol
        }
    };
    kill_region_between(ed, pt, end)
}

/// Where `forward-visible-line n` from point ends.
fn line_end_for(ed: &mut Editor, n: i64) -> usize {
    line_from(&ed.cur().text, ed.point(), n)
}

fn line_from(t: &noel_text::Text, pt: usize, n: i64) -> usize {
    let line = t.line_of(pt) as i64;
    if n > 0 {
        let target = line + n;
        if target >= t.line_count() as i64 {
            t.point_max()
        } else {
            t.clip(t.line_start(target as usize))
        }
    } else {
        let target = (line + n).max(0);
        t.clip(t.line_start(target as usize))
    }
}

pub fn kill_whole_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = arg.count();
    let pt = ed.point();
    let t = &ed.cur().text;
    if n > 0 && pt == t.point_max() && t.line_beginning(pt) == t.point_max() {
        return Err(CmdError::user("End of buffer"));
    }
    if n < 0 && pt == t.point_min() && t.line_limit(pt) == t.point_min() {
        return Err(CmdError::user("Beginning of buffer"));
    }
    if ed.last_command != Some("kill-region") {
        kill_new(ed, String::new(), false);
        ed.last_command = Some("kill-region");
    }
    // Two kills, so text before point is prepended and text after it
    // appended to the current entry.
    let bol = ed.cur().text.line_beginning(pt);
    let eol = ed.cur().text.line_limit(pt);
    if n == 0 {
        kill_region_between(ed, pt, bol)?;
        ed.last_command = Some("kill-region");
        let pt = ed.point();
        let eol = ed.cur().text.line_limit(pt);
        kill_region_between(ed, pt, eol)
    } else if n < 0 {
        kill_region_between(ed, pt, eol)?;
        ed.set_point(pt);
        ed.last_command = Some("kill-region");
        ed.set_point(pt);
        let end = {
            let mut e = line_end_for(ed, n + 1);
            if e > ed.point_min() {
                e = ed.cur().text.prev_char_pos(e);
            }
            e
        };
        kill_region_between(ed, pt, end)
    } else {
        kill_region_between(ed, pt, bol)?;
        ed.last_command = Some("kill-region");
        let pt = ed.point();
        let end = line_end_for(ed, n);
        kill_region_between(ed, pt, end)
    }
}

/// The kill ring gets the whole selection even when the prompt's
/// read-only property prevents removing it.
fn kill_in_minibuffer(ed: &mut Editor, scan: &MiniScan, from: usize, to: usize) -> CmdResult {
    scan.set_point(ed, to);
    if from.min(to) >= scan.input {
        return kill_region_between(ed, from - scan.input, to - scan.input);
    }
    save_kill(
        ed,
        scan.text.slice_string(from.min(to)..from.max(to)),
        to < from,
    );
    ed.this_command = Some("kill-region");
    if from == to {
        ed.deactivate_mark = true;
        return Ok(());
    }
    Err(CmdError::user(format!(
        "Text is read-only: #<buffer {}>",
        ed.cur().name
    )))
}

pub(super) fn kill_by_motion(
    ed: &mut Editor,
    motion: impl FnOnce(&mut Editor) -> CmdResult,
) -> CmdResult {
    let pt = ed.point();
    let scan = ed.mini_scan();
    motion(ed)?;
    if let Some(scan) = scan {
        let to = ed
            .mini
            .as_ref()
            .unwrap()
            .prompt_point
            .unwrap_or(scan.input + ed.point());
        return kill_in_minibuffer(ed, &scan, scan.point, to);
    }
    kill_region_between(ed, pt, ed.point())
}

pub fn kill_sentence(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    kill_by_motion(ed, |ed| motion::forward_sentence_cmd(ed, arg))
}

pub fn backward_kill_sentence(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    kill_by_motion(ed, |ed| motion::backward_sentence_cmd(ed, arg))
}

pub fn kill_word(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.current == ed.minibuffer {
        return kill_by_motion(ed, |ed| motion::forward_word_cmd(ed, arg));
    }
    let pt = ed.point();
    let (end, _) = forward_word_in(&ed.cur().text, pt, arg.count(), ed.word_punct());
    kill_region_between(ed, pt, end)
}

pub fn backward_kill_word(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.current == ed.minibuffer {
        return kill_by_motion(ed, |ed| motion::backward_word_cmd(ed, arg));
    }
    let pt = ed.point();
    let (end, _) = forward_word_in(&ed.cur().text, pt, -arg.count(), ed.word_punct());
    kill_region_between(ed, pt, end)
}

fn save_rectangle(ed: &mut Editor, delete: bool) -> CmdResult {
    let rows = super::rectangle::extract(ed, delete)?;
    kill_new(ed, rows.join("\n"), false);
    ed.kill_ring.mark_rectangle();
    Ok(())
}

pub fn kill_region_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if ed.cur().rectangle_mark && ed.region_active() {
        return save_rectangle(ed, true);
    }
    let Some(m) = ed.mark() else {
        return Err(CmdError::user(
            "The mark is not set now, so there is no region",
        ));
    };
    let pt = ed.point();
    // Interactively, BEG is the mark and END is point.
    if let Some(scan) = ed.mini_scan()
        && let Some(mark) = scan.mark
    {
        return kill_in_minibuffer(ed, &scan, mark, scan.point);
    }
    kill_region_between(ed, m, pt)
}

/// `copy-region-as-kill`.
fn copy_region_as_kill(ed: &mut Editor) -> CmdResult {
    if ed.cur().rectangle_mark && ed.region_active() {
        return save_rectangle(ed, false);
    }
    let Some(m) = ed.mark() else {
        return Err(CmdError::user(
            "The mark is not set now, so there is no region",
        ));
    };
    let pt = ed.point();
    let m = ed.cur().text.clip(m);
    if let Some(scan) = ed.mini_scan()
        && let Some(mark) = scan.mark
    {
        let text = scan
            .text
            .slice_string(mark.min(scan.point)..mark.max(scan.point));
        save_kill(ed, text, scan.point < mark);
    } else {
        let text = ed.slice(m.min(pt)..m.max(pt));
        save_kill(ed, text, pt < m);
    }
    ed.deactivate_mark = true;
    Ok(())
}

pub fn copy_region_as_kill_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    copy_region_as_kill(ed)
}

pub fn kill_ring_save(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    copy_region_as_kill(ed)?;
    indicate_copied_region(ed);
    Ok(())
}

/// When the mark isn't visible, says what was copied (`indicate-copied-region`).
fn indicate_copied_region(ed: &mut Editor) {
    let Some(mark) = ed.mark() else { return };
    let mark = ed.cur().text.clip(mark);
    let pt = ed.point();
    let w = ed.selected;
    if !ed.in_minibuffer() && motion::window_shows(ed, w, mark) {
        return;
    }
    let scan = ed.mini_scan();
    let (t, mark, pt) = if let Some(s) = &scan {
        (&s.text, s.mark.unwrap(), s.point)
    } else {
        (&ed.cur().text, mark, pt)
    };
    let n = (t.char_index(mark.max(pt)) - t.char_index(mark.min(pt))).min(40);
    let msg = if pt < mark {
        let start = t.pos_of_char_index(t.char_index(mark) - n);
        format!(
            "Copied text until \"{}\"",
            query_replace_descr(&t.slice_string(start..mark))
        )
    } else {
        let end = t.pos_of_char_index(t.char_index(mark) + n);
        format!(
            "Copied text from \"{}\"",
            query_replace_descr(&t.slice_string(mark..end))
        )
    };
    ed.message(msg);
}

/// `query-replace-descr`: shows control characters as `^X`.
pub(crate) fn query_replace_descr(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if (c as u32) < 32 && c != '\t' {
            out.push('^');
            out.push(((c as u8) + b'@') as char);
        } else {
            out.push(c);
        }
    }
    out
}

pub fn append_next_kill(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.this_command = Some("kill-region");
    ed.message("If the next command is a kill, it will append");
    Ok(())
}

/// Inserts a kill-ring entry, setting the mark at its start and
/// remembering the range for `yank-pop`.
fn insert_for_yank(ed: &mut Editor, text: &str) -> CmdResult {
    let start = ed.point();
    ed.rectangle_yank = if ed.kill_ring.is_rectangle(text) {
        if ed.this_command == Some("yank") {
            ed.push_mark(start, false, false);
        }
        let rows = text.split('\n').map(str::to_owned).collect::<Vec<_>>();
        Some(super::rectangle::insert(ed, &rows)?)
    } else {
        ed.insert(text)?;
        None
    };
    let end = ed.point();
    ed.yank_range = Some((ed.current, start, end));
    Ok(())
}

pub fn yank(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.current == ed.minibuffer {
        // Only a successful yank can be replaced by yank-pop.
        ed.this_command = None;
    }
    let n = match arg {
        PrefixArg::None | PrefixArg::Raw(_) => 0,
        PrefixArg::Minus => -2,
        PrefixArg::Num(n) => n - 1,
    };
    let pt = ed.point();
    ed.push_mark(pt, false, false);
    let Some(text) = ed.kill_ring.current(n, false).map(str::to_string) else {
        return Err(CmdError::user("Kill ring is empty"));
    };
    ed.barf_if_read_only()?;
    insert_for_yank(ed, &text)?;
    if arg.is_raw() {
        // Point at the beginning, mark at the end.
        let end = ed.point();
        let m = ed.mark().unwrap_or(end);
        ed.set_point(m);
        ed.cur_mut().set_mark_pos(end);
    }
    ed.this_command = Some("yank");
    Ok(())
}

pub fn yank_pop(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.last_command != Some("yank") {
        return yank_from_kill_ring(ed, arg);
    }
    ed.this_command = Some("yank");
    let n = if arg.is_none() { 1 } else { arg.count() };
    let pt = ed.point();
    let mark = ed.mark().unwrap_or(pt);
    let before = pt < mark;
    let (s, e) = (pt.min(mark), pt.max(mark));
    let b = ed.current;
    // The window keeps its start, a character position as Emacs has
    // it: the text before it may change length in bytes.
    let shown = ed.win(ed.selected).buffer;
    let start_window = ed.buf(shown).text.char_index(ed.window_start(ed.selected));
    if let Some(yank) = ed.rectangle_yank.take() {
        if let Err(e) = yank.remove(ed) {
            if ed.rectangle_yank.is_none() {
                ed.this_command = None;
            }
            return Err(e);
        }
    } else {
        ed.buf_mut(b)
            .with_writable(|t| t.delete(s..e))
            .map_err(|err| ed.text_error(b, err))?;
    }
    ed.set_point(s);
    ed.cur_mut().set_mark_pos(s);
    let Some(text) = ed.kill_ring.current(n, false).map(str::to_string) else {
        return Err(CmdError::user("Kill ring is empty"));
    };
    insert_for_yank(ed, &text)?;
    if ed.win(ed.selected).buffer == shown {
        let start_window = ed.buf(shown).text.pos_of_char_index(start_window);
        ed.set_window_start(ed.selected, start_window);
        ed.win_mut(ed.selected).force_start = true;
    }
    if before {
        let end = ed.point();
        ed.set_point(s);
        ed.cur_mut().set_mark_pos(end);
    }
    Ok(())
}

/// The chooser is shared with isearch. Only a buffer yank moves the
/// kill ring pointer, and a search can read from a read-only buffer.
pub(super) fn read_from_kill_ring(ed: &mut Editor) -> Result<String, CmdError> {
    let entries: Vec<String> = ed.kill_ring.entries().map(str::to_string).collect();
    let saved = ed
        .histories
        .lists
        .insert(HistKind::KillRing, entries.clone());
    let result = ed.completing_read(
        "Yank from kill-ring: ",
        entries,
        Require::No,
        "",
        HistKind::KillRing,
        Vec::new(),
    );
    if let Some(saved) = saved {
        ed.histories.lists.insert(HistKind::KillRing, saved);
    } else {
        ed.histories.lists.remove(&HistKind::KillRing);
    }
    result
}

/// `yank-pop` with no preceding yank: choose an entry with completion
/// (`yank-from-kill-ring`).
fn yank_from_kill_ring(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.kill_ring.is_empty() {
        return Err(CmdError::user("Kill ring is empty"));
    }
    ed.check_recursive_minibuffer()?;
    ed.barf_if_read_only()?;
    let s = read_from_kill_ring(ed)?;
    let chosen = ed.kill_ring.entries().position(|e| e == s);
    if let Some(i) = chosen {
        ed.kill_ring.set_yank_index(i);
    }
    let pt = ed.point();
    ed.push_mark(pt, false, false);
    insert_for_yank(ed, &s)?;
    if arg.is_raw() {
        let end = ed.point();
        let m = ed.mark().unwrap_or(end);
        ed.set_point(m);
        ed.cur_mut().set_mark_pos(end);
    }
    ed.this_command = Some("yank");
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::Harness;

    /// `M-y` keeps the window's start, which may be inside the text it
    /// replaces. The terminal oracle's frames all show such a yank
    /// whole: it takes one too small to.
    #[test]
    fn yank_pop_keeps_a_window_start_inside_the_yank() {
        let h = Harness::with_size(3, 3)
            .file("a.txt", "ab\n")
            .keys("C-k")
            .paste("é漢👍");
        // Past where the text it gives way to ends.
        assert_eq!(h.ed.window_start(h.ed.selected), 5);
        let h = h.keys("M-y");
        assert_eq!(h.text(), "ab\n");
        assert_eq!(h.message(), None);
    }
}
