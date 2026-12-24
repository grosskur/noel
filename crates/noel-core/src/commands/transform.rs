//! Case conversion, transposition, and cursor/region information commands.

use crate::command::{CmdError, CmdResult, PrefixArg};
use crate::commands::edit::newline;
use crate::commands::kill;
use crate::commands::motion::{self, forward_word_in, is_word_char_in};
use crate::display::layout::current_column;
use crate::editor::Editor;
use crate::key::KeyCode;
use crate::settings::s;
use noel_text::Text;

// ----------------------------------------------------------------
// Case.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Up,
    Down,
    Capitalize,
}

/// Changes the case of `range` the way Emacs's casefiddle does. For
/// capitalization, a character starts a word unless the previous one is a
/// word constituent; an apostrophe (word syntax with the prefix flag in
/// text mode) doesn't count at the start of a word.
pub fn casify(ed: &mut Editor, range: std::ops::Range<usize>, case: Case) -> CmdResult {
    let punct = ed.word_punct();
    let t = &ed.cur().text;
    let s = t.slice_string(range.clone());
    // Casing starts outside a word, so `M-c` in the middle of one
    // capitalizes from point.
    let mut inword = false;
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let was_inword = inword;
        match case {
            Case::Up => out.extend(c.to_uppercase()),
            Case::Down => out.extend(c.to_lowercase()),
            Case::Capitalize => {
                if was_inword {
                    out.extend(c.to_lowercase());
                } else {
                    out.extend(c.to_uppercase());
                }
            }
        }
        inword = is_word_char_in(c, punct) && (was_inword || c != '\'');
    }
    // Emacs's `casify_region` changes the text it is given in place, whether
    // or not the case differs: the buffer is modified, undo has it, and
    // markers inside the range keep their relative character position,
    // the mark and the ones of the mark ring. Undo has the old text and
    // then the new, with no note of the markers, so undoing leaves a
    // mark that was in the range or at its end at its start.
    if !range.is_empty() {
        let pt = ed.point();
        ed.replace_in_place(range.clone(), &out)?;
        let delta = out.len() as isize - s.len() as isize;
        let new_pt = if pt >= range.end {
            (pt as isize + delta) as usize
        } else {
            pt.min(range.start + out.len())
        };
        ed.set_point(new_pt);
    }
    Ok(())
}

fn casify_word(ed: &mut Editor, arg: PrefixArg, case: Case) -> CmdResult {
    let pt = ed.point();
    let (end, _) = forward_word_in(&ed.cur().text, pt, arg.count(), ed.word_punct());
    let r = pt.min(end)..pt.max(end);
    let len_before = ed.text_len();
    casify(ed, r, case)?;
    if end > pt {
        let delta = ed.text_len() as isize - len_before as isize;
        ed.set_point((end as isize + delta) as usize);
    } else {
        ed.set_point(pt);
    }
    Ok(())
}

pub fn upcase_word(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    casify_word(ed, arg, Case::Up)
}

pub fn downcase_word(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    casify_word(ed, arg, Case::Down)
}

pub fn capitalize_word(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    casify_word(ed, arg, Case::Capitalize)
}

fn casify_region(ed: &mut Editor, case: Case) -> CmdResult {
    let r = ed.region_or_error()?;
    let pt = ed.point();
    casify(ed, r, case)?;
    ed.set_point(pt.min(ed.text_len()));
    Ok(())
}

pub fn upcase_region(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    casify_region(ed, Case::Up)
}

pub fn downcase_region(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    casify_region(ed, Case::Down)
}

pub fn capitalize_region(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    casify_region(ed, Case::Capitalize)
}

// ----------------------------------------------------------------
// Transposing (Emacs's `transpose-subr`).

type Mover = fn(&mut Editor, i64) -> CmdResult;

fn mover_chars(ed: &mut Editor, n: i64) -> CmdResult {
    motion::move_chars(ed, n)
}

fn mover_words(ed: &mut Editor, n: i64) -> CmdResult {
    let (p, _) = forward_word_in(&ed.cur().text, ed.point(), n, ed.word_punct());
    ed.set_point(p);
    Ok(())
}

fn mover_lines(ed: &mut Editor, n: i64) -> CmdResult {
    if n > 0 {
        let mut short = motion::forward_line(ed, n);
        // An empty minibuffer still has a first line containing the prompt.
        if ed.char_before(ed.point()) != Some('\n')
            && !(ed.current == ed.minibuffer && ed.cur().is_empty())
        {
            short += 1;
        }
        if short > 0 {
            newline(ed, short as usize, false)?;
        }
    } else {
        motion::forward_line(ed, n);
    }
    Ok(())
}

/// Runs the mover `x`, then `-x`, returning both positions.
fn aux(ed: &mut Editor, mover: Mover, x: i64) -> Result<(usize, usize), CmdError> {
    mover(ed, x)?;
    let a = ed.point();
    mover(ed, -x)?;
    let b = ed.point();
    Ok((a, b))
}

fn transpose_subr_1(ed: &mut Editor, mut p1: (usize, usize), mut p2: (usize, usize)) -> CmdResult {
    if p1.0 > p1.1 {
        p1 = (p1.1, p1.0);
    }
    if p2.0 > p2.1 {
        p2 = (p2.1, p2.0);
    }
    if p1.0 > p2.0 {
        std::mem::swap(&mut p1, &mut p2);
    }
    if p1.1 > p2.0 {
        return Err(CmdError::user("Don’t have two things to transpose"));
    }
    // The same edits as Emacs's `transpose-subr-1`, so markers (the mark)
    // move the same way.
    let word2 = ed.slice(p2.0..p2.1);
    let len1 = p1.1 - p1.0;
    let len2 = word2.len();
    let b = ed.current;
    ed.check_supersession(b)?;
    let boundary = ed
        .cur_mut()
        .text
        .add_marker(p2.0, noel_text::Insertion::StayBefore);
    let r = (|| {
        let t = &mut ed.buf_mut(b).text;
        t.insert_before_markers(p1.1, &word2)?;
        let word1 = t.slice_string(p1.0..p1.0 + len1);
        t.delete(p1.0..p1.0 + len1)?;
        let bpos = t.marker_pos(boundary);
        t.insert(bpos, &word1)?;
        let at = bpos + len1;
        t.delete(at..at + len2)?;
        t.set_point(at);
        Ok::<(), noel_text::TextError>(())
    })();
    ed.cur_mut().text.remove_marker(boundary);
    r.map_err(|e| ed.text_error(b, e))
}

fn transpose_subr(ed: &mut Editor, mover: Mover, arg: i64) -> CmdResult {
    transpose_subr_with(ed, &|ed: &mut Editor, x: i64| aux(ed, mover, x), arg)
}

/// What a `transpose-subr` mover gives: the two ends of a thing.
pub type Aux<'a> = &'a dyn Fn(&mut Editor, i64) -> Result<(usize, usize), CmdError>;

/// `transpose-subr` with a SPECIAL mover that returns both ends itself.
pub fn transpose_subr_with(ed: &mut Editor, aux: Aux, arg: i64) -> CmdResult {
    if arg == 0 {
        // `save-excursion` keeps point in a marker across the edits.
        let pt = ed.point();
        let save = ed
            .cur_mut()
            .text
            .add_marker(pt, noel_text::Insertion::StayBefore);
        let r = (|| {
            let pos1 = aux(ed, 1)?;
            let m = ed
                .mark()
                .ok_or_else(|| CmdError::user("No mark set in this buffer"))?;
            ed.set_point(m);
            let pos2 = aux(ed, 1)?;
            transpose_subr_1(ed, pos1, pos2)
        })();
        let p = ed.cur().text.marker_pos(save);
        ed.cur_mut().text.remove_marker(save);
        ed.set_point(p);
        r?;
        return crate::commands::mark::exchange_point_and_mark(ed, PrefixArg::None);
    }
    if arg > 0 {
        let pos1 = aux(ed, -1)?;
        let pos2 = aux(ed, arg)?;
        // Point goes to the end of the second thing, as `(goto-char (car
        // pos2))`: the same character position, which things of
        // different lengths in bytes may have moved.
        let to = ed.cur().text.char_index(pos2.0);
        transpose_subr_1(ed, pos1, pos2)?;
        let to = ed.cur().text.pos_of_char_index(to);
        ed.set_point(to);
    } else {
        let pos1 = aux(ed, -1)?;
        ed.set_point(pos1.0);
        let pos2 = aux(ed, arg)?;
        // `(goto-char (+ (car pos2) (- (cdr pos1) (car pos1))))`, in
        // characters too.
        let t = &ed.cur().text;
        let to = t.char_index(pos2.0) + t.char_index(pos1.1).abs_diff(t.char_index(pos1.0));
        transpose_subr_1(ed, pos1, pos2)?;
        let to = ed.cur().text.pos_of_char_index(to);
        ed.set_point(to);
    }
    Ok(())
}

pub fn transpose_chars(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let pt = ed.point();
    let t = &ed.cur().text;
    if t.line_limit(pt) == pt && pt > t.point_min() {
        ed.set_point(t.prev_char_pos(pt));
    }
    transpose_subr(ed, mover_chars, arg.count())
}

pub fn transpose_words(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    transpose_subr(ed, mover_words, arg.count())
}

pub fn transpose_lines(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    // The first line includes the read-only prompt. The line motions
    // supply missing newlines before the exchange encounters it.
    if ed.current == ed.minibuffer && arg.count() > 0 && ed.cur().text.line_of(ed.point()) <= 1 {
        ed.set_point(ed.point());
        aux(ed, mover_lines, -1)?;
        aux(ed, mover_lines, arg.count())?;
        return Err(CmdError::user("Text is read-only"));
    }
    ed.barf_if_read_only()?;
    transpose_subr(ed, mover_lines, arg.count())
}

pub fn zap_to_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.check_recursive_minibuffer()?;
    let k = ed.read_key(Some("Zap to char: "))?;
    ed.record_command_history();
    let c = match k.code {
        KeyCode::Char(c) if k.mods.is_empty() => c,
        KeyCode::Ret => '\r',
        KeyCode::Tab => '\t',
        _ if k == crate::key::Key::ctrl('g') => return Err(CmdError::Quit),
        _ => return Err(CmdError::user("Non-character input-event")),
    };
    // `read-char-from-minibuffer` leaves the question and answer showing.
    // Typing that answer also starts an amalgamating undo group.
    ed.undo_auto_amalgamate();
    ed.message(format!("Zap to char: {c}"));
    let n = arg.count();
    let pt = ed.point();
    let fold = ed.get::<s::CaseFoldSearch>() && !c.is_uppercase();
    let t = &ed.cur().text;
    let eq = |x: char| {
        if fold {
            x.to_lowercase().eq(c.to_lowercase())
        } else {
            x == c
        }
    };
    let mut found = (n == 0).then_some(pt);
    let mut remaining = n.unsigned_abs();
    if n > 0 {
        for (p, ch) in t.chars_from(pt).take_while(|&(p, _)| p < t.point_max()) {
            if eq(ch) {
                remaining -= 1;
                if remaining == 0 {
                    found = Some(p + ch.len_utf8());
                    break;
                }
            }
        }
    } else if n < 0 {
        for (p, ch) in t.chars_before(pt).take_while(|&(p, _)| p >= t.point_min()) {
            if eq(ch) {
                remaining -= 1;
                if remaining == 0 {
                    found = Some(p);
                    break;
                }
            }
        }
    }
    let Some(end) = found else {
        return Err(CmdError::user(format!("Search failed: \"{}\"", c)));
    };
    if n != 0 && ed.cur().mode.lang() == Some(noel_syntax::Lang::Sql) {
        let hit = if n > 0 {
            t.prev_char_pos(end)..end
        } else {
            end..t.next_char_pos(end)
        };
        super::sql::remember_search(ed.cur_mut(), hit);
    }
    kill::kill_region_between(ed, pt, end)
}

// ----------------------------------------------------------------
// Information.

/// `count-lines`: newlines between, plus one if the end isn't at a line
/// start.
pub fn count_lines(t: &Text, start: usize, end: usize) -> usize {
    if start >= end {
        return 0;
    }
    let mut n = t.line_of(end) - t.line_of(start);
    if t.bol(end) != end {
        n += 1;
    }
    n
}

/// Counts `forward-word-strictly` moves within the region.
fn count_words_in(t: &Text, start: usize, end: usize, punct: &str) -> usize {
    let sub = Text::from_str(&t.slice_string(start..end));
    let mut n = 0;
    let mut p = 0;
    loop {
        let (q, ok) = forward_word_in(&sub, p, 1, punct);
        if !ok || q == p {
            return n;
        }
        n += 1;
        p = q;
    }
}

/// `count-sentences`: how many times `forward-sentence` moves in the
/// region's text alone. In a mode that names sentences those are the
/// mode's, statements and the like, in the tree the region's text has by
/// itself, as Emacs parses what it narrows to. Where those are prose,
/// in a comment or in an element's text, its paragraphs are the mode's.
fn count_sentences(
    t: &Text,
    start: usize,
    end: usize,
    double: bool,
    lang: Option<noel_syntax::Lang>,
    style: motion::Paragraphs,
) -> usize {
    let sub = Text::from_str(&t.slice_string(start..end));
    let mut state = lang.map(noel_syntax::SyntaxState::new);
    if let Some(state) = &mut state {
        state.update(&sub, std::time::Duration::from_secs(1));
    }
    let tree = state.as_ref().and_then(|s| s.tree_for(&sub));
    let structure = tree.map(|tree| {
        let embedded = state.as_ref().and_then(|st| st.mhtml_trees_for(&sub));
        noel_syntax::Structure::new(&sub, Some(tree), lang).with_mhtml(embedded)
    });
    let mut n = 0;
    let mut prev = 0;
    loop {
        let next = structure
            .as_ref()
            .and_then(|s| s.forward_sentence(prev, 1))
            .unwrap_or_else(|| motion::forward_sentence(&sub, prev, 1, double, style));
        if next == prev {
            break;
        }
        prev = next;
        n += 1;
    }
    // Drop a last sentence that is only whitespace.
    let len = sub.len();
    let mut q = len;
    while q > 0 && matches!(sub.char_before(q), Some(' ' | '\t' | '\n')) {
        q -= 1;
    }
    if q != len && n > 0 {
        n -= 1;
    }
    n
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// `count-words--format`.
fn count_words_format(ed: &mut Editor, what: &str, start: usize, end: usize) -> String {
    if (start > ed.point_min() && ed.cur().mode.lang() == Some(noel_syntax::Lang::Html))
        || ed.cur().mode.lang() == Some(noel_syntax::Lang::Mhtml)
    {
        ed.update_syntax();
        let buf = ed.cur_mut();
        if let Some(state) = &mut buf.syntax {
            state.note_narrowed_scan(&buf.text, start..end);
        }
    }
    count_words_in_text(ed, &ed.cur().text, what, start, end)
}

fn count_words_in_text(ed: &Editor, t: &Text, what: &str, start: usize, end: usize) -> String {
    let lines = count_lines(t, start, end);
    let double = ed.get::<s::SentenceEndDoubleSpace>();
    let style = motion::Paragraphs::of(ed.cur().mode);
    let sentences = count_sentences(t, start, end, double, sentence_lang(ed), style);
    let words = count_words_in(t, start, end, ed.word_punct());
    let chars = t.char_index(end) - t.char_index(start);
    format!(
        "{what} has {}, {}, {}, and {}",
        plural(lines, "line"),
        plural(sentences, "sentence"),
        plural(words, "word"),
        plural(chars, "character")
    )
}

/// The buffer's language, if its mode stands for a tree-sitter mode
/// that names sentences, whose `forward-sentence` is treesit's.
fn sentence_lang(ed: &Editor) -> Option<noel_syntax::Lang> {
    let mode = ed.cur().mode;
    mode.lang().filter(|l| {
        mode.treesit()
            && (*l == noel_syntax::Lang::Dockerfile
                || noel_syntax::things(Some(*l)).is_some_and(|t| t.sentence.is_some()))
    })
}

pub fn count_words_region(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if let Some(scan) = ed.mini_scan() {
        let (what, start, end) = if !arg.is_none() {
            ("Buffer", 0, scan.text.point_max())
        } else if let Some(mark) = scan.mark {
            ("Region", mark.min(scan.point), mark.max(scan.point))
        } else {
            return Err(CmdError::user(
                "The mark is not set now, so there is no region",
            ));
        };
        if start == end {
            return Err(CmdError::user("End of buffer"));
        }
        ed.message(count_words_in_text(ed, &scan.text, what, start, end));
        return Ok(());
    }
    // Prose sentences signal the end of an empty buffer or region;
    // treesit's stay where they are, and there are none to count.
    let prose = sentence_lang(ed).is_none();
    if !arg.is_none() {
        let len = ed.text_len();
        if len == ed.point_min() && prose {
            return Err(CmdError::user("End of buffer"));
        }
        let msg = count_words_format(ed, "Buffer", ed.point_min(), len);
        ed.message(msg);
        return Ok(());
    }
    let r = ed.region_or_error()?;
    if r.is_empty() && prose {
        // `count-sentences` moves forward in the empty narrowed region.
        return Err(CmdError::user("End of buffer"));
    }
    let msg = count_words_format(ed, "Region", r.start, r.end);
    ed.message(msg);
    Ok(())
}

pub fn count_words(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let msg = if ed.region_active() {
        let r = ed.cur().region().unwrap();
        count_words_format(ed, "Region", r.start, r.end)
    } else {
        let len = ed.text_len();
        count_words_format(ed, "Buffer", ed.point_min(), len)
    };
    ed.message(msg);
    Ok(())
}

/// Emacs's `single-key-description` for a character below 256.
pub(crate) fn char_description(c: char) -> String {
    match c {
        ' ' => "SPC".into(),
        '\t' => "TAB".into(),
        '\r' => "RET".into(),
        '\x1b' => "ESC".into(),
        '\x7f' => "DEL".into(),
        '\0' => "C-@".into(),
        '\x01'..='\x1a' => format!("C-{}", (c as u8 + b'`') as char),
        '\x1c'..='\x1f' => format!("C-{}", (c as u8 + b'@') as char),
        c => c.to_string(),
    }
}

pub fn what_cursor_position(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    // In the minibuffer, Emacs counts the prompt, which is buffer text.
    let mini = ed.mini.as_ref().filter(|_| ed.current == ed.minibuffer);
    let prompt = mini.map_or("", |m| m.prompt.as_str());
    let (before, after) =
        prompt.split_at(mini.and_then(|m| m.prompt_point).unwrap_or(prompt.len()));
    let pcols = unicode_width::UnicodeWidthStr::width(before);
    let t = &ed.cur().text;
    let pt = t.point();
    let pos = t.char_index(pt) + 1 + before.chars().count();
    let total = t.char_count() + prompt.chars().count();
    let percent = ((100.0 * (pos as f64 - 1.0)) / total.max(1) as f64).round_ties_even() as i64;
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let col = current_column(t, pt, tw) + pcols;
    let w = ed.selected;
    let hscroll = ed.win(w).hscroll;
    let hs = if hscroll == 0 {
        String::new()
    } else {
        format!(" Hscroll={hscroll}")
    };
    let bounds = if t.narrowed() {
        let start = t.char_index(t.point_min()) + 1;
        let end = t.char_index(t.point_max()) + 1;
        format!(" <{start}-{end}>")
    } else {
        String::new()
    };
    let msg = match after.chars().next().or_else(|| ed.char_at(pt)) {
        None if t.narrowed() => {
            format!("point={pos} of {total} ({percent}%){bounds} column={col}{hs}")
        }
        None => format!("point={pos} of {total} (EOB) column={col}{hs}"),
        Some(c) => {
            let code = c as u32;
            // Omit file bytes while coding is undecided. In UTF-8 every
            // non-ASCII character takes more than one byte.
            let enc = if code >= 128 && !ed.cur().file.as_ref().is_some_and(|f| f.ascii_only) {
                ", file ..."
            } else {
                ""
            };
            let shown = if code < 128 {
                char_description(c)
            } else {
                c.to_string()
            };
            format!(
                "Char: {shown} ({code}, #o{code:o}, #x{code:x}{enc}) point={pos} of {total} ({percent}%){bounds} column={col}{hs}"
            )
        }
    };
    // With a prefix argument, the details in *Help* too (`describe-char`),
    // but for the end of the buffer; the message is about this buffer's
    // character even where the help window is then selected.
    if !arg.is_none() && (!after.is_empty() || ed.char_at(ed.point()).is_some()) {
        crate::commands::help::describe_char(ed, PrefixArg::None)?;
    }
    ed.message(msg);
    Ok(())
}
