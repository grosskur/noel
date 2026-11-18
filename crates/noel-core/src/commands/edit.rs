//! Inserting and deleting text, indentation, case, transposition, and
//! information commands.

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::kill;
use crate::commands::motion::{self, forward_word_in, is_word_char_in, skip_whitespace};
use crate::display::layout::{self, current_column};
use crate::editor::{Editor, Input};
use crate::key::KeyCode;
use crate::settings::s;
use noel_syntax::Indentation;
use noel_text::Text;

const CH: CmdFlags = CmdFlags::CHANGES;

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "self-insert-command",
            self_insert_command,
            CH,
            "N &optional C",
            "Insert the character typed to run this command.\nA prefix argument inserts that many copies."
        ),
        cmd!(
            "newline",
            newline_cmd,
            CH,
            "&optional ARG INTERACTIVE",
            "Insert a line break; with a prefix argument, that many.\nWith `electric-indent-mode' on, the new line is indented like the one\nbefore it, and trailing whitespace on the line before is removed."
        ),
        cmd!(
            "electric-newline-and-maybe-indent",
            electric_newline_and_maybe_indent,
            CH,
            "",
            "Insert a line break without indenting, when `electric-indent-mode' is on.\nWhen it is off, indent the new line instead."
        ),
        cmd!(
            "newline-and-indent",
            newline_and_indent,
            CH,
            "&optional ARG",
            "Insert a line break and indent the new line."
        ),
        cmd!(
            "open-line",
            open_line,
            CH,
            "N",
            "Insert a line break after point, leaving point where it is.\nWith a prefix argument, insert that many."
        ),
        cmd!(
            "split-line",
            split_line,
            CH,
            "&optional ARG",
            "Move the text after point down to a new line, starting it at the same\ncolumn."
        ),
        cmd!(
            "delete-char",
            delete_char_cmd,
            CH,
            "N &optional KILLFLAG",
            "Delete the character after point; with a prefix argument, that many\n(characters before point if negative).  With an argument, the text is\nsaved in the kill ring."
        ),
        cmd!(
            "delete-forward-char",
            delete_forward_char,
            CH,
            "N &optional KILLFLAG",
            "Delete the character after point, or the active region.\nWith a prefix argument, delete that many characters and save them in\nthe kill ring."
        ),
        cmd!(
            "delete-backward-char",
            delete_backward_char,
            CH,
            "N &optional KILLFLAG",
            "Delete the character before point, or the active region.\nWith a prefix argument, delete that many characters and save them in\nthe kill ring."
        ),
        cmd!(
            "quoted-insert",
            quoted_insert,
            CH,
            "ARG",
            "Insert the next character typed, even a control character.\nOctal digits give a character code, ended by RET or any other key."
        ),
        cmd!(
            "overwrite-mode",
            overwrite_mode,
            CmdFlags::NONE,
            "&optional ARG",
            "Toggle Overwrite mode, in which typed characters replace the text after\npoint instead of being inserted before it."
        ),
        cmd!(
            "tab-to-tab-stop",
            tab_to_tab_stop_cmd,
            CH,
            "",
            "Indent to the next tab stop: every `tab-width' columns, or the columns\nin `tab-stop-list'."
        ),
        cmd!(
            "indent-for-tab-command",
            indent_for_tab_command,
            CH,
            "&optional ARG",
            "Indent the current line, or every line in the active region.\nIn code, the line is indented as the language has it; repeated TAB\ncycles through the plausible columns in Python and YAML.  With a\nprefix argument, the rest of the expression starting on the line moves\nwith it.  In text, a line is indented to the next indentation point of\nthe previous nonblank line."
        ),
        cmd!(
            "indent-region",
            indent_region,
            CH,
            "START END &optional COLUMN",
            "Indent each nonblank line in the region.\nA numeric prefix argument specifies a column: indent each line to that\ncolumn.  Without one, indent each line as TAB would."
        ),
        cmd!(
            "indent-relative",
            indent_relative_cmd,
            CH,
            "&optional FIRST-ONLY UNINDENTED-OK",
            "Indent to the next indentation point of the previous nonblank line: a\ncolumn where a word starts.  If there is none, indent to the next tab\nstop."
        ),
        cmd!(
            "delete-horizontal-space",
            delete_horizontal_space,
            CH,
            "&optional BACKWARD-ONLY",
            "Delete the spaces and tabs around point.\nWith a prefix argument, delete only those before point."
        ),
        cmd!(
            "just-one-space",
            just_one_space,
            CH,
            "&optional N",
            "Replace the spaces and tabs around point with one space.\nA prefix argument N leaves N spaces; a negative one also deletes newlines."
        ),
        cmd!(
            "cycle-spacing",
            cycle_spacing,
            CH,
            "&optional N",
            "Change the whitespace around point, cycling with each repetition: one\nspace, then none, then what was there at first."
        ),
        cmd!(
            "duplicate-line",
            duplicate_line,
            CmdFlags::NONE,
            "&optional N",
            "Duplicate the current line N times.\nInteractively, N is the prefix numeric argument, and defaults to 1.\nThe user option `duplicate-line-final-position' specifies where to\nmove point after duplicating the line."
        ),
        cmd!(
            "delete-blank-lines",
            delete_blank_lines,
            CH,
            "",
            "Delete blank lines around point.\nOn a blank line among others, leave one; on a lone blank line, delete it;\non a nonblank line, delete the blank lines after it."
        ),
        cmd!(
            "delete-trailing-whitespace",
            delete_trailing_whitespace,
            CH,
            "&optional START END",
            "Delete the whitespace at the ends of lines, in the active region or the\nwhole buffer. In the whole buffer, also delete the empty lines at its end,\nleaving one newline. Form feeds are kept."
        ),
        cmd!(
            "delete-indentation",
            delete_indentation,
            CH,
            "&optional ARG BEG END",
            "Join this line to the previous one, leaving one space at the join.\nWith a prefix argument, join the next line to this one.  With an active\nregion, join all its lines."
        ),
        cmd!(
            "indent-rigidly",
            indent_rigidly,
            CH,
            "START END ARG &optional INTERACTIVE",
            "Shift the indentation of the lines in the region.\nWith a prefix argument N, shift by N columns.  Without one, enter a mode\nwhere <left> and <right> shift by one column and S-<left> and S-<right>\nby tab stops, until another key is typed."
        ),
        cmd!(
            "indent-rigidly-left",
            indent_rigidly_left,
            CH | CmdFlags::KEEP_REGION,
            "BEG END",
            "Shift the lines in the region one column left."
        ),
        cmd!(
            "indent-rigidly-right",
            indent_rigidly_right,
            CH | CmdFlags::KEEP_REGION,
            "BEG END",
            "Shift the lines in the region one column right."
        ),
        cmd!(
            "indent-rigidly-left-to-tab-stop",
            indent_rigidly_left_to_tab_stop,
            CH | CmdFlags::KEEP_REGION,
            "BEG END",
            "Shift the lines in the region left to the previous tab stop."
        ),
        cmd!(
            "indent-rigidly-right-to-tab-stop",
            indent_rigidly_right_to_tab_stop,
            CH | CmdFlags::KEEP_REGION,
            "BEG END",
            "Shift the lines in the region right to the next tab stop."
        ),
        cmd!(
            "upcase-word",
            upcase_word,
            CH,
            "ARG",
            "Change the next word to upper case and move past it.\nWith a negative argument, change the previous words without moving."
        ),
        cmd!(
            "downcase-word",
            downcase_word,
            CH,
            "ARG",
            "Change the next word to lower case and move past it.\nWith a negative argument, change the previous words without moving."
        ),
        cmd!(
            "capitalize-word",
            capitalize_word,
            CH,
            "ARG",
            "Capitalize the next word and move past it.\nWith a negative argument, change the previous words without moving."
        ),
        cmd!(
            "upcase-region",
            upcase_region,
            CH,
            "BEG END &optional REGION-NONCONTIGUOUS-P",
            "Change the text in the region to upper case."
        ),
        cmd!(
            "downcase-region",
            downcase_region,
            CH,
            "BEG END &optional REGION-NONCONTIGUOUS-P",
            "Change the text in the region to lower case."
        ),
        cmd!(
            "capitalize-region",
            capitalize_region,
            CH,
            "BEG END &optional REGION-NONCONTIGUOUS-P",
            "Capitalize each word in the region."
        ),
        cmd!(
            "transpose-chars",
            transpose_chars,
            CH,
            "ARG",
            "Swap the characters before and after point, and move forward.\nAt the end of a line, swap the two characters before point."
        ),
        cmd!(
            "transpose-words",
            transpose_words,
            CH,
            "ARG",
            "Swap the words around point, leaving point after them."
        ),
        cmd!(
            "transpose-lines",
            transpose_lines,
            CH,
            "ARG",
            "Swap the current line with the previous one, leaving point after both.\nWith an argument of 0, swap the lines at point and mark."
        ),
        cmd!(
            "zap-to-char",
            zap_to_char,
            CH,
            "ARG CHAR &optional INTERACTIVE",
            "Kill the text up to and including the next occurrence of a character\nread from the keyboard; with a prefix argument, up to the Nth occurrence."
        ),
        cmd!(
            "count-words-region",
            count_words_region,
            CmdFlags::NONE,
            "START END &optional ARG",
            "Say how many lines, sentences, words and characters the region has.\nWith a prefix argument, count the whole buffer."
        ),
        cmd!(
            "count-words",
            count_words,
            CmdFlags::NONE,
            "START END &optional TOTALS",
            "Say how many lines, sentences, words and characters the region has, or\nthe buffer if the region isn't active."
        ),
        cmd!(
            "what-cursor-position",
            what_cursor_position,
            CmdFlags::NONE,
            "&optional DETAIL",
            "Describe the character after point and where point is: its code, its\nposition in the buffer, and its column."
        ),
        cmd!(
            "xterm-paste",
            xterm_paste,
            CH | CmdFlags::YANK,
            "EVENT",
            "Insert text pasted by the terminal, putting it on the kill ring first."
        ),
    ]
}

/// The character the current command's key inserts.
fn typed_char(ed: &Editor) -> Option<char> {
    match &ed.last_input {
        Some(Input::Key(k)) => match k.code {
            KeyCode::Char(c) if k.mods.is_empty() => Some(c),
            KeyCode::Tab => Some('\t'),
            KeyCode::Ret => Some('\n'),
            _ => None,
        },
        _ => None,
    }
}

pub fn self_insert_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = arg.count();
    if n < 0 {
        return Err(CmdError::user(format!("Negative repetition argument {n}")));
    }
    if n < 2 {
        ed.undo_auto_amalgamate();
    }
    let Some(c) = typed_char(ed) else {
        ed.ding();
        return Ok(());
    };
    self_insert(ed, c, n as usize)?;
    if c == '\n' && ed.get::<s::ElectricIndentMode>() {
        electric_indent_after_newline(ed)?;
    } else if n > 0 && ed.get::<s::ElectricIndentMode>() {
        electric_indent_char(ed, c)?;
    }
    if matches!(c, ')' | ']' | '}') && n > 0 {
        blink_matching_open(ed);
    }
    Ok(())
}

/// `blink-matching-open` after typing a closing bracket: with
/// `show-paren-mode` on, nothing for an opener on the screen; one off the
/// screen is shown as `Matches ...` until the next key, without logging.
/// A mismatch is a plain message.
fn blink_matching_open(ed: &mut Editor) {
    if !ed.get::<s::BlinkMatchingParen>() || ed.kmacro.depth > 0 {
        return;
    }
    let pt = ed.point();
    let Some(m) = ed.structure().blink_open(pt) else {
        return;
    };
    let open = match m.there {
        None => return ed.message("No matching parenthesis found"),
        Some(_) if m.mismatch => return ed.message("Mismatched parentheses"),
        Some(open) => open,
    };
    let w = ed.selected;
    if crate::commands::motion::window_shows(ed, w, open.start) {
        return;
    }
    let msg = format!("Matches {}", ed.structure().blink_context(open.start));
    // `minibuffer-message` outside the minibuffer is a plain `message`,
    // which `blink-matching-open` doesn't log.
    let faces = vec![(0.."Matches ".len(), "shadow")];
    ed.echo.message_faces = Some((msg.clone(), faces));
    ed.message_nolog(msg);
}

/// Inserts `c` `n` times, replacing text in Overwrite mode
/// (`internal_self_insert`).
pub fn self_insert(ed: &mut Editor, c: char, n: usize) -> CmdResult {
    let pt = ed.point();
    if ed.cur().overwrite && n > 0 && c != '\n' && pt < ed.text_len() {
        let next = ed.char_at(pt);
        let tw = ed.get::<s::TabWidth>().max(1) as usize;
        let col = current_column(&ed.cur().text, pt, tw);
        let replace = match next {
            Some('\n') | None => false,
            Some('\t') => (col + 1).is_multiple_of(tw),
            _ => true,
        };
        if replace {
            // Delete as many characters as the insertion covers.
            let mut end = pt;
            for _ in 0..n {
                match ed.char_at(end) {
                    Some('\n') | None => break,
                    Some(ch) => end += ch.len_utf8(),
                }
            }
            let s: String = std::iter::repeat_n(c, n).collect();
            ed.replace(pt..end, &s)?;
            ed.set_point(pt + s.len());
            // A replacing insertion is its own undo group, as
            // `internal_self_insert` arranges.
            ed.cancel_amalgamation();
            return Ok(());
        }
    }
    let s: String = std::iter::repeat_n(c, n).collect();
    ed.insert(&s)
}

/// What `electric-indent-post-self-insert-function` does after a newline:
/// reindent the line the newline ends, where the mode can (design §15.5),
/// delete trailing whitespace before the newline, then indent the new
/// line.
fn electric_indent_after_newline(ed: &mut Editor) -> CmdResult {
    let pt = ed.point();
    if pt == 0 || ed.cur().text.char_before(pt) != Some('\n') {
        return Ok(());
    }
    if ed
        .cur()
        .mode
        .lang()
        .is_some_and(|l| l.info().electric.contains('\n'))
    {
        let line = ed.cur().text.line_of(pt);
        ed.set_point(pt - 1);
        if let Some(ind) = lang_indentation(ed) {
            indent_line_as(ed, Some(ind))?;
        }
        let start = ed.cur().text.line_start(line);
        ed.set_point(start);
    }
    // `(delete-horizontal-space t)` at the end of the previous line.
    let nl = ed.point() - 1;
    let t = &ed.cur().text;
    let mut s = nl;
    while s > 0 && matches!(t.char_before(s), Some(' ' | '\t')) {
        s -= 1;
    }
    if s < nl {
        ed.delete_region(s..nl)?;
    }
    indent_according_to_mode(ed)
}

/// Reindents the line after typing `c`, if it is one of the language's
/// electric characters (`electric-indent-mode`).
fn electric_indent_char(ed: &mut Editor, c: char) -> CmdResult {
    let Some(lang) = ed.cur().mode.lang() else {
        return Ok(());
    };
    if !noel_syntax::electric(lang, &ed.cur().text, ed.point(), c) {
        return Ok(());
    }
    indent_according_to_mode(ed)
}

/// `indent-according-to-mode`: the language's indentation, or in text
/// mode, `indent-relative`'s.
pub fn indent_according_to_mode(ed: &mut Editor) -> CmdResult {
    let ind = lang_indentation(ed);
    indent_line_as(ed, ind)?;
    python_closes_message(ed);
    Ok(())
}

/// After python-mode indents a line that closes a block, it names the
/// block's first line (`python-info-dedenter-opening-block-message`).
fn python_closes_message(ed: &mut Editor) {
    let lang = noel_syntax::Lang::Python;
    if ed.cur().mode.lang() != Some(lang) {
        return;
    }
    ed.update_syntax();
    let opts = indent_options(ed, lang);
    let pt = ed.point();
    let b = ed.cur();
    let Some(tree) = b.syntax.as_ref().and_then(|s| s.tree()) else {
        return;
    };
    let line = b.text.line_of(pt);
    if let Some(pos) = noel_syntax::closed_block(tree, &b.text, line, &opts) {
        let msg = format!("Closes {}", b.text.slice_string(pos..b.text.eol(pos)));
        ed.message(msg);
    }
}

/// The engine's options for `lang` in the current buffer.
fn indent_options(ed: &Editor, lang: noel_syntax::Lang) -> noel_syntax::IndentOptions {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let mut opts = noel_syntax::IndentOptions::new(lang, tw);
    opts.offset = ed.get::<s::IndentOffset>().max(1) as usize;
    opts
}

/// Indents the current line as `ind` says, outside of `TAB`: a cycling
/// line goes to the first candidate, and a Makefile's recipe tab is left
/// for `TAB` to insert. Without an engine, `indent-relative`.
fn indent_line_as(ed: &mut Editor, ind: Option<Indentation>) -> CmdResult {
    match ind {
        Some(Indentation::Column(c)) => lang_indent_line_to(ed, c),
        Some(Indentation::Cycle(cols)) => {
            lang_indent_line_to(ed, cols.first().copied().unwrap_or(0))
        }
        Some(Indentation::Keep | Indentation::Tab) => Ok(()),
        Some(Indentation::Relative) | None => indent_relative_line(ed),
    }
}

/// Indents the current line to `column` as the mode's indentation
/// function does: CC Mode replaces all of the indentation when its column
/// is wrong, the others, treesit's among them, use `indent-line-to`.
fn lang_indent_line_to(ed: &mut Editor, column: usize) -> CmdResult {
    use noel_syntax::Lang;
    let mode = ed.cur().mode;
    if !mode.treesit() && matches!(mode.lang(), Some(Lang::C | Lang::Proto)) {
        let tw = ed.get::<s::TabWidth>().max(1) as usize;
        let t = &ed.cur().text;
        let bol = t.bol(ed.point());
        if current_indentation(t, bol, tw) != column {
            let ind_end = skip_whitespace(t, bol, t.eol(bol));
            ed.delete_region(bol..ind_end)?;
        }
    }
    indent_line_to(ed, column)
}

/// The language's indentation for the current line (design §15.5), or
/// `None` in text mode and in a language buffer without a syntax tree.
fn lang_indentation(ed: &mut Editor) -> Option<Indentation> {
    let lang = ed.cur().mode.lang()?;
    ed.update_syntax();
    let opts = indent_options(ed, lang);
    let pt = ed.point();
    let b = ed.cur();
    let tree = b.syntax.as_ref()?.tree()?;
    let line = b.text.line_of(pt);
    Some(noel_syntax::indent_line(lang, tree, &b.text, line, &opts))
}

/// Text mode's `indent-relative` for a whole line: indent to the previous
/// line's indentation (0 after a blank line).
fn indent_relative_line(ed: &mut Editor) -> CmdResult {
    let pt = ed.point();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let bol = t.bol(pt);
    let column = if bol == 0 {
        0
    } else {
        let prev = t.bol(bol - 1);
        let prev_eol = t.eol(prev);
        if skip_whitespace(t, prev, prev_eol) == prev_eol {
            0
        } else {
            current_indentation(t, prev, tw)
        }
    };
    indent_line_to(ed, column)
}

/// Display width of a line's indentation (`current-indentation`).
pub fn current_indentation(t: &Text, bol: usize, tw: usize) -> usize {
    let end = skip_whitespace(t, bol, t.eol(bol));
    current_column(t, end, tw)
}

/// `indent-line-to`: changes the current line's indentation to reach
/// `column`, keeping the whitespace that doesn't have to change. Point
/// moves to the end of the indentation if it was inside it, else stays on
/// the same text.
pub fn indent_line_to(ed: &mut Editor, column: usize) -> CmdResult {
    let pt = ed.point();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let bol = t.bol(pt);
    let ind_end = skip_whitespace(t, bol, t.eol(bol));
    let cur = current_column(t, ind_end, tw);
    let (from, ws) = if cur < column {
        // Spaces before a tab stop the new indentation reaches give way
        // to `indent-to`'s tabs.
        let mut from = ind_end;
        if column - cur / tw * tw >= tw {
            while from > bol && t.char_before(from) == Some(' ') {
                from -= 1;
            }
        }
        (from, indent_string(ed, current_column(t, from, tw), column))
    } else if cur > column {
        let (p, reached) = layout::move_to_column(t, bol, column, tw);
        if reached > column {
            // A tab spans the column: it becomes spaces up to it.
            let before = current_column(t, p - 1, tw);
            (p - 1, " ".repeat(column - before))
        } else {
            (p, String::new())
        }
    } else {
        (ind_end, String::new())
    };
    if from < ind_end || !ws.is_empty() {
        ed.replace(from..ind_end, &ws)?;
    }
    if pt <= ind_end {
        ed.set_point(from + ws.len());
    } else {
        ed.set_point(pt - (ind_end - from) + ws.len());
    }
    Ok(())
}

/// Whitespace from column `from` to column `to`, with tabs if
/// `indent-tabs-mode`.
pub fn indent_string(ed: &Editor, from: usize, to: usize) -> String {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    indent_string_with(from, to, ed.get::<s::IndentTabsMode>(), tw)
}

/// [`indent_string`] with the buffer's `indent-tabs-mode` and
/// `tab-width` given.
pub fn indent_string_with(from: usize, to: usize, tabs: bool, tw: usize) -> String {
    if to <= from {
        return String::new();
    }
    let tw = tw.max(1);
    let mut s = String::new();
    let mut col = from;
    if tabs {
        loop {
            let next = (col / tw + 1) * tw;
            if next > to {
                break;
            }
            s.push('\t');
            col = next;
        }
    }
    while col < to {
        s.push(' ');
        col += 1;
    }
    s
}

/// `duplicate-line`: the line inserted again after itself `n` times,
/// the last line given a newline first if it lacks one; point stays, or
/// goes to a copy as `duplicate-line-final-position` says, at its column.
pub fn duplicate_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let count = arg.count();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let pos = t.point();
    let col = current_column(t, pos, tw);
    let line = format!("{}\n", t.slice_string(t.bol(pos)..t.eol(pos)));
    // `forward-line`, which an error inserting leaves point after.
    let next = (t.eol(pos) + 1).min(t.len());
    let at_bol = t.bol(next) == next;
    ed.set_point(next);
    if !at_bol {
        ed.insert("\n")?;
    }
    // `make-list` refuses a negative count.
    if count < 0 {
        return Err(CmdError::user(format!(
            "Wrong type argument: wholenump, {count}"
        )));
    }
    let copies = line.repeat(count as usize);
    if !copies.is_empty() {
        ed.insert(&copies)?;
    }
    let final_position = ed.get::<s::DuplicateLineFinalPosition>();
    if final_position >= 0 {
        ed.set_point(pos);
    }
    if final_position != 0 {
        crate::commands::motion::forward_line(ed, final_position);
        let t = &ed.cur().text;
        let (p, _) = layout::move_to_column(t, t.bol(t.point()), col, tw);
        ed.set_point(p);
    }
    Ok(())
}

/// `indent-to`: inserts whitespace at point to reach `column`.
pub fn indent_to(ed: &mut Editor, column: usize, minimum: usize) -> CmdResult {
    let pt = ed.point();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let col = current_column(&ed.cur().text, pt, tw);
    let target = column.max(col + minimum);
    let s = indent_string(ed, col, target);
    ed.insert(&s)
}

pub fn newline(ed: &mut Editor, n: usize, interactive: bool) -> CmdResult {
    ed.barf_if_read_only()?;
    self_insert(ed, '\n', n)?;
    if interactive && ed.get::<s::ElectricIndentMode>() {
        electric_indent_after_newline(ed)?;
    }
    Ok(())
}

pub fn newline_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if !arg.is_none() && arg.count() < 0 {
        return Err(CmdError::user("Repetition argument has to be non-negative"));
    }
    if arg.count() < 2 {
        ed.undo_auto_amalgamate();
    }
    newline(ed, arg.count() as usize, true)
}

pub fn electric_newline_and_maybe_indent(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if ed.get::<s::ElectricIndentMode>() {
        newline(ed, 1, false)
    } else {
        newline_and_indent(ed, PrefixArg::None)
    }
}

pub fn newline_and_indent(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    // `delete-horizontal-space t`, newline, indent.
    let pt = ed.point();
    let t = &ed.cur().text;
    let mut s = pt;
    while s > 0 && matches!(t.char_before(s), Some(' ' | '\t')) {
        s -= 1;
    }
    if s < pt {
        ed.delete_region(s..pt)?;
    }
    for _ in 0..arg.count().max(1) {
        newline(ed, 1, false)?;
        indent_according_to_mode(ed)?;
    }
    Ok(())
}

pub fn open_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = arg.count();
    if n < 0 {
        return Err(CmdError::user("Repetition argument has to be non-negative"));
    }
    let pt = ed.point();
    newline(ed, n as usize, false)?;
    ed.set_point(pt);
    let eol = ed.cur().text.eol(pt);
    ed.set_point(eol);
    Ok(())
}

pub fn split_line(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let pt = ed.point();
    let t = &ed.cur().text;
    let p = skip_whitespace(t, pt, t.len());
    ed.set_point(p);
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let col = current_column(&ed.cur().text, p, tw);
    newline(ed, 1, false)?;
    indent_to(ed, col, 0)?;
    ed.set_point(p);
    Ok(())
}

/// Emacs's `delete-char`: with `killflag`, kills instead.
pub fn delete_char(ed: &mut Editor, n: i64, killflag: bool) -> CmdResult {
    if n.abs() < 2 {
        ed.undo_auto_amalgamate();
    }
    let t = &ed.cur().text;
    let pt = t.point();
    if killflag {
        // `kill-forward-chars` passes the raw range to `kill-region`.
        let ci = t.char_index(pt) as i64 + 1;
        let target = ci + n;
        if target < 1 || target > t.char_count() as i64 + 1 {
            let name = ed.cur().name.clone();
            return Err(CmdError::user(format!(
                "Args out of range: #<buffer {name}>, {ci}, {target}"
            )));
        }
    }
    let mut p = pt;
    for _ in 0..n.unsigned_abs() {
        if n > 0 {
            if p >= t.len() {
                return Err(CmdError::user("End of buffer"));
            }
            p = t.next_grapheme(p);
        } else {
            if p == 0 {
                return Err(CmdError::user("Beginning of buffer"));
            }
            p = t.prev_char_pos(p);
        }
    }
    if killflag {
        return kill::kill_region_between(ed, pt, p);
    }
    let r = pt.min(p)..pt.max(p);
    ed.delete_region(r)
}

pub fn delete_char_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    delete_char(ed, arg.count(), !arg.is_none())
}

fn delete_active_region(ed: &mut Editor, arg: PrefixArg) -> Option<CmdResult> {
    if arg.count() == 1 && ed.region_active() && ed.get::<s::DeleteActiveRegion>() {
        let r = ed.cur().region().unwrap();
        ed.deactivate_mark = true;
        return Some(ed.delete_region(r));
    }
    None
}

pub fn delete_forward_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if let Some(r) = delete_active_region(ed, arg) {
        return r;
    }
    delete_char(ed, arg.count(), !arg.is_none())
}

pub fn delete_backward_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if let Some(r) = delete_active_region(ed, arg) {
        return r;
    }
    let n = arg.count();
    let pt = ed.point();
    let overwrite = ed.cur().overwrite
        && n > 0
        && !matches!(ed.char_before(pt), Some('\t' | '\n'))
        && pt < ed.text_len()
        && ed.char_at(pt) != Some('\n');
    if overwrite {
        let tw = ed.get::<s::TabWidth>().max(1) as usize;
        let ocol = current_column(&ed.cur().text, pt, tw);
        delete_char(ed, -n, !arg.is_none())?;
        let p = ed.point();
        let col = current_column(&ed.cur().text, p, tw);
        ed.insert(&" ".repeat(ocol.saturating_sub(col)))?;
        ed.set_point(p);
        return Ok(());
    }
    delete_char(ed, -n, !arg.is_none())
}

pub fn quoted_insert(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let k = ed.read_key(Some("C-q-"))?;
    // Octal digits give a character code (`read-quoted-char`); a non-digit
    // ends the code and is read again, and RET ends it and is dropped.
    if let KeyCode::Char(d @ '0'..='7') = k.code
        && k.mods.is_empty()
    {
        let mut code = d as u32 - '0' as u32;
        loop {
            let k = ed.read_key(None)?;
            match k.code {
                KeyCode::Char(d @ '0'..='7') if k.mods.is_empty() => {
                    code = code * 8 + (d as u32 - '0' as u32)
                }
                KeyCode::Ret => break,
                _ => {
                    ed.unread.push_front(Input::Key(k));
                    break;
                }
            }
        }
        let c = char::from_u32(code).unwrap_or('\u{fffd}');
        for _ in 0..arg.count().max(0) {
            ed.insert(&c.to_string())?;
        }
        return Ok(());
    }
    let c = match k.code {
        KeyCode::Char(c) if k.mods.is_empty() => c,
        KeyCode::Char(c)
            if k.mods == crate::key::Mods::CTRL
                && (c.is_ascii_alphabetic() || "@[\\]^_".contains(c)) =>
        {
            ((c.to_ascii_uppercase() as u8) & 0x1f) as char
        }
        KeyCode::Char('?') if k.mods == crate::key::Mods::CTRL => '\x7f',
        KeyCode::Tab => '\t',
        KeyCode::Ret => '\r',
        KeyCode::Esc => '\x1b',
        KeyCode::Del => '\x7f',
        _ => {
            return Err(CmdError::user(format!("{} is not a valid character", k)));
        }
    };
    let n = arg.count();
    for _ in 0..n.max(0) {
        ed.insert(&c.to_string())?;
    }
    Ok(())
}

pub fn overwrite_mode(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let on = if arg.is_none() {
        !ed.cur().overwrite
    } else {
        arg.count() > 0
    };
    ed.cur_mut().overwrite = on;
    ed.message(format!(
        "Overwrite mode {} in current buffer",
        if on { "enabled" } else { "disabled" }
    ));
    Ok(())
}

/// `indent-next-tab-stop` with `tab-stop-list` nil: every `tab-width`.
pub fn next_tab_stop(ed: &Editor, column: usize) -> usize {
    let stops: Vec<usize> = ed
        .get::<s::TabStopList>()
        .iter()
        .filter_map(|s| s.parse().ok())
        .collect();
    if let Some(&s) = stops.iter().find(|&&s| s > column) {
        return s;
    }
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let (last, step) = match stops.len() {
        0 => (0, tw),
        1 => (stops[0], tw),
        n => (stops[n - 1], stops[n - 1] - stops[n - 2]),
    };
    last + step * (1 + (column.saturating_sub(last)) / step.max(1))
}

pub fn tab_to_tab_stop(ed: &mut Editor) -> CmdResult {
    let pt = ed.point();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let col = current_column(&ed.cur().text, pt, tw);
    let next = next_tab_stop(ed, col);
    // `(delete-horizontal-space t)`, then indent to the stop.
    let t = &ed.cur().text;
    let mut s = pt;
    while s > 0 && matches!(t.char_before(s), Some(' ' | '\t')) {
        s -= 1;
    }
    if s < pt {
        ed.delete_region(s..pt)?;
    }
    indent_to(ed, next, 0)
}

pub fn tab_to_tab_stop_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    tab_to_tab_stop(ed)
}

/// `indent-relative`: indents to the next indentation point of the
/// previous nonblank line, or the next tab stop if there is none.
pub fn indent_relative(ed: &mut Editor, first_only: bool) -> CmdResult {
    let pt = ed.point();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let start_col = current_column(t, pt, tw);
    // The previous nonblank line (`^[^\n]` searching backward).
    let mut indent = None;
    let mut b = t.bol(pt);
    while b > 0 {
        b = t.bol(b - 1);
        if t.eol(b) > b {
            let end = t.eol(b);
            let (mut p, col) = layout::move_to_column(t, b, start_col, tw);
            if col > start_col {
                p = t.prev_char_pos(p);
            }
            if !matches!(t.char_at(p), Some(' ' | '\t')) && !first_only {
                while p < end && !matches!(t.char_at(p), Some(' ' | '\t')) {
                    p = t.next_char_pos(p);
                }
            }
            p = skip_whitespace(t, p, end);
            if p != end {
                indent = Some(current_column(t, p, tw));
            }
            break;
        }
    }
    match indent {
        Some(col) => {
            let opoint = ed.point();
            indent_to(ed, col, 0)?;
            if opoint > ed.point() {
                ed.set_point(opoint);
            }
            Ok(())
        }
        None => tab_to_tab_stop(ed),
    }
}

pub fn indent_relative_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    indent_relative(ed, !arg.is_none())
}

/// `indent-for-tab-command` in text mode (`tab-always-indent` t, and
/// `indent-line-function` `indent-relative`).
pub fn indent_for_tab_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.region_active() {
        let r = ed.cur().region().unwrap();
        return indent_region_lines(ed, r);
    }
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let bol = ed.cur().text.bol(ed.point());
    let old = current_indentation(&ed.cur().text, bol, tw);
    let column = match lang_indentation(ed) {
        Some(Indentation::Column(c)) => c,
        Some(Indentation::Cycle(cols)) if !cols.is_empty() => {
            if ed.last_command == ed.this_command {
                next_candidate(&cols, old)
            } else {
                cols[0]
            }
        }
        Some(Indentation::Cycle(_) | Indentation::Keep) => return Ok(()),
        Some(Indentation::Tab) => return insert_tab(ed, arg),
        Some(Indentation::Relative) | None => return indent_relative(ed, false),
    };
    lang_indent_line_to(ed, column)?;
    python_closes_message(ed);
    // With a prefix argument, shift the rest of the sexp that starts on
    // this line by as much.
    let delta = column as i64 - old as i64;
    if !arg.is_none() && delta != 0 {
        let bol = ed.cur().text.bol(ed.point());
        if let Ok(end) = ed.structure().forward_sexp(bol, 1) {
            let next = (ed.cur().text.eol(bol) + 1).min(ed.text_len());
            if next < end {
                indent_rigidly_by(ed, next, end, delta)?;
            }
        }
    }
    Ok(())
}

/// The column repeated `TAB` moves a cycling line to: the candidate after
/// its column, wrapping around, or the first one below it.
fn next_candidate(cols: &[usize], column: usize) -> usize {
    match cols.iter().position(|&c| c == column) {
        Some(i) => cols[(i + 1) % cols.len()],
        None => cols
            .iter()
            .copied()
            .find(|&c| c < column)
            .unwrap_or(cols[0]),
    }
}

/// `insert-tab`: a tab, or with `indent-tabs-mode` off, spaces to the
/// next tab stop; with a prefix argument, that many.
fn insert_tab(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = arg.count().max(0) as usize;
    if ed.get::<s::IndentTabsMode>() {
        return ed.insert(&"\t".repeat(n));
    }
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let col = current_column(&ed.cur().text, ed.point(), tw);
    indent_to(ed, tw * (n + col / tw), 0)
}

pub fn indent_region(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let Some(r) = ed.cur().region() else {
        return Err(CmdError::user(
            "The mark is not set now, so there is no region",
        ));
    };
    if !arg.is_none() {
        return indent_region_to(ed, r, arg.count().max(0) as usize);
    }
    indent_region_lines(ed, r)
}

/// Whether the mode's `indent-region-function` is treesit's: the
/// tree-sitter modes with indentation rules, but for bash-ts-mode, which
/// indents as sh-mode does, and python-ts-mode, which has python-mode's.
fn treesit_indent_region(mode: crate::buffer::Mode) -> bool {
    use noel_syntax::{IndentStrategy, Lang};
    mode.treesit()
        && mode.lang().is_some_and(|l| {
            !matches!(l, Lang::Bash | Lang::Python) && l.info().indent != IndentStrategy::None
        })
}

/// What `indent-region` reports when done: CC Mode's progress message,
/// `indent-region-line-by-line`'s, or none for python-mode's
/// `indent-region-function` and treesit's, which bash-ts-mode doesn't
/// use (it indents as sh-mode does).
fn indent_region_message(ed: &mut Editor) {
    use noel_syntax::Lang;
    let mode = ed.cur().mode;
    if mode.treesit() && mode.lang() != Some(Lang::Bash) {
        return;
    }
    match ed.cur().mode.lang() {
        Some(Lang::Python) => {}
        Some(Lang::C | Lang::Proto) => ed.message("Indenting region... done"),
        _ => ed.message("Indenting region...done"),
    }
}

/// `indent-region` with a column: each line that starts in the region is
/// indented to it, and blank lines are emptied.
fn indent_region_to(ed: &mut Editor, r: std::ops::Range<usize>, column: usize) -> CmdResult {
    let p = ed.point();
    let pt = ed
        .cur_mut()
        .text
        .add_marker(p, noel_text::Insertion::StayBefore);
    let end = ed
        .cur_mut()
        .text
        .add_marker(r.end, noel_text::Insertion::StayBefore);
    let t = &ed.cur().text;
    let mut bol = if t.bol(r.start) == r.start {
        r.start
    } else {
        (t.eol(r.start) + 1).min(t.len())
    };
    while bol < ed.cur().text.marker_pos(end) {
        let t = &ed.cur().text;
        let eol = t.eol(bol);
        let ind_end = skip_whitespace(t, bol, eol);
        let ws = if ind_end == eol {
            String::new()
        } else {
            indent_string(ed, 0, column)
        };
        ed.replace(bol..ind_end, &ws)?;
        let t = &ed.cur().text;
        let eol = t.eol(bol);
        if eol >= t.len() {
            break;
        }
        bol = eol + 1;
    }
    let p = ed.cur().text.marker_pos(pt);
    ed.cur_mut().text.remove_marker(pt);
    ed.cur_mut().text.remove_marker(end);
    ed.set_point(p);
    ed.deactivate_mark = true;
    Ok(())
}

/// `indent-region-line-by-line`: indents each line from the one holding
/// the region's start up to its end, except empty ones, as
/// `indent-according-to-mode` would. A cycling line whose column is a
/// candidate keeps it, where python-mode's and yaml-mode's would move a
/// line into the block above, and a Makefile recipe line is left alone.
/// In Python, the lines python-mode's `indent-region` skips are too, and
/// in the tree-sitter modes whose `indent-region` is treesit's, the lines
/// of only blanks.
pub(crate) fn indent_region_lines(ed: &mut Editor, r: std::ops::Range<usize>) -> CmdResult {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let p = ed.point();
    let pt = ed
        .cur_mut()
        .text
        .add_marker(p, noel_text::Insertion::StayBefore);
    let end = ed
        .cur_mut()
        .text
        .add_marker(r.end, noel_text::Insertion::StayBefore);
    let mut line = ed.cur().text.line_of(r.start);
    let mut result = Ok(());
    let treesit_region = treesit_indent_region(ed.cur().mode);
    loop {
        let t = &ed.cur().text;
        if line >= t.line_count() {
            break;
        }
        let bol = t.line_start(line);
        if bol >= t.marker_pos(end) {
            break;
        }
        let skip = ed
            .cur()
            .mode
            .lang()
            .is_some_and(|l| noel_syntax::region_skips(l, t, line));
        // treesit's indent-region leaves a line of only blanks alone.
        let blank = treesit_region && {
            let mut p = bol;
            while matches!(t.byte_at(p), Some(b' ' | b'\t')) {
                p += 1;
            }
            p == t.eol(bol)
        };
        if t.eol(bol) > bol && !skip && !blank {
            ed.set_point(bol);
            let ind = lang_indentation(ed);
            let r = match ind {
                Some(Indentation::Cycle(cols))
                    if cols.contains(&current_indentation(&ed.cur().text, bol, tw)) =>
                {
                    Ok(())
                }
                ind => indent_line_as(ed, ind),
            };
            if let Err(e) = r {
                result = Err(e);
                break;
            }
        }
        line += 1;
    }
    let p = ed.cur().text.marker_pos(pt);
    ed.cur_mut().text.remove_marker(pt);
    ed.cur_mut().text.remove_marker(end);
    ed.set_point(p);
    ed.deactivate_mark = true;
    if result.is_ok() {
        indent_region_message(ed);
    }
    result
}

/// Deletes spaces and tabs around point (`delete-space--internal`).
fn delete_space(ed: &mut Editor, chars: &[char], backward_only: bool) -> CmdResult {
    let pt = ed.point();
    let t = &ed.cur().text;
    let mut start = pt;
    while start > 0 && t.char_before(start).is_some_and(|c| chars.contains(&c)) {
        start -= t.char_before(start).unwrap().len_utf8();
    }
    let mut end = pt;
    if !backward_only {
        while t.char_at(end).is_some_and(|c| chars.contains(&c)) {
            end += 1;
        }
    }
    if start < end {
        ed.delete_region(start..end)?;
    }
    Ok(())
}

pub fn delete_horizontal_space(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    delete_space(ed, &[' ', '\t'], !arg.is_none())
}

pub fn just_one_space_n(ed: &mut Editor, n: i64) -> CmdResult {
    let chars: &[char] = if n < 0 {
        &[' ', '\t', '\n', '\r']
    } else {
        &[' ', '\t']
    };
    let mut num = n.unsigned_abs() as usize;
    let pt = ed.point();
    let t = &ed.cur().text;
    let mut p = pt;
    while p > 0 && t.char_before(p).is_some_and(|c| chars.contains(&c)) {
        p -= 1;
    }
    // Keep up to `num` existing spaces.
    let mut mid = p;
    while num > 0 && t.char_at(mid) == Some(' ') {
        mid += 1;
        num -= 1;
    }
    let mut end = mid;
    while t.char_at(end).is_some_and(|c| chars.contains(&c)) {
        end += 1;
    }
    ed.set_point(mid);
    ed.delete_region(mid..end)?;
    ed.insert(&" ".repeat(num))
}

pub fn just_one_space(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    just_one_space_n(ed, arg.count())
}

/// `cycle-spacing` with the default actions: just one space, then delete
/// all space, then restore.
pub fn cycle_spacing(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    const KEY: &str = "cycle-spacing";
    let repeat = ed.last_command == Some(KEY) && ed.cycle_spacing.is_some();
    if !repeat {
        let pt = ed.point();
        let t = &ed.cur().text;
        let ws = [' ', '\t', '\n', '\r'];
        let mut start = pt;
        while start > 0 && t.char_before(start).is_some_and(|c| ws.contains(&c)) {
            start -= 1;
        }
        let mut end = pt;
        while t.char_at(end).is_some_and(|c| ws.contains(&c)) {
            end += 1;
        }
        ed.cycle_spacing = Some(crate::editor::CycleSpacing {
            orig_pos: pt,
            whitespace: t.slice_string(start..end),
            n: arg,
            step: 0,
        });
    }
    let mut ctx = ed.cycle_spacing.clone().unwrap();
    // Restore the original whitespace first.
    let pt = ed.point();
    let t = &ed.cur().text;
    let ws = [' ', '\t', '\n', '\r'];
    let mut start = pt;
    while start > 0 && t.char_before(start).is_some_and(|c| ws.contains(&c)) {
        start -= 1;
    }
    let mut end = pt;
    while t.char_at(end).is_some_and(|c| ws.contains(&c)) {
        end += 1;
    }
    ed.replace(start..end, &ctx.whitespace)?;
    ed.set_point(ctx.orig_pos);
    match ctx.step % 3 {
        0 => just_one_space_n(ed, ctx.n.count())?,
        1 => {
            let include_newlines = ctx.n == PrefixArg::Minus || ctx.n.count() < 0;
            let chars: &[char] = if include_newlines {
                &[' ', '\t', '\r', '\n']
            } else {
                &[' ', '\t']
            };
            delete_space(ed, chars, false)?;
        }
        _ => {}
    }
    ctx.step += 1;
    ed.cycle_spacing = Some(ctx);
    Ok(())
}

fn line_blank(t: &Text, bol: usize) -> bool {
    let eol = t.eol(bol);
    skip_whitespace(t, bol, eol) == eol
}

/// Whitespace in the syntax table of the Emacs mode `mode` stands in for,
/// less the form feed, which `delete-trailing-whitespace` keeps. That's
/// the standard syntax table's whitespace, no-break space included,
/// except that cc-mode's tables (c-mode, js-mode, typescript-mode,
/// protobuf-mode), rust-mode's, conf-toml-mode's and java-ts-mode's make
/// a carriage return end a comment, and c-ts-mode's and java-ts-mode's
/// make a no-break space punctuation.
fn is_trailing_whitespace(mode: crate::buffer::Mode, c: char) -> bool {
    use noel_syntax::Lang::*;
    let lang = mode.lang();
    match c {
        '\u{a0}' => !matches!(lang, Some(C | Java)),
        ' ' | '\t' | '\u{2000}'..='\u{200b}' | '\u{202f}' | '\u{205f}' | '\u{3000}' => true,
        '\r' => !matches!(
            lang,
            Some(C | Java | JavaScript | TypeScript | Tsx | Proto | Rust | Toml)
        ),
        _ => false,
    }
}

pub fn delete_trailing_whitespace(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let region = if ed.region_active() {
        ed.cur().region().filter(|r| !r.is_empty())
    } else {
        None
    };
    let (start, end) = match &region {
        Some(r) => (r.start, r.end),
        None => (0, ed.cur().len()),
    };
    let mode = ed.cur().mode;
    let end = ed
        .cur_mut()
        .text
        .add_marker(end, noel_text::Insertion::StayBefore);
    let result = (|| -> CmdResult {
        // Each line that ends within the region, and whose last character
        // is in it, loses all the whitespace at its end, even before the
        // region's start.
        let mut pos = start;
        loop {
            let t = &ed.cur().text;
            let eol = t.eol(pos);
            if eol > t.marker_pos(end) {
                break;
            }
            let mut b = eol;
            if eol > start {
                let bol = t.bol(pos);
                while b > bol {
                    let p = t.prev_char_pos(b);
                    match t.char_at(p) {
                        Some(c) if is_trailing_whitespace(mode, c) => b = p,
                        _ => break,
                    }
                }
            }
            if b < eol {
                ed.delete_region(b..eol)?;
            }
            let t = &ed.cur().text;
            if b >= t.len() {
                break;
            }
            pos = b + 1;
        }
        Ok(())
    })();
    ed.cur_mut().text.remove_marker(end);
    result?;
    if region.is_none() {
        // The empty lines at the end, all but one newline.
        let t = &ed.cur().text;
        let len = t.len();
        let mut q = len;
        while q > 0 && t.byte_at(q - 1) == Some(b'\n') {
            q -= 1;
        }
        if len - q >= 2 {
            ed.delete_region(q + 1..len)?;
        }
    }
    Ok(())
}

pub fn delete_blank_lines(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let pt = ed.point();
    let t = &ed.cur().text;
    let bol = t.bol(pt);
    let thisblank = line_blank(t, bol);
    let next_blank = {
        let e = t.eol(bol);
        e < t.len() && line_blank(t, e + 1)
    };
    let singleblank = thisblank && !next_blank && (bol == 0 || !line_blank(t, t.bol(bol - 1)));
    if thisblank {
        let mut from = bol;
        if singleblank {
            let e = t.eol(bol);
            from = if e < t.len() { e + 1 } else { t.len() };
        }
        // Back to after the last non-blank character before.
        let mut q = from;
        let to = loop {
            if q == 0 {
                break 0;
            }
            q = t.prev_char_pos(q);
            if !matches!(t.char_at(q), Some(' ' | '\t' | '\n')) {
                let e = t.eol(q);
                break if e < t.len() { e + 1 } else { t.len() };
            }
        };
        ed.set_point(from);
        ed.delete_region(to.min(from)..from.max(to))?;
    }
    if !(thisblank && singleblank) {
        let t = &ed.cur().text;
        let pt = ed.point();
        let e = t.eol(pt);
        let start = if e < t.len() { e + 1 } else { t.len() };
        let mut q = start;
        let end = loop {
            match t.char_at(q) {
                None => break t.len(),
                Some(' ' | '\t' | '\n') => q += 1,
                Some(_) => break t.bol(q),
            }
        };
        if end > start {
            let keep = ed.point();
            ed.delete_region(start..end)?;
            ed.set_point(keep);
        }
    }
    // A blank line left at the very end goes too.
    let t = &ed.cur().text;
    let pt = ed.point();
    if t.bol(pt) == pt {
        let e = t.eol(pt);
        if line_blank(t, pt) && e < t.len() && e + 1 == t.len() {
            let len = t.len();
            ed.delete_region(pt..len)?;
        }
    }
    Ok(())
}

/// `fixup-whitespace`: one space at a join, none at a line start or
/// before a closing or after an opening delimiter.
fn fixup_whitespace(ed: &mut Editor) -> CmdResult {
    let keep = ed.point();
    delete_space(ed, &[' ', '\t'], false)?;
    let p = ed.point();
    let t = &ed.cur().text;
    let at_bol = t.bol(p) == p;
    let at_eol = matches!(t.char_at(p), None | Some('\n'));
    let close = matches!(t.char_at(p), Some(')' | ']' | '}'));
    let before = t.char_before(p);
    let after_open = matches!(before, Some('(' | '[' | '{' | '\n') | None) || before == Some('\'');
    if !(at_bol || at_eol || close || after_open) {
        ed.insert(" ")?;
        ed.set_point(p);
    }
    let _ = keep;
    Ok(())
}

pub fn delete_indentation(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.deactivate_mark = true;
    // `use-region-p`: an empty region is no region to join the lines of.
    let region = crate::commands::replace::use_region(ed);
    let beg: isize;
    if let (Some(r), true) = (region.clone(), arg.is_none()) {
        ed.set_point(r.start);
        let eol = ed.cur().text.eol(r.start);
        if r.end > eol {
            ed.set_point(r.end);
        }
        beg = r.start as isize;
    } else {
        let pt = ed.point();
        let t = &ed.cur().text;
        let bol = t.bol(pt);
        let line_bol = if arg.is_none() {
            bol
        } else {
            let e = t.eol(pt);
            if e < t.len() { e + 1 } else { t.len() }
        };
        beg = line_bol as isize - 1;
        if !arg.is_none() {
            motion::forward_line(ed, 1);
        }
    }
    loop {
        let pt = ed.point();
        let bol = ed.cur().text.bol(pt) as isize;
        if bol <= beg {
            break;
        }
        ed.set_point(bol as usize);
        if ed.char_before(bol as usize) != Some('\n') {
            break;
        }
        ed.delete_region(bol as usize - 1..bol as usize)?;
        fixup_whitespace(ed)?;
    }
    Ok(())
}

fn region_lines(ed: &Editor) -> Result<(usize, usize), CmdError> {
    let r = ed.region_or_error()?;
    Ok((r.start, r.end))
}

/// Shifts the indentation of every line starting in `start..end` by
/// `delta` columns (`indent-rigidly`).
pub fn indent_rigidly_by(ed: &mut Editor, start: usize, end: usize, delta: i64) -> CmdResult {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let mut line = t.line_of(start);
    if t.bol(start) != start {
        line += 1;
    }
    let end_marker = ed
        .cur_mut()
        .text
        .add_marker(end, noel_text::Insertion::StayBefore);
    let pt_marker = ed.cur_mut().text.point();
    let _ = pt_marker;
    loop {
        let t = &ed.cur().text;
        let end = t.marker_pos(end_marker);
        let bol = t.line_start(line);
        if bol >= end || line >= t.line_count() {
            break;
        }
        let eol = t.eol(bol);
        let ind_end = skip_whitespace(t, bol, eol);
        let indent = current_column(t, ind_end, tw) as i64;
        let new = if ind_end == eol {
            String::new()
        } else {
            indent_string(ed, 0, (indent + delta).max(0) as usize)
        };
        ed.replace(bol..ind_end, &new)?;
        line += 1;
    }
    ed.cur_mut().text.remove_marker(end_marker);
    Ok(())
}

pub fn indent_rigidly(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let (start, end) = region_lines(ed)?;
    if arg.is_none() {
        // The interactive mode: arrows adjust the indentation.
        ed.transient_map = ed.keymaps.by_name("indent-rigidly-map");
        ed.message("Indent region with <left>, <right>, <S-left>, or <S-right>.");
        return Ok(());
    }
    indent_rigidly_by(ed, start, end, arg.count())?;
    Ok(())
}

fn rigid_step(ed: &mut Editor, f: impl Fn(&Editor, i64) -> i64) -> CmdResult {
    let (start, end) = region_lines(ed)?;
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    // The current indentation is the smallest of the lines'.
    let mut cur: Option<usize> = None;
    let first = t.line_of(start);
    let last = t.line_of(end);
    for l in first..=last {
        let bol = t.line_start(l);
        if bol >= end && l > first {
            break;
        }
        let eol = t.eol(bol);
        if !line_blank(t, bol) {
            let ind = current_indentation(t, bol, tw);
            cur = Some(cur.map_or(ind, |c| c.min(ind)));
        }
        let _ = eol;
    }
    let cur = cur.unwrap_or(0) as i64;
    let target = f(ed, cur);
    indent_rigidly_by(ed, start, end, target - cur)?;
    ed.transient_map = ed.keymaps.by_name("indent-rigidly-map");
    Ok(())
}

pub fn indent_rigidly_left(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    rigid_step(ed, |_, c| c - 1)
}

pub fn indent_rigidly_right(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    rigid_step(ed, |_, c| c + 1)
}

pub fn indent_rigidly_left_to_tab_stop(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    rigid_step(ed, |ed, c| {
        let tw = ed.get::<s::TabWidth>().max(1);
        if c <= 0 { 0 } else { ((c - 1) / tw) * tw }
    })
}

pub fn indent_rigidly_right_to_tab_stop(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    rigid_step(ed, |ed, c| next_tab_stop(ed, c.max(0) as usize) as i64)
}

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
    // Emacs's `casify_region` changes the text it is given, whether or
    // not the case differs: the buffer is modified and undo has it.
    if !range.is_empty() {
        let pt = ed.point();
        ed.replace(range.clone(), &out)?;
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
        if ed.char_before(ed.point()) != Some('\n') {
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
    if t.eol(pt) == pt && pt > 0 {
        ed.set_point(t.prev_char_pos(pt));
    }
    transpose_subr(ed, mover_chars, arg.count())
}

pub fn transpose_words(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    transpose_subr(ed, mover_words, arg.count())
}

pub fn transpose_lines(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    transpose_subr(ed, mover_lines, arg.count())
}

pub fn zap_to_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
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
    let mut found = None;
    let mut remaining = n.unsigned_abs();
    if n > 0 {
        for (p, ch) in t.chars_from(pt) {
            if eq(ch) {
                remaining -= 1;
                if remaining == 0 {
                    found = Some(p + ch.len_utf8());
                    break;
                }
            }
        }
    } else if n < 0 {
        for (p, ch) in t.chars_before(pt) {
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

fn count_sentences(t: &Text, start: usize, end: usize, double: bool) -> usize {
    let sub = Text::from_str(&t.slice_string(start..end));
    let mut n = 0;
    let mut prev = 0;
    loop {
        let next = motion::forward_sentence(&sub, prev, 1, double);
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
fn count_words_format(ed: &Editor, what: &str, start: usize, end: usize) -> String {
    let t = &ed.cur().text;
    let lines = count_lines(t, start, end);
    let sentences = count_sentences(t, start, end, ed.get::<s::SentenceEndDoubleSpace>());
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

pub fn count_words_region(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if !arg.is_none() {
        let len = ed.text_len();
        let msg = count_words_format(ed, "Buffer", 0, len);
        ed.message(msg);
        return Ok(());
    }
    let r = ed.region_or_error()?;
    if r.is_empty() {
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
        count_words_format(ed, "Buffer", 0, len)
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
        c if (c as u32) < 32 => format!("C-{}", ((c as u8) + b'`') as char),
        c => c.to_string(),
    }
}

pub fn what_cursor_position(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    // In the minibuffer, Emacs counts the prompt, which is buffer text.
    let (pchars, pcols) = match (&ed.mini, ed.current == ed.minibuffer) {
        (Some(m), true) => (
            m.prompt.chars().count(),
            unicode_width::UnicodeWidthStr::width(m.prompt.as_str()),
        ),
        _ => (0, 0),
    };
    let t = &ed.cur().text;
    let pt = t.point();
    let pos = t.char_index(pt) + 1 + pchars;
    let total = t.char_count() + pchars;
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
    let msg = match t.char_at(pt) {
        None => format!("point={pos} of {total} (EOB) column={col}{hs}"),
        Some(c) => {
            let code = c as u32;
            let enc = if code >= 128 {
                let mut buf = [0u8; 4];
                let bytes = c.encode_utf8(&mut buf).as_bytes();
                if bytes.len() > 1 {
                    ", file ...".to_string()
                } else {
                    format!(", file #x{:02X}", bytes[0])
                }
            } else {
                String::new()
            };
            let shown = if code < 128 {
                char_description(c)
            } else {
                c.to_string()
            };
            format!(
                "Char: {shown} ({code}, #o{code:o}, #x{code:x}{enc}) point={pos} of {total} ({percent}%) column={col}{hs}"
            )
        }
    };
    // With a prefix argument, the details in *Help* too (`describe-char`),
    // but for the end of the buffer; the message is about this buffer's
    // character even where the help window is then selected.
    if !arg.is_none() && ed.cur().text.char_at(ed.point()).is_some() {
        crate::commands::help::describe_char(ed, PrefixArg::None)?;
    }
    ed.message(msg);
    Ok(())
}

pub fn xterm_paste(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let Some(text) = ed.paste.take() else {
        return Ok(());
    };
    // Like `xterm-paste' with `xterm-store-paste-on-kill-ring': onto the
    // kill ring, then yank.
    kill::kill_new(ed, text, false);
    kill::yank(ed, PrefixArg::None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_count() {
        let t = Text::from_str("a\nb\nc");
        assert_eq!(count_lines(&t, 0, 5), 3);
        assert_eq!(count_lines(&t, 0, 4), 2);
        assert_eq!(count_lines(&t, 0, 0), 0);
    }
}
