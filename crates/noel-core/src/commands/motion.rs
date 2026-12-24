//! Point motion: characters, lines, words, sentences, paragraphs, the
//! buffer, and going to a line, character or column.

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::display::layout;
use crate::editor::Editor;
use crate::minibuffer::HistKind;
use crate::settings::s;
use noel_text::Text;

const SS: CmdFlags = CmdFlags::SHIFT_SELECT;

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "set-goal-column",
            set_goal_column,
            CmdFlags::NONE,
            "ARG",
            "Set the current horizontal position as a goal column.\n\\[next-line], \\[previous-line], \\[scroll-up-command] and \\[scroll-down-command] try to stay in this column.\nWith a prefix argument, clear the goal column for this buffer."
        ),
        cmd!(
            "forward-char",
            forward_char,
            SS,
            "&optional N",
            "Move point forward by a prefix argument's characters (backward if negative).\nSignals an error at the end of the buffer."
        ),
        cmd!(
            "backward-char",
            backward_char,
            SS,
            "&optional N",
            "Move point backward by a prefix argument's characters (forward if negative).\nSignals an error at the start of the buffer."
        ),
        cmd!(
            "next-line",
            next_line,
            SS,
            "&optional ARG TRY-VSCROLL",
            "Move point down by a prefix argument's screen lines.\nPoint keeps its column across consecutive vertical motion, landing on\nthe nearest character when a line is too short."
        ),
        cmd!(
            "previous-line",
            previous_line,
            SS,
            "&optional ARG TRY-VSCROLL",
            "Move point up by a prefix argument's screen lines, keeping its column."
        ),
        cmd!(
            "move-beginning-of-line",
            move_beginning_of_line,
            SS,
            "ARG",
            "Move point to the start of the current line.\nWith an argument N other than 1, first move N - 1 lines down."
        ),
        cmd!(
            "move-end-of-line",
            move_end_of_line,
            SS,
            "ARG",
            "Move point to the end of the current line.\nWith an argument N other than 1, first move N - 1 lines down."
        ),
        cmd!(
            "forward-word",
            forward_word_cmd,
            SS,
            "&optional ARG",
            "Move point past the end of the next word; with a prefix argument, that\nmany words (backward if negative)."
        ),
        cmd!(
            "backward-word",
            backward_word_cmd,
            SS,
            "&optional ARG",
            "Move point to the start of the previous word; with a prefix argument,\nthat many words."
        ),
        cmd!(
            "back-to-indentation",
            back_to_indentation,
            SS,
            "",
            "Move point to the first character on the line that isn't a space or tab."
        ),
        cmd!(
            "forward-paragraph",
            forward_paragraph_cmd,
            SS,
            "&optional ARG",
            "Move point to the end of the paragraph; with a prefix argument, that\nmany paragraphs (backward if negative).  Paragraphs are separated by\nblank lines."
        ),
        cmd!(
            "backward-paragraph",
            backward_paragraph_cmd,
            SS,
            "&optional ARG",
            "Move point to the start of the paragraph; with a prefix argument, that\nmany paragraphs."
        ),
        cmd!(
            "forward-sentence",
            forward_sentence_cmd,
            SS,
            "&optional ARG",
            "Move point to the end of the sentence; with a prefix argument, that many\nsentences (backward if negative).  A sentence ends at . ? or ! followed by\ntwo spaces or the end of a line, or at a paragraph boundary."
        ),
        cmd!(
            "backward-sentence",
            backward_sentence_cmd,
            SS,
            "&optional ARG",
            "Move point to the start of the sentence; with a prefix argument, that\nmany sentences."
        ),
        cmd!(
            "beginning-of-buffer",
            beginning_of_buffer,
            SS,
            "&optional ARG",
            "Move point to the start of the buffer, leaving the mark where point was.\nWith a numeric argument N, go N tenths of the way into the buffer.\nThe mark isn't set with a plain \\[universal-argument] or when the region is active."
        ),
        cmd!(
            "end-of-buffer",
            end_of_buffer,
            SS,
            "&optional ARG",
            "Move point to the end of the buffer, leaving the mark where point was.\nWith a numeric argument N, go N tenths of the way back from the end.\nIf the end isn't on screen, it is shown near the bottom of the window."
        ),
        cmd!(
            "goto-line",
            goto_line,
            CmdFlags::NONE,
            "LINE &optional BUFFER RELATIVE",
            "Move point to the start of a line, counting from 1.\nThe line number is the numeric prefix argument, or is read from the\nminibuffer.  The mark is left where point was."
        ),
        cmd!(
            "goto-char",
            goto_char,
            CmdFlags::NONE,
            "POSITION",
            "Move point to a character position, counting from 1.\nThe position is the numeric prefix argument, or is read from the\nminibuffer."
        ),
        cmd!(
            "move-to-column",
            move_to_column_cmd,
            CmdFlags::NONE,
            "COLUMN &optional FORCE",
            "Move point to a display column on the current line, given by the prefix\nargument or read from the minibuffer."
        ),
    ]
}

fn count(arg: PrefixArg) -> i64 {
    arg.count()
}

pub fn forward_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_over_compositions(ed, count(arg))
}

pub fn backward_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_over_compositions(ed, -count(arg))
}

/// Commands count characters, then adjust point if it entered a
/// composition from either side. Transposition uses the raw motion.
fn move_over_compositions(ed: &mut Editor, mut n: i64) -> CmdResult {
    // The prompt is visible to character motion but separate from
    // the user's input, which is what history and completion see.
    if ed.current == ed.minibuffer
        && let Some(m) = &ed.mini
    {
        let pos = m.prompt_point.unwrap_or(m.prompt.len());
        let index = m.prompt[..pos].chars().count() as i64;
        let size = m.prompt.chars().count() as i64;
        let target = (index + ed.cur().text.char_index(ed.point()) as i64).saturating_add(n);
        if target < size {
            let at = m
                .prompt
                .char_indices()
                .nth(target.max(0) as usize)
                .map(|(i, _)| i);
            ed.set_point(0);
            ed.mini.as_mut().unwrap().prompt_point = at;
            return if target < 0 {
                Err(CmdError::user("Beginning of buffer"))
            } else {
                Ok(())
            };
        }
        if m.prompt_point.is_some() {
            n = target - size;
        }
    }
    let start = ed.point();
    if ed.cur().rectangle_mark {
        let t = &ed.cur().text;
        let end = t.line_limit(start);
        if n > 0 || (start == end && ed.cur().rectangle_column.is_some()) {
            let remaining = t.char_index(end) - t.char_index(start);
            if n > remaining as i64 || n < 0 {
                let tw = ed.get::<s::TabWidth>().max(1) as usize;
                let col = layout::current_column(t, end, tw);
                let extra = ed.cur().rectangle_column.unwrap_or(col).saturating_sub(col);
                n = n
                    .saturating_sub(remaining as i64)
                    .saturating_add(extra as i64);
                if n >= 0 {
                    if n > 1_000_000 {
                        return Err(CmdError::user("Column too large"));
                    }
                    ed.set_point(end);
                    ed.cur_mut().rectangle_column = Some(col + n as usize);
                    return Ok(());
                }
            }
        }
    }
    move_chars(ed, n)?;
    let t = &ed.cur().text;
    let p = t.point();
    if p == start || p == t.point_min() || p == t.point_max() {
        return Ok(());
    }
    let left = t.prev_grapheme(p);
    let right = t.next_grapheme(left);
    if p < right && t.char_at(p) != Some('\n') {
        if start <= left {
            ed.set_point(right);
        } else if start >= right {
            ed.set_point(left);
        }
    }
    Ok(())
}

pub fn move_chars(ed: &mut Editor, n: i64) -> CmdResult {
    let t = &ed.cur().text;
    let mut p = t.point();
    for _ in 0..n.unsigned_abs() {
        if n > 0 {
            if p >= t.point_max() {
                ed.set_point(p);
                return Err(CmdError::user("End of buffer"));
            }
            p = t.next_char_pos(p);
        } else {
            if p == t.point_min() {
                ed.set_point(p);
                // In the minibuffer the prompt is before the input, and point
                // just stays at the input's start.
                if ed.current == ed.minibuffer {
                    return Ok(());
                }
                return Err(CmdError::user("Beginning of buffer"));
            }
            p = t.prev_char_pos(p);
        }
    }
    ed.set_point(p);
    Ok(())
}

pub fn set_goal_column(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let goal = if arg.is_none() {
        let tab_width = ed.get::<s::TabWidth>().max(1) as usize;
        let col = layout::current_column(&ed.cur().text, ed.point(), tab_width);
        ed.message(format!(
            "Goal column {col} (use C-x C-n with an arg to unset it)"
        ));
        col as i64
    } else {
        ed.message("No goal column");
        -1
    };
    ed.set_setting(
        crate::settings::SettingId::GoalColumn,
        crate::settings::Value::Int(goal),
    );
    Ok(())
}

pub fn next_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    line_move(ed, count(arg))
}

pub fn previous_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    line_move(ed, -count(arg))
}

/// `line-move` with `line-move-visual`: moves by screen lines, keeping
/// the goal column across consecutive vertical motion.
pub fn line_move(ed: &mut Editor, n: i64) -> CmdResult {
    if n < 0
        && ed.current == ed.minibuffer
        && ed.mini.as_ref().is_some_and(|m| m.prompt_point.is_some())
    {
        return Err(CmdError::user("Beginning of buffer"));
    }
    if n == 0 {
        return Ok(());
    }
    if n > 0 && ed.get::<s::NextLineAddNewlines>() && n == 1 {
        let pt = ed.point();
        let eol = ed.cur().text.line_limit(pt);
        if eol == ed.text_len() {
            ed.set_point(eol);
            return ed.insert("\n");
        }
    }
    let w = ed.selected;
    let (width, _) = crate::display::text_area(ed, w);
    let mut p = crate::display::params(ed, w, width);
    // Batch Emacs has no screen edge to wrap at. Still use the display
    // rows so folds, tabs and wide characters take their usual widths.
    if ed.options.batch_display {
        p.width = isize::MAX as usize;
        p.long_line = 0;
    }
    let pt = ed.point();
    let text = &ed.cur().text;
    // `line-move` moves by display lines even when they're truncated,
    // unless the window is scrolled sideways (`line-move-1`).
    let fixed = ed
        .cur()
        .rectangle_column
        .or_else(|| usize::try_from(ed.get::<s::GoalColumn>()).ok());
    let logical = fixed.is_some() || (p.truncate && p.hscroll > 0);
    // In a batch frame the goal is a physical column, even when
    // C-e on a folded heading left point on the last hidden line.
    let batch_folds = ed.options.batch_display && !p.folds.is_empty();
    let continuing = matches!(ed.last_command, Some("next-line" | "previous-line"));
    let goal = match fixed.or(ed.goal_column.filter(|_| continuing)) {
        Some(g) => g,
        _ => {
            let g = if logical || batch_folds {
                layout::current_column(text, pt, p.tab_width)
            } else {
                let (row, _, _) = layout::row_of(text, pt, &p);
                layout::col_in_row(&row, pt)
            };
            if ed.get::<s::TrackEol>() && text.line_limit(pt) == pt {
                usize::MAX
            } else {
                g
            }
        }
    };
    ed.goal_column = Some(goal);
    let text = &ed.cur().text;
    let (new, moved) = if logical {
        logical_line_move(text, pt, n, goal, p.tab_width)
    } else if batch_folds {
        // Skip hidden lines, then stop at the heading's end even
        // when the goal would be beyond its ellipsis.
        let (bol, moved) = layout::vertical_motion(text, pt, n, 0, &p);
        (
            layout::move_to_column(text, bol, goal, p.tab_width).0,
            moved,
        )
    } else {
        layout::vertical_motion(text, pt, n, goal, &p)
    };
    if moved != n {
        // Couldn't move all the way. Going down, `vertical-motion` stops at
        // the end of the buffer; going up, at the goal column of the first
        // line it reached. Then `next-line` signals.
        let len = text.point_max();
        ed.set_point(if n > 0 { len } else { new });
        return Err(CmdError::user(if n > 0 {
            "End of buffer"
        } else {
            "Beginning of buffer"
        }));
    }
    let virtual_column = ed.cur().rectangle_mark
        && goal != usize::MAX
        && goal <= 1_000_000
        && new == text.line_limit(new)
        && layout::current_column(text, new, p.tab_width) < goal;
    ed.set_point(new);
    if virtual_column {
        ed.cur_mut().rectangle_column = Some(goal);
    }
    Ok(())
}

/// Moves `n` logical lines to display column `goal` (`line-move-1`).
fn logical_line_move(t: &Text, pt: usize, n: i64, goal: usize, tab_width: usize) -> (usize, i64) {
    let line = t.line_of(pt) as i64;
    let target = (line + n).clamp(
        t.line_of(t.point_min()) as i64,
        t.line_of(t.point_max()) as i64,
    );
    let bol = t.line_start(target as usize);
    let (pos, _) = layout::move_to_column(t, bol, goal, tab_width);
    (pos, target - line)
}

pub fn move_beginning_of_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = count(arg);
    if n == 1
        && ed.current == ed.minibuffer
        && ed.mini.as_ref().is_some_and(|m| m.prompt_point.is_some())
    {
        goto_bob(ed);
        return Ok(());
    }
    if n != 1 {
        forward_line(ed, n - 1);
    }
    // The visible line's start, before any hidden text it shows as `...`.
    let pt = ed.point();
    let folds = crate::commands::outline::line_joins(ed.cur());
    let bol = crate::display::layout::vis_bol_in(&ed.cur().text, pt, &folds);
    ed.set_point(bol);
    Ok(())
}

pub fn move_end_of_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = count(arg);
    if n != 1 && forward_line(ed, n - 1) != 0 && n < 1 {
        return Ok(());
    }
    // The visible line's end, past any hidden text it shows as `...`.
    let pt = ed.point();
    let folds = crate::commands::outline::line_joins(ed.cur());
    let eol = crate::display::layout::vis_eol_in(&ed.cur().text, pt, &folds);
    ed.set_point(eol);
    Ok(())
}

/// `forward-line`: moves to the start of the line `n` lines away. Returns
/// the shortfall, as Emacs does (counting a partial last line).
pub fn forward_line(ed: &mut Editor, n: i64) -> i64 {
    let t = &ed.cur().text;
    let pt = t.point();
    let line = t.line_of(pt) as i64;
    let last = t.line_of(t.point_max()) as i64;
    if n > 0 {
        let target = line + n;
        if target <= last {
            let p = t.line_start(target as usize);
            ed.set_point(p);
            return 0;
        }
        // Going past the end: a non-empty last line counts as a line moved.
        let len = t.point_max();
        let crossed = last - line;
        let extra = if pt < len && t.line_beginning(len) != len {
            1
        } else {
            0
        };
        ed.set_point(len);
        n - crossed - extra
    } else {
        let target = line + n;
        let first = t.line_of(t.point_min()) as i64;
        if target < first {
            ed.set_point(t.point_min());
            return target - first;
        }
        let p = t.line_start(target as usize);
        ed.set_point(p);
        0
    }
}

// ----------------------------------------------------------------
// Words.

/// The ASCII punctuation text mode counts as word characters: `$`, `%`
/// and the apostrophe.
pub const TEXT_WORD_PUNCT: &str = "$%'";

/// Word-constituent characters in text mode (Emacs's standard syntax
/// table, plus text mode's apostrophe).
pub fn is_word_char(c: char) -> bool {
    is_word_char_in(c, TEXT_WORD_PUNCT)
}

/// Word-constituent characters in a mode whose word punctuation is
/// `punct`: ASCII letters and digits, that punctuation, and non-ASCII
/// characters other than spaces, punctuation and symbols.
pub fn is_word_char_in(c: char, punct: &str) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || punct.contains(c);
    }
    if c.is_whitespace() || c.is_alphanumeric() || is_combining(c) {
        return !c.is_whitespace();
    }
    !matches!(c as u32,
        0xa1..=0xbf | 0xd7 | 0xf7 | 0x2000..=0x206f | 0x20a0..=0x20cf | 0x2100..=0x214f
        | 0x2190..=0x23ff | 0x2500..=0x25ff | 0x3000..=0x303f | 0xff01..=0xff0f
        | 0xff1a..=0xff20 | 0xff3b..=0xff40 | 0xff5b..=0xff65 | 0xfe30..=0xfe4f)
}

fn is_combining(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x20d0..=0x20ff | 0xfe20..=0xfe2f)
}

/// A coarse script class: Emacs ends a word where the script changes.
fn script(c: char) -> u8 {
    match c as u32 {
        0x3040..=0x309f => 1,                                       // Hiragana
        0x30a0..=0x30ff | 0x31f0..=0x31ff => 2,                     // Katakana
        0x4e00..=0x9fff | 0x3400..=0x4dbf | 0x20000..=0x2ffff => 3, // Han
        0xac00..=0xd7af | 0x1100..=0x11ff => 4,                     // Hangul
        0x0e00..=0x0e7f => 5,                                       // Thai
        0x2600..=0x27bf | 0x1f000..=0x1faff => 6,                   // Emoji and symbols
        0x0370..=0x03ff => 7,                                       // Greek
        0x0400..=0x04ff => 8,                                       // Cyrillic
        _ => 0,
    }
}

/// Han, Hiragana and Katakana join across a newline without a blank.
pub(super) fn joins_without_space(c: char) -> bool {
    matches!(script(c), 1..=3)
}

/// `forward-word`: moves over `n` words; returns false if it hit a buffer
/// edge first (point stays there).
pub fn forward_word(t: &Text, pos: usize, n: i64) -> (usize, bool) {
    forward_word_in(t, pos, n, TEXT_WORD_PUNCT)
}

/// [`forward_word`] with a mode's word punctuation.
pub fn forward_word_in(t: &Text, pos: usize, n: i64, punct: &str) -> (usize, bool) {
    scan_words(t, pos, n, |_, c| is_word_char_in(c, punct))
}

fn scan_words(
    t: &Text,
    mut pos: usize,
    n: i64,
    word: impl Fn(usize, char) -> bool,
) -> (usize, bool) {
    let mut count = n;
    while count > 0 {
        // Skip non-word characters, then the word.
        let mut chars = t
            .chars_from(pos)
            .take_while(|&(at, _)| at < t.point_max())
            .skip_while(|&(at, c)| !word(at, c));
        let Some((at, first)) = chars.next() else {
            return (t.point_max(), false);
        };
        let sc = script(first);
        pos = at + first.len_utf8();
        for (at, c) in chars {
            if !word(at, c) || (script(c) != sc && !is_combining(c)) {
                break;
            }
            pos = at + c.len_utf8();
        }
        count -= 1;
    }
    while count < 0 {
        let mut chars = t
            .chars_before(pos)
            .take_while(|&(at, _)| at >= t.point_min())
            .skip_while(|&(at, c)| !word(at, c));
        let Some((at, first)) = chars.next() else {
            return (t.point_min(), false);
        };
        let sc = script(first);
        pos = at;
        for (at, c) in chars {
            if !word(at, c) || (script(c) != sc && !is_combining(c)) {
                break;
            }
            pos = at;
        }
        count += 1;
    }
    (pos, true)
}

pub fn forward_word_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_word(ed, count(arg))
}

pub fn backward_word_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_word(ed, -count(arg))
}

fn move_word(ed: &mut Editor, n: i64) -> CmdResult {
    if let Some(scan) = ed.mini_scan()
        && scan.point < scan.input
    {
        let (p, _) = forward_word_in(&scan.text, scan.point, n, ed.word_punct());
        scan.set_point(ed, p.min(scan.input));
    } else if ed.cur().mode.lang() == Some(noel_syntax::Lang::Mhtml) {
        ed.scan_page_syntax();
        let (p, _) = scan_words(&ed.cur().text, ed.point(), n, |at, c| {
            ed.cur()
                .word_mode_at(at)
                .is_some_and(|mode| is_word_char_in(c, mode.word_punct()))
        });
        ed.set_point(p);
    } else {
        let (p, _) = forward_word_in(&ed.cur().text, ed.point(), n, ed.word_punct());
        ed.set_point(p);
    }
    Ok(())
}

pub fn back_to_indentation(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let pt = ed.point();
    if pt == 0
        && let Some(scan) = ed.mini_scan()
        && scan.point < scan.input
    {
        let bol = scan.text.line_beginning(scan.point);
        let p = skip_whitespace(&scan.text, bol, scan.text.line_limit(scan.point));
        scan.set_point(ed, p);
        return Ok(());
    }
    let t = &ed.cur().text;
    let p = skip_whitespace(t, t.line_beginning(pt), t.line_limit(pt));
    ed.set_point(p);
    Ok(())
}

/// Skips spaces and tabs from `pos`, not past `limit`.
pub fn skip_whitespace(t: &Text, mut pos: usize, limit: usize) -> usize {
    while pos < limit && matches!(t.char_at(pos), Some(' ' | '\t')) {
        pos += 1;
    }
    pos
}

// ----------------------------------------------------------------
// Paragraphs (Emacs's paragraphs.el, with text mode's defaults: a
// paragraph separator is a line of only spaces, tabs and form feeds; a
// paragraph starts after one or at a form feed).

/// What separates paragraphs in a mode besides text mode's blank lines:
/// its `paragraph-separate` and `paragraph-start`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Paragraphs {
    /// Text mode's defaults, which most modes keep.
    #[default]
    Text,
    /// c-ts-common's, in the modes that set their comments up with it: a
    /// line of only a comment marker, `//` or stars, separates too, so a
    /// comment's paragraphs are apart as text's are.
    CComments,
    /// sh-mode's: a `#!/` line separates too.
    Shell,
    /// Ruby and SQL separate on empty lines and leading form feeds.
    EmptyLines,
    /// Markdown's while `M-q` fills a paragraph as text: a line that
    /// starts with `<!--` starts one, as a line that starts a comment
    /// does in any mode with comments whose `M-q` fills as text.
    HtmlComments,
    /// SGML/HTML's (`html-ts-mode`, `mhtml-ts-mode`): a start or end tag
    /// begins a paragraph, and one by itself on a line separates paragraphs.
    Html,
}

impl Paragraphs {
    /// A comment command inside an mhtml script switches the buffer
    /// to the C comment paragraph rules, even after leaving the script.
    pub(super) fn for_motion(ed: &Editor) -> Paragraphs {
        if ed.cur().script_comment_breaks {
            Paragraphs::CComments
        } else {
            Paragraphs::of(ed.cur().mode)
        }
    }

    /// The paragraphs of a buffer in `mode`.
    pub fn of(mode: crate::buffer::Mode) -> Paragraphs {
        use noel_syntax::Lang::*;
        match mode.lang() {
            Some(
                C | Cpp | CSharp | Dart | Scala | Java | Kotlin | Php | Rust | JavaScript
                | TypeScript | Tsx | Go | GoMod | Swift | Scss | Prisma | Gleam | Odin | Glsl
                | Wgsl | Cue,
            ) => Paragraphs::CComments,
            Some(Bash | Fish | Nu) => Paragraphs::Shell,
            Some(Ruby | Sql) => Paragraphs::EmptyLines,
            Some(Html | Mhtml | Xml | Astro | Erb | Vue | Svelte | Heex) => Paragraphs::Html,
            _ => Paragraphs::Text,
        }
    }

    /// Whether the line starting at `bol` separates paragraphs (blank or
    /// matching the mode's `paragraph-separate`).
    pub fn is_separator(self, t: &Text, bol: usize) -> bool {
        if matches!(self, Paragraphs::Shell | Paragraphs::EmptyLines) {
            return looking_at_separator(t, bol, self);
        }
        let eol = t.line_limit(bol);
        skip_whitespace(t, bol, eol) == eol || self.separates(t, bol)
    }

    /// Whether the text from `pos` to the end of its line is the mode's
    /// own separator.
    fn separates(self, t: &Text, pos: usize) -> bool {
        match self {
            Paragraphs::Text | Paragraphs::HtmlComments => false,
            // A tag that a line ends after: the line it starts on, when
            // it runs over several.
            Paragraphs::Html => {
                let m = skip_whitespace(t, pos, t.line_limit(pos));
                sgml_tag_end(t, m).is_some_and(|end| t.line_limit(end) == end)
            }
            // `\s-*\(//+\|\**\)\s-*$`, less the blank line.
            Paragraphs::CComments => {
                let eol = t.line_limit(pos);
                let m = skip_whitespace(t, pos, eol);
                let mut p = m;
                if t.starts_with_at(p, "//") {
                    while p < eol && t.byte_at(p) == Some(b'/') {
                        p += 1;
                    }
                } else {
                    while p < eol && t.byte_at(p) == Some(b'*') {
                        p += 1;
                    }
                }
                p > m && skip_whitespace(t, p, eol) == eol
            }
            Paragraphs::Shell => t.starts_with_at(pos, "#!/"),
            Paragraphs::EmptyLines => {
                t.char_at(pos) == Some('\x0c') && pos == t.line_beginning(pos)
            }
        }
    }
}

/// The end of the SGML tag at `pos`, as sgml-mode's `paragraph-start` has
/// one: `<` or `</`, then nothing or a name and attributes, then `>`. The
/// attributes are any text without `/`, `<` or `>`, and quoted strings
/// with anything in them, so the tag may run over several lines.
pub(super) fn sgml_tag_end(t: &Text, pos: usize) -> Option<usize> {
    if t.byte_at(pos) != Some(b'<') {
        return None;
    }
    let mut p = pos + 1;
    if t.byte_at(p) == Some(b'/') {
        p += 1;
    }
    if t.byte_at(p) == Some(b'>') {
        return Some(p + 1);
    }
    // `sgml-name-re`: `[_:[:alpha:]][-_.:[:alnum:]]*`
    let name = |c: char| matches!(c, '_' | ':' | '-' | '.') || c.is_alphanumeric();
    let first = t.char_at(p)?;
    if !(first == '_' || first == ':' || first.is_alphabetic()) {
        return None;
    }
    p += first.len_utf8();
    while let Some(c) = t.char_at(p).filter(|&c| name(c)) {
        p += c.len_utf8();
    }
    // `sgml-attrs-re`: what follows the name is neither a quote nor a
    // character a name could go on with.
    if matches!(t.char_at(p)?, '"' | '\'') {
        return None;
    }
    loop {
        let c = t.char_at(p)?;
        p += c.len_utf8();
        match c {
            '>' => return Some(p),
            '/' | '<' => return None,
            '"' | '\'' => loop {
                let ch = t.char_at(p)?;
                p += ch.len_utf8();
                if ch == c {
                    break;
                }
            },
            _ => {}
        }
    }
}

fn blank_to_eol(t: &Text, pos: usize) -> bool {
    let eol = t.line_limit(pos);
    t.chars_from(pos)
        .take_while(|(p, _)| *p < eol)
        .all(|(_, c)| matches!(c, ' ' | '\t' | '\x0c'))
}

fn line_is_separator(t: &Text, bol: usize, style: Paragraphs) -> bool {
    looking_at_separator(t, bol, style)
}

/// `^[ \t]*\(\f\|[ \t]*$\|[ \t\f]*$\)`: the line is a paragraph start or
/// separator.
fn line_starts_paragraph(t: &Text, bol: usize, style: Paragraphs, limit: usize) -> bool {
    let p = skip_whitespace(t, bol, t.line_limit(bol));
    if t.char_at(p) == Some('\x0c') {
        return true;
    }
    if style == Paragraphs::Html {
        return blank_to_eol(t, p) || sgml_tag_end(t, p).is_some_and(|end| end <= limit);
    }
    (style == Paragraphs::HtmlComments && t.starts_with_at(p, "<!--"))
        || line_is_separator(t, bol, style)
}

/// Whether the text from `pos` to the end of its line is only spaces,
/// tabs and form feeds (`looking-at paragraph-separate`), or the mode's
/// own separator.
fn looking_at_separator(t: &Text, pos: usize, style: Paragraphs) -> bool {
    // These modes keep lines containing only spaces in the paragraph.
    if matches!(style, Paragraphs::Shell | Paragraphs::EmptyLines) {
        return t.line_limit(pos) == pos || style.separates(t, pos);
    }
    blank_to_eol(t, pos) || style.separates(t, pos)
}

/// `forward-paragraph` with text mode's paragraphs.
pub fn forward_paragraph(t: &Text, pos: usize, arg: i64) -> usize {
    forward_paragraph_in(t, pos, arg, Paragraphs::Text)
}

/// `forward-paragraph`, by a mode's paragraphs.
pub fn forward_paragraph_in(t: &Text, mut pos: usize, mut arg: i64, style: Paragraphs) -> usize {
    while arg < 0 && pos > t.point_min() {
        // Right after an empty line: that line is the boundary.
        if !looking_at_separator(t, pos, style)
            && t.char_before(pos) == Some('\n')
            && t.line_beginning(pos - 1) == pos - 1
        {
            pos -= 1;
            arg += 1;
            continue;
        }
        // Back to the last non-separator line before point.
        let mut b = t.line_beginning(t.prev_char_pos(pos));
        while b > t.point_min() && line_is_separator(t, b, style) {
            b = t.line_beginning(b - 1);
        }
        if b == t.point_min() {
            pos = t.point_min();
            break;
        }
        arg += 1;
        // The nearest separator or paragraph-start line at or above it.
        // A backward search cannot match an SGML tag whose closing
        // bracket is on a line beyond the one where the search began.
        let limit = t.line_limit(b);
        let mut l = b;
        let found = loop {
            if line_starts_paragraph(t, l, style, limit) {
                break Some(l);
            }
            if l == t.point_min() {
                break None;
            }
            l = t.line_beginning(l - 1);
        };
        let Some(l) = found else {
            pos = t.point_min();
            continue;
        };
        // Forward over separators to the paragraph, then to the end of the
        // line before it; if that line has whitespace, the paragraph's
        // start instead.
        let mut q = l;
        while q < t.point_max() && line_is_separator(t, q, style) {
            let e = t.line_limit(q);
            if e >= t.point_max() {
                q = t.point_max();
                break;
            }
            q = e + 1;
        }
        if q == t.point_min() {
            pos = t.point_min();
            continue;
        }
        let prev_eol = t.line_limit(t.line_beginning(q - 1));
        pos = if prev_eol > t.line_beginning(prev_eol) {
            q.min(t.point_max())
        } else {
            prev_eol
        };
    }
    while arg > 0 && pos < t.point_max() {
        // Skip separator lines.
        let mut bol = t.line_beginning(pos);
        while bol < t.point_max() && line_is_separator(t, bol, style) {
            let e = t.line_limit(bol);
            if e >= t.point_max() {
                return t.point_max();
            }
            bol = e + 1;
        }
        arg -= 1;
        // Find the next paragraph start or separator line.
        let e = t.line_limit(bol);
        if e >= t.point_max() {
            return t.point_max();
        }
        let mut b = e + 1;
        loop {
            if b >= t.point_max() {
                pos = t.point_max();
                break;
            }
            if line_starts_paragraph(t, b, style, t.point_max()) {
                pos = b;
                break;
            }
            let e = t.line_limit(b);
            if e >= t.point_max() {
                pos = t.point_max();
                break;
            }
            b = e + 1;
        }
    }
    pos
}

pub fn forward_paragraph_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_paragraph(ed, count(arg))
}

pub fn backward_paragraph_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_paragraph(ed, -count(arg))
}

fn move_paragraph(ed: &mut Editor, n: i64) -> CmdResult {
    let style = Paragraphs::for_motion(ed);
    if ed.current == ed.minibuffer
        && ed.point() == 0
        && let Some(scan) = ed.mini_scan()
    {
        scan.set_point(ed, forward_paragraph_in(&scan.text, scan.point, n, style));
    } else {
        let p = forward_paragraph_in(&ed.cur().text, ed.point(), n, style);
        ed.set_point(p);
    }
    Ok(())
}

/// `end-of-paragraph-text`.
fn end_of_paragraph_text(t: &Text, pos: usize, style: Paragraphs) -> usize {
    let mut p = forward_paragraph_in(t, pos, 1, style);
    if p > t.point_min() && t.char_before(p) == Some('\n') {
        p -= 1;
    }
    if p <= pos {
        let q = t.clip(t.next_char_pos(pos));
        if q < t.point_max() {
            return end_of_paragraph_text(t, q, style);
        }
        return q;
    }
    p
}

/// `start-of-paragraph-text`.
fn start_of_paragraph_text(t: &Text, pos: usize, style: Paragraphs) -> usize {
    let np = forward_paragraph_in(t, pos, -1, style);
    let mut p = np;
    while p < t.point_max() && matches!(t.char_at(p), Some(' ' | '\t' | '\n')) {
        p += 1;
    }
    if p >= pos && np < pos {
        if np > t.point_min() {
            return start_of_paragraph_text(t, np, style);
        }
        return np;
    }
    p
}

pub(super) fn sentence_punctuation(c: char, html: bool) -> bool {
    matches!(c, '.' | '?' | '!') || (!html && matches!(c, '…' | '‽'))
}

pub(super) fn sentence_closer(c: char, html: bool) -> bool {
    matches!(c, ']' | '"' | '\'' | '”' | ')' | '}') || (!html && matches!(c, '’' | '»' | '›'))
}

/// Matches the default `sentence-end` regexp at `pos`, returning the end
/// of the match (including trailing whitespace). With `double`
/// (`sentence-end-double-space`), a sentence ends at a line's end, or with
/// two spaces or a tab after it; without, with one space or tab.
fn sentence_end_at(t: &Text, pos: usize, double: bool, html: bool) -> Option<usize> {
    let c = t.char_at(pos)?;
    let mut p;
    // `sentence-end-without-space`, whatever the mode's base is.
    if matches!(c, '。' | '．' | '？' | '！') {
        p = pos;
        while let Some(c) = t.char_at(p) {
            if !matches!(c, '。' | '．' | '？' | '！') {
                break;
            }
            p += c.len_utf8();
        }
    } else if sentence_punctuation(c, html) {
        p = pos + c.len_utf8();
        while let Some(c) = t.char_at(p) {
            // html-mode's base has fewer closers than the default's.
            if !sentence_closer(c, html) {
                break;
            }
            p += c.len_utf8();
        }
        // `html-mode` sets `sentence-end-base` to `[.?!][]"'”)}]*\(<[^>]*>\)*`.
        if html {
            while t.byte_at(p) == Some(b'<') {
                let mut q = p + 1;
                while let Some(ch) = t.char_at(q) {
                    q += ch.len_utf8();
                    if ch == '>' {
                        p = q;
                        break;
                    }
                }
                if p != q {
                    break;
                }
            }
        }
        let nb = |c: Option<char>| matches!(c, Some(' ' | '\u{a0}'));
        let eol = |q: usize| matches!(t.char_at(q), None | Some('\n'));
        let c1 = t.char_at(p);
        if eol(p) {
        } else if (!double || eol(p + c1.map_or(0, char::len_utf8))) && nb(c1) {
            // One space: enough without `sentence-end-double-space`, else
            // only at the line's end.
            p += c1.unwrap().len_utf8();
        } else if c1 == Some('\t') {
            p += 1;
        } else if nb(c1) && nb(t.char_at(p + c1.unwrap().len_utf8())) {
            p += c1.unwrap().len_utf8();
            p += t.char_at(p).unwrap().len_utf8();
        } else {
            return None;
        }
    } else {
        return None;
    }
    while let Some(c) = t.char_at(p) {
        if !matches!(c, ' ' | '\u{a0}' | '\t' | '\n') {
            break;
        }
        p += c.len_utf8();
    }
    Some(p)
}

/// `forward-sentence` over prose with a mode's paragraphs, where the
/// end of the text is no error.
pub fn forward_sentence(t: &Text, pos: usize, arg: i64, double: bool, style: Paragraphs) -> usize {
    forward_sentence_checked(t, pos, arg, double, style, style == Paragraphs::Html).0
}

fn forward_sentence_checked(
    t: &Text,
    mut pos: usize,
    mut arg: i64,
    double: bool,
    style: Paragraphs,
    html: bool,
) -> (usize, Option<&'static str>) {
    while arg < 0 {
        let par_text_beg = start_of_paragraph_text(t, pos, style);
        let par_beg = t.line_beginning(par_text_beg);
        if par_beg > pos {
            return (pos, Some("Invalid search bound (wrong side of point)"));
        }
        // The last two sentence ends before point, as `re-search-backward`
        // finds them: the nearest match starting before point that ends
        // at or before point.
        let mut found = None;
        let mut q = pos;
        let mut matches_seen = 0;
        while q > par_beg {
            q = t.prev_char_pos(q);
            if let Some(e) = sentence_end_at(t, q, double, html)
                && e <= pos
            {
                matches_seen += 1;
                if e < pos || matches_seen == 2 {
                    found = Some(e);
                    break;
                }
            }
        }
        pos = found.unwrap_or(par_text_beg);
        arg += 1;
    }
    while arg > 0 {
        if pos == t.point_max() && t.char_before(pos) != Some('\n') {
            return (pos, Some("End of buffer"));
        }
        let par_end = end_of_paragraph_text(t, pos, style);
        let mut q = pos;
        let mut found = None;
        while q < par_end {
            if let Some(e) = sentence_end_at(t, q, double, html)
                && e <= par_end.max(q)
            {
                found = Some(e.min(par_end.max(e)));
                break;
            }
            q = t.next_char_pos(q);
        }
        match found {
            Some(mut e) => {
                while e > 0 && matches!(t.char_before(e), Some(' ' | '\t' | '\n')) {
                    e -= 1;
                }
                pos = e;
            }
            None => pos = par_end,
        }
        arg -= 1;
    }
    (pos, None)
}

pub fn forward_sentence_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_sentence(ed, count(arg))
}

pub fn backward_sentence_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_sentence(ed, -count(arg))
}

fn move_sentence(ed: &mut Editor, n: i64) -> CmdResult {
    let pt = ed.point();
    if ed.cur().mode.treesit()
        && ed.cur().mode.lang() == Some(noel_syntax::Lang::Python)
        && let Some(p) = ed.structure().python_forward_block(pt, n)
    {
        ed.set_point(p);
        return Ok(());
    }
    if let Some(p) = ed.structure().forward_sentence(pt, n) {
        ed.set_point(p);
        return Ok(());
    }
    let double = ed.get::<s::SentenceEndDoubleSpace>();
    let mut style = Paragraphs::of(ed.cur().mode);
    if pt == 0
        && let Some(scan) = ed.mini_scan()
    {
        let (p, err) = forward_sentence_checked(&scan.text, scan.point, n, double, style, false);
        scan.set_point(ed, p);
        return err.map_or(Ok(()), |msg| Err(CmdError::user(msg)));
    }
    let html = style == Paragraphs::Html;
    // In a script comment the comment commands set up C-style
    // paragraphs. The sentence ending still includes HTML tags.
    if ed.cur().script_comment_breaks && ed.lang_at(pt) == Some(noel_syntax::Lang::JavaScript) {
        style = Paragraphs::CComments;
    }
    let (p, err) = forward_sentence_checked(&ed.cur().text, pt, n, double, style, html);
    ed.set_point(p);
    if let Some(msg) = err {
        return Err(CmdError::user(msg));
    }
    Ok(())
}

// ----------------------------------------------------------------
// The buffer.

pub fn beginning_of_buffer(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if !arg.is_raw() && !ed.region_active() {
        let pt = ed.point();
        ed.push_mark(pt, false, false);
    }
    let t = &ed.cur().text;
    let base = t.char_index(t.point_min()) as i64;
    let size = t.char_index(t.point_max()) as i64 - base;
    if arg.is_num() || arg == PrefixArg::Minus {
        let ci = base + 1 + size * arg.count() / 10;
        let p = t.pos_of_char_index(ci.max(0) as usize);
        ed.set_point(p);
        forward_line(ed, 1);
    } else {
        goto_bob(ed);
    }
    Ok(())
}

/// Move to the beginning of the accessible buffer, including the prompt
/// when a command moves over the minibuffer's input field boundary.
pub(super) fn goto_bob(ed: &mut Editor) {
    ed.set_point(0);
    if ed.current == ed.minibuffer
        && ed.cur().text.point_min() == 0
        && let Some(m) = &mut ed.mini
        && !m.prompt.is_empty()
    {
        m.prompt_point = Some(0);
    }
}

pub fn end_of_buffer(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if !arg.is_raw() && !ed.region_active() {
        let pt = ed.point();
        ed.push_mark(pt, false, false);
    }
    let t = &ed.cur().text;
    let base = t.char_index(t.point_min()) as i64;
    let size = t.char_index(t.point_max()) as i64 - base;
    if arg.is_num() || arg == PrefixArg::Minus {
        let ci = base + size - size * arg.count() / 10;
        let p = t.pos_of_char_index(ci.max(0) as usize);
        ed.set_point(p);
        forward_line(ed, 1);
    } else {
        let len = t.point_max();
        ed.set_point(len);
        // If the end isn't on screen, recenter it 3 lines from the bottom.
        let w = ed.selected;
        if ed.win(w).buffer == ed.current && !window_shows(ed, w, len) {
            crate::commands::scroll::recenter(ed, Some(-3));
        }
    }
    Ok(())
}

/// Whether window `w` would show `pos` (`pos-visible-in-window-p`), never
/// with [`batch_display`](crate::editor::Options::batch_display).
pub fn pos_visible(ed: &mut Editor, w: crate::window::WindowId, pos: usize) -> bool {
    !ed.options.batch_display && window_shows(ed, w, pos)
}

/// Whether window `w` shows `pos`, laying it out as redisplay would
/// (`pos-visible-in-window-p`).
pub fn window_shows(ed: &mut Editor, w: crate::window::WindowId, pos: usize) -> bool {
    let (width, height) = crate::display::text_area(ed, w);
    let p = crate::display::params(ed, w, width);
    let b = ed.win(w).buffer;
    let start = ed.window_start(w);
    let text = &ed.buf(b).text;
    let rows = layout::rows_from(text, start, height, &p);
    crate::display::point_row(&rows, pos, text.point_max()).is_some()
}

pub fn goto_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    // A line given as a numeric argument leaves the mark alone: in the
    // oracle Emacs, `goto-line-read-args` then returns just the line, so
    // the `t` its interactive spec appends lands in RELATIVE instead of
    // INTERACTIVE, which is what pushes the mark.
    let numeric = arg.is_num() || arg == PrefixArg::Minus;
    let line = if numeric {
        arg.count()
    } else {
        let pt = ed.point();
        let cur_line = ed.cur().text.line_of(pt) + 1;
        let at_point = number_at_point(&ed.cur().text, pt);
        let prompt = match at_point {
            Some(n) => format!("Goto line (default {n}): "),
            None => "Goto line: ".to_string(),
        };
        let mut defaults: Vec<String> = Vec::new();
        if let Some(n) = at_point {
            defaults.push(n.to_string());
        }
        defaults.push(cur_line.to_string());
        loop {
            let opts = crate::minibuffer::ReadOpts {
                history: Some(HistKind::Minibuffer),
                defaults: defaults.clone(),
                ..Default::default()
            };
            let s = ed.read_from_minibuffer(&prompt, opts)?;
            let s = s.trim();
            if s.is_empty() {
                if let Some(n) = at_point {
                    break n;
                }
            } else if let Ok(n) = s.parse::<i64>() {
                break n;
            }
            ed.message("Please enter a number.");
        }
    };
    if !numeric && !ed.region_active() {
        let pt = ed.point();
        ed.push_mark(pt, false, false);
    }
    if numeric {
        ed.set_point(ed.point_min());
        forward_line(ed, line.saturating_sub(1));
    } else {
        // A line typed at the prompt is absolute. Reveal a hidden
        // destination, keeping the restriction for accessible lines.
        let t = &ed.cur().text;
        let target = t.line_start(line.saturating_sub(1).max(0) as usize);
        if t.clip(target) != target {
            ed.cur_mut().text.widen();
        }
        ed.set_point(target);
    }
    Ok(())
}

/// The decimal number at point, for `goto-line`'s default.
fn number_at_point(t: &Text, pt: usize) -> Option<i64> {
    let mut s = pt;
    while s > t.point_min() && t.char_before(s).is_some_and(|c| c.is_ascii_digit()) {
        s -= 1;
    }
    let mut e = s;
    while e < t.point_max() && t.char_at(e).is_some_and(|c| c.is_ascii_digit()) {
        e += 1;
    }
    if e > s && pt <= e {
        t.slice_string(s..e).parse().ok().filter(|n: &i64| *n >= 0)
    } else {
        None
    }
}

pub fn goto_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = if arg.is_num() {
        arg.count()
    } else {
        let pt = ed.point();
        let cur = number_at_point(&ed.cur().text, pt)
            .map_or(ed.cur().text.char_index(pt) + 1, |n| n as usize);
        let s = ed.read_string(
            &format!("Go to char (default {cur}): "),
            None,
            HistKind::Minibuffer,
        )?;
        if s.trim().is_empty() {
            cur as i64
        } else {
            s.trim()
                .parse()
                .map_err(|_| CmdError::user("Please enter a number."))?
        }
    };
    let idx = (n - 1).max(0) as usize;
    let p = ed.cur().text.pos_of_char_index(idx);
    ed.set_point(p);
    Ok(())
}

pub fn move_to_column_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let col = if arg.is_num() || arg == PrefixArg::Minus {
        arg.count()
    } else {
        let s = ed.read_string("Move to column: ", None, HistKind::Minibuffer)?;
        s.trim()
            .parse()
            .map_err(|_| CmdError::user("Please enter a number."))?
    };
    let pt = ed.point();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let (p, _) = layout::move_to_column(t, t.line_beginning(pt), col.max(0) as usize, tw);
    ed.set_point(p);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        let t = Text::from_str("don't stop, foo_bar 中文abc");
        assert_eq!(forward_word(&t, 0, 1), (5, true));
        assert_eq!(forward_word(&t, 5, 1), (10, true));
        assert_eq!(forward_word(&t, 10, 1), (15, true));
        assert_eq!(forward_word(&t, 15, 1), (19, true));
        assert_eq!(forward_word(&t, 19, 1).0, 26);
        assert_eq!(forward_word(&t, 26, 1).0, 29);
        assert_eq!(forward_word(&t, 29, 1), (29, false));
        assert_eq!(forward_word(&t, 10, -1), (6, true));
    }

    #[test]
    fn paragraphs() {
        let t = Text::from_str("a\nb\n\nc\nd\n\n\ne\n");
        assert_eq!(forward_paragraph(&t, 0, 1), 4);
        assert_eq!(forward_paragraph(&t, 4, 1), 9);
        assert_eq!(forward_paragraph(&t, 9, 1), 13);
        assert_eq!(forward_paragraph(&t, 13, -1), 10);
        assert_eq!(forward_paragraph(&t, 7, -1), 4);
        assert_eq!(forward_paragraph(&t, 2, -1), 0);
    }

    #[test]
    fn sentences() {
        let t = Text::from_str("One.  Two three.  Four\nfive.\n\nSix.");
        assert_eq!(forward_sentence(&t, 0, 1, true, Paragraphs::Text), 4);
        assert_eq!(forward_sentence(&t, 4, 1, true, Paragraphs::Text), 16);
        assert_eq!(forward_sentence(&t, 16, 1, true, Paragraphs::Text), 28);
        assert_eq!(forward_sentence(&t, 28, -1, true, Paragraphs::Text), 18);
        assert_eq!(forward_sentence(&t, 18, -1, true, Paragraphs::Text), 6);
    }
}
