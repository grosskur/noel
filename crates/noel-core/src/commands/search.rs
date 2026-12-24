//! Search commands: isearch (design §16) and the commands bound in
//! `isearch-mode-map`.

use noel_text::Text;

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::motion::{forward_word_in, is_word_char, is_word_char_in};
use crate::editor::Editor;
use crate::isearch::{RegexpFunction, char_description};
use crate::minibuffer::{HistKind, InputOrigin, ReadOpts};

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "isearch-forward",
            isearch_forward,
            n,
            "&optional REGEXP-P",
            "Search incrementally forward as you type.\nWith a prefix argument, search for a regexp. Type \\[isearch-repeat-forward] for the next match,\n\\[isearch-repeat-backward] for the previous one, \\[isearch-delete-char] to undo, \\[isearch-exit] to stop at the match and\n\\[isearch-abort] to go back where the search started."
        ),
        cmd!(
            "isearch-backward",
            isearch_backward,
            n,
            "&optional REGEXP-P",
            "Search incrementally backward as you type.\nLike `isearch-forward', in the other direction."
        ),
        cmd!(
            "isearch-forward-regexp",
            isearch_forward_regexp,
            n,
            "&optional NOT-REGEXP",
            "Search incrementally forward for a regexp as you type.\nWith a prefix argument, search for plain text."
        ),
        cmd!(
            "isearch-backward-regexp",
            isearch_backward_regexp,
            n,
            "&optional NOT-REGEXP",
            "Search incrementally backward for a regexp as you type."
        ),
        cmd!(
            "isearch-forward-word",
            isearch_forward_word,
            n,
            "&optional NOT-WORD NO-RECURSIVE-EDIT",
            "Search forward for a sequence of words, ignoring the punctuation\nbetween them. With a prefix argument, search for plain text."
        ),
        cmd!(
            "isearch-forward-symbol",
            isearch_forward_symbol,
            n,
            "&optional NOT-SYMBOL NO-RECURSIVE-EDIT",
            "Search forward for a sequence of symbols, ignoring what is between\nthem. With a prefix argument, search for plain text."
        ),
        cmd!(
            "isearch-forward-symbol-at-point",
            isearch_forward_symbol_at_point,
            n,
            "&optional ARG",
            "Search forward for the symbol at point, as a symbol."
        ),
        cmd!(
            "isearch-printing-char",
            isearch_printing_char,
            n,
            "&optional CHAR COUNT",
            "Add the character typed to the search string and search."
        ),
        cmd!(
            "isearch-repeat-forward",
            isearch_repeat_forward,
            n,
            "&optional ARG",
            "Find the next match, or search forward if searching backward."
        ),
        cmd!(
            "isearch-repeat-backward",
            isearch_repeat_backward,
            n,
            "&optional ARG",
            "Find the previous match, or search backward if searching forward."
        ),
        cmd!(
            "isearch-delete-char",
            isearch_delete_char,
            n,
            "",
            "Undo the last input item of the search."
        ),
        cmd!(
            "isearch-del-char",
            isearch_del_char,
            n,
            "&optional ARG",
            "Delete the last character of the search string and search again."
        ),
        cmd!(
            "isearch-abort",
            isearch_abort,
            n,
            "",
            "Go back where the search started if it succeeds; otherwise remove the\npart of the search string that fails."
        ),
        cmd!(
            "isearch-cancel",
            isearch_cancel,
            n,
            "",
            "End the search and go back where it started."
        ),
        cmd!(
            "isearch-exit",
            isearch_exit,
            n,
            "",
            "End the search, leaving point at the match."
        ),
        cmd!(
            "isearch-yank-word-or-char",
            isearch_yank_word_or_char,
            n,
            "&optional ARG",
            "Add the next word, or character, from the buffer to the search string."
        ),
        cmd!(
            "isearch-yank-symbol-or-char",
            isearch_yank_symbol_or_char,
            n,
            "&optional ARG",
            "Add the next symbol, or character, from the buffer to the search string."
        ),
        cmd!(
            "isearch-yank-char",
            isearch_yank_char,
            n,
            "&optional ARG",
            "Add the next character from the buffer to the search string."
        ),
        cmd!(
            "isearch-yank-kill",
            isearch_yank_kill,
            n,
            "",
            "Add the newest kill to the search string."
        ),
        cmd!(
            "isearch-yank-pop-only",
            isearch_yank_pop_only,
            n,
            "&optional ARG",
            "Replace the kill just added to the search string with the one before it.\nWith C-u, choose a kill to append to the search string."
        ),
        cmd!(
            "isearch-edit-string",
            isearch_edit_string,
            n,
            "",
            "Edit the search string in the minibuffer, then go on searching."
        ),
        cmd!(
            "isearch-toggle-case-fold",
            isearch_toggle_case_fold,
            n,
            "",
            "Toggle whether the search ignores case."
        ),
        cmd!(
            "isearch-toggle-regexp",
            isearch_toggle_regexp,
            n,
            "",
            "Toggle between searching for a regexp and for plain text."
        ),
        cmd!(
            "isearch-toggle-word",
            isearch_toggle_word,
            n,
            "",
            "Toggle word searching on or off.\nTurning on word search turns off regexp mode."
        ),
        cmd!(
            "isearch-toggle-symbol",
            isearch_toggle_symbol,
            n,
            "",
            "Toggle symbol searching on or off.\nTurning on symbol search turns off regexp mode."
        ),
        cmd!(
            "isearch-ring-advance",
            isearch_ring_advance,
            n,
            "",
            "Search for the next string in the search ring."
        ),
        cmd!(
            "isearch-ring-retreat",
            isearch_ring_retreat,
            n,
            "",
            "Search for the previous string in the search ring."
        ),
        cmd!(
            "isearch-quote-char",
            isearch_quote_char,
            n,
            "&optional COUNT",
            "Add the next character typed to the search string, even if it is special."
        ),
        cmd!(
            "isearch-forward-exit-minibuffer",
            isearch_forward_exit_minibuffer,
            n,
            "",
            "Bracket string input for incremental search and search forward."
        ),
        cmd!(
            "isearch-reverse-exit-minibuffer",
            isearch_reverse_exit_minibuffer,
            n,
            "",
            "Bracket string input for incremental search and search backward."
        ),
    ]
}

fn start(ed: &mut Editor, forward: bool, regexp: bool) -> CmdResult {
    ed.isearch_mode(forward, regexp, None);
    Ok(())
}

/// `M-s w` and `M-s _`: a search for words or symbols; with a prefix
/// argument, a plain one.
fn start_with(ed: &mut Editor, arg: PrefixArg, f: RegexpFunction) -> CmdResult {
    ed.isearch_mode(true, false, arg.is_none().then_some(f));
    Ok(())
}

pub fn isearch_forward_word(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    start_with(ed, arg, RegexpFunction::Word)
}

pub fn isearch_forward_symbol(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    start_with(ed, arg, RegexpFunction::Symbol)
}

pub fn isearch_forward(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    start(ed, true, !arg.is_none())
}

pub fn isearch_backward(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    start(ed, false, !arg.is_none())
}

pub fn isearch_forward_regexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    start(ed, true, arg.is_none())
}

pub fn isearch_backward_regexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    start(ed, false, arg.is_none())
}

/// A symbol character in text mode: a word character or one of the
/// symbol-syntax punctuation characters.
pub fn is_symbol_char(c: char) -> bool {
    is_word_char(c) || "&*+-/<=>_|".contains(c)
}

/// The symbol around point, or just before it, as the buffer's mode has
/// symbols (`find-tag-default-bounds`).
fn symbol_bounds(ed: &Editor) -> Option<(usize, usize)> {
    let (t, pt, mode) = (&ed.cur().text, ed.point(), ed.cur().mode);
    let sym = |c: char| crate::commands::sexp::symbol_constituent_in(mode, c);
    let mut start = pt;
    for (p, c) in t.chars_before(pt) {
        if !sym(c) {
            break;
        }
        start = p;
    }
    let mut end = pt;
    for (p, c) in t.chars_from(pt) {
        if !sym(c) {
            break;
        }
        end = p + c.len_utf8();
    }
    (start < end).then_some((start, end))
}

/// The symbol around point, or just before it (`find-tag-default`).
pub fn symbol_at_point(ed: &Editor) -> Option<String> {
    let (start, end) = symbol_bounds(ed)?;
    Some(ed.cur().text.slice_string(start..end))
}

pub fn isearch_forward_symbol_at_point(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.isearch_mode(true, false, Some(RegexpFunction::Symbol));
    let pt = ed.point();
    match symbol_bounds(ed) {
        Some((start, end)) => {
            if start < pt {
                ed.set_point(start);
            }
            let s = ed.cur().text.slice_string(start..end);
            ed.isearch_yank_string(&s);
            if !arg.is_none() {
                isearch_repeat_forward(ed, PrefixArg::Num(arg.count()))?;
            }
        }
        None => {
            if let Some(is) = &mut ed.isearch {
                is.error = Some("No symbol at point".into());
            }
            ed.isearch_update();
        }
    }
    Ok(())
}

fn active(ed: &mut Editor) -> Result<(), CmdError> {
    if ed.isearch.is_none() {
        ed.isearch_mode(true, false, None);
    }
    Ok(())
}

pub fn isearch_printing_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    active(ed)?;
    let key = ed.this_command_keys.last().copied();
    let c = match key.map(|k| k.to_string()).as_deref() {
        Some("TAB") => '\t',
        Some("C-j") => '\n',
        Some("S-SPC") => ' ',
        _ => key.and_then(|k| k.insertable_char()).unwrap_or(' '),
    };
    ed.isearch_process_char(c, arg.count().max(1) as usize);
    Ok(())
}

fn repeat(ed: &mut Editor, forward: bool, arg: PrefixArg) -> CmdResult {
    active(ed)?;
    if arg.is_none() {
        ed.isearch_repeat(forward, 1);
        return Ok(());
    }
    let count = arg.count();
    if count < 0 {
        repeat(ed, !forward, PrefixArg::Num(-count))?;
        ed.isearch_repeat(forward, 1);
    } else {
        // One more to turn around first.
        let turn = ed.isearch.as_ref().is_some_and(|is| is.forward != forward);
        ed.isearch_repeat(forward, count as usize + turn as usize);
    }
    Ok(())
}

pub fn isearch_repeat_forward(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    repeat(ed, true, arg)
}

pub fn isearch_repeat_backward(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    repeat(ed, false, arg)
}

pub fn isearch_delete_char(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    active(ed)?;
    ed.isearch_delete_char();
    Ok(())
}

pub fn isearch_del_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    active(ed)?;
    ed.isearch_del_char(arg.count().max(1) as usize);
    Ok(())
}

pub fn isearch_abort(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    active(ed)?;
    ed.isearch_abort()
}

pub fn isearch_cancel(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    active(ed)?;
    ed.isearch_cancel()
}

pub fn isearch_exit(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    active(ed)?;
    // `search-nonincremental-instead`: RET first reads a string.
    if ed.isearch.as_ref().unwrap().string.is_empty() {
        ed.isearch.as_mut().unwrap().nonincremental = true;
        return isearch_edit_string(ed, PrefixArg::None);
    }
    ed.isearch_exit();
    Ok(())
}

/// Yanks `n` words (or characters where there's no word) from the buffer.
fn yank_char_or(ed: &mut Editor, n: i64, symbols: bool) -> CmdResult {
    let punct = ed.word_punct();
    let is_sym = move |c: char| {
        if symbols {
            is_symbol_char(c)
        } else {
            is_word_char_in(c, punct)
        }
    };
    ed.isearch_yank_internal(move |t: &Text, from: usize| {
        let mut p = from;
        // Non-positive prefixes pull no words. A count past the end
        // fails the whole yank, even if some words were available.
        for _ in 0..n {
            if p >= t.point_max() {
                return Err(CmdError::user("End of buffer"));
            }
            let here = t.char_at(p).is_some_and(is_sym);
            let next = t.char_at(t.next_char_pos(p)).is_some_and(is_sym);
            if here || next {
                p = if symbols {
                    // `forward-symbol`: to the end of the next symbol.
                    let mut q = p;
                    let mut seen = false;
                    for (pos, c) in t.chars_from(p) {
                        if is_symbol_char(c) {
                            seen = true;
                            q = pos + c.len_utf8();
                        } else if seen {
                            break;
                        } else {
                            q = pos + c.len_utf8();
                        }
                    }
                    q
                } else {
                    forward_word_in(t, p, 1, punct).0
                };
            } else {
                p = t.next_char_pos(p);
            }
        }
        Ok(p)
    })
}

pub fn isearch_yank_word_or_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    active(ed)?;
    yank_char_or(ed, arg.count(), false)
}

pub fn isearch_yank_symbol_or_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    active(ed)?;
    yank_char_or(ed, arg.count(), true)
}

pub fn isearch_yank_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    active(ed)?;
    ed.isearch_yank_internal(move |t: &Text, from: usize| {
        let to = (t.char_index(from) as i64).saturating_add(arg.count());
        if to < t.char_index(t.point_min()) as i64 {
            Err(CmdError::user("Beginning of buffer"))
        } else if to > t.char_index(t.point_max()) as i64 {
            Err(CmdError::user("End of buffer"))
        } else {
            Ok(t.pos_of_char_index(to as usize))
        }
    })
}

pub fn isearch_yank_kill(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    active(ed)?;
    let Some(s) = ed.kill_ring.current(0, false).map(str::to_string) else {
        return Err(CmdError::user("Kill ring is empty"));
    };
    ed.isearch_yank_string(&s);
    Ok(())
}

pub fn isearch_yank_pop_only(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    active(ed)?;
    if arg == PrefixArg::Raw(4) {
        if ed.kill_ring.is_empty() {
            return Err(CmdError::user("Kill ring is empty"));
        }
        let saved = ed.isearch.clone().unwrap();
        ed.isearch_done(true, true);
        let result = super::kill::read_from_kill_ring(ed);
        ed.isearch = Some(saved);
        ed.overriding_map = ed.keymaps.by_name("isearch-mode-map");
        return match result {
            Ok(s) => {
                // Choosing text ends the yank sequence. A following M-y
                // appends the current kill instead of rotating this choice.
                ed.this_command = None;
                ed.isearch_yank_string(&s);
                Ok(())
            }
            Err(CmdError::Quit) => ed.isearch_abort(),
            Err(e) => Err(e),
        };
    }
    let after_yank = matches!(
        ed.last_command,
        Some("isearch-yank-kill" | "isearch-yank-pop" | "isearch-yank-pop-only")
    );
    if !after_yank {
        return isearch_yank_kill(ed, PrefixArg::None);
    }
    if !ed.isearch_delete_char() {
        return Err(CmdError::user("Wrong type argument: isearch--state, nil"));
    }
    let Some(s) = ed.kill_ring.current(1, false).map(str::to_string) else {
        return Err(CmdError::user("Kill ring is empty"));
    };
    ed.isearch_yank_string(&s);
    Ok(())
}

/// `M-e`: suspends the search, edits the string in the minibuffer, and
/// searches again from where the search was (`with-isearch-suspended`).
pub fn isearch_edit_string(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    active(ed)?;
    let saved = ed.isearch.clone().unwrap();
    let (saved_regexp, saved_props) = (saved.regexp, saved.string_props);
    let pt = ed.point();
    let prompt = saved.prompt(pt, saved.nonincremental);
    let point_in_input = saved.fail_pos().unwrap_or(saved.string.len());
    ed.isearch_done(true, true);
    let opts = ReadOpts {
        initial: saved.string.clone(),
        history: Some(if saved.regexp {
            HistKind::RegexpSearch
        } else {
            HistKind::Search
        }),
        // `M-p` goes on from the ring entry `M-p` in isearch took.
        history_pos: saved.ring_ptr.map_or(0, |p| p as i64 + 1),
        keymap: ed.keymaps.by_name("minibuffer-local-isearch-map"),
        ..Default::default()
    };
    ed.isearch_exit_minibuffer_dir = None;
    let result = ed.read_from_minibuffer_at(&prompt, opts, Some(point_in_input));
    let exit_dir = ed.isearch_exit_minibuffer_dir.take();
    let old_point = ed.point();
    ed.isearch = Some(saved);
    // The search starts again (`with-isearch-suspended`), with the ring's
    // pointer reset.
    ed.isearch.as_mut().unwrap().ring_ptr = None;
    ed.overriding_map = ed.keymaps.by_name("isearch-mode-map");
    let origin = ed.last_input_origin.take();
    match result {
        Ok(s) => {
            // Emacs keeps the text properties of the minibuffer's input:
            // those of the history element its first character came from,
            // or of the string as it was.
            let kind = if saved_regexp {
                HistKind::RegexpSearch
            } else {
                HistKind::Search
            };
            let props = match origin {
                Some(InputOrigin::History(el)) => ed.search_props.get(&(kind, el)).copied(),
                Some(InputOrigin::Initial) => saved_props,
                None => None,
            };
            let is = ed.isearch.as_mut().unwrap();
            is.string = s;
            is.string_props = props;
            if let Some(forward) = exit_dir {
                is.nonincremental = false;
                is.forward = forward;
            }
            ed.isearch_update_from_props();
            let is = ed.isearch.as_mut().unwrap();
            if let Some(oe) = is.other_end
                && old_point == pt
            {
                ed.set_point(oe);
            }
            if ed.isearch.as_ref().unwrap().string.is_empty() {
                // The last search, as Emacs takes it: through the ring's
                // pointer, with what the ring remembers of it.
                ed.isearch_ring_adjust(false);
            }
            ed.isearch_resume();
            if ed.isearch.as_ref().unwrap().nonincremental {
                let empty = ed.isearch.as_ref().unwrap().string.is_empty();
                ed.isearch_done(false, false);
                if empty {
                    ed.clear_message();
                }
            }
            Ok(())
        }
        Err(CmdError::Quit) => ed.isearch_abort(),
        Err(e) => Err(e),
    }
}

pub fn isearch_forward_exit_minibuffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.isearch_exit_minibuffer_dir = Some(true);
    crate::commands::minibuf::exit_minibuffer(ed, PrefixArg::None)
}

pub fn isearch_reverse_exit_minibuffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.isearch_exit_minibuffer_dir = Some(false);
    crate::commands::minibuf::exit_minibuffer(ed, PrefixArg::None)
}

pub fn isearch_toggle_case_fold(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    active(ed)?;
    ed.isearch_toggle_case_fold();
    Ok(())
}

pub fn isearch_toggle_regexp(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    active(ed)?;
    ed.isearch_toggle_regexp();
    Ok(())
}

pub fn isearch_toggle_word(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    active(ed)?;
    ed.isearch_toggle_regexp_function(RegexpFunction::Word);
    Ok(())
}

pub fn isearch_toggle_symbol(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    active(ed)?;
    ed.isearch_toggle_regexp_function(RegexpFunction::Symbol);
    Ok(())
}

/// `M-n`/`M-p`: takes the next or previous string from the search ring
/// and, as `search-ring-update` is nil, edits it in the minibuffer.
fn ring_adjust(ed: &mut Editor, advance: bool) -> CmdResult {
    active(ed)?;
    ed.isearch_ring_adjust(advance);
    isearch_edit_string(ed, PrefixArg::None)
}

pub fn isearch_ring_advance(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ring_adjust(ed, true)
}

pub fn isearch_ring_retreat(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ring_adjust(ed, false)
}

pub fn isearch_quote_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    active(ed)?;
    let pt = ed.point();
    let prompt = {
        let is = ed.isearch.as_ref().unwrap();
        format!("{}{}^Q", is.prompt(pt, false), char_description(&is.string))
    };
    let key = ed.read_key(Some(&prompt))?;
    let c = match key.to_string().as_str() {
        "TAB" => '\t',
        "RET" => '\r',
        "C-j" => '\n',
        "ESC" => '\u{1b}',
        "DEL" => '\u{7f}',
        "SPC" => ' ',
        _ => match key.code {
            crate::key::KeyCode::Char(c) if key.mods == crate::key::Mods::CTRL => {
                ((c.to_ascii_uppercase() as u8) & 0x1f) as char
            }
            _ => key
                .insertable_char()
                .ok_or_else(|| CmdError::user(format!("{key} is not a valid character")))?,
        },
    };
    let n = arg.count().max(1) as usize;
    let s: String = std::iter::repeat_n(c, n).collect();
    ed.isearch_process_string(&s);
    Ok(())
}
