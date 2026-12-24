//! Inserting and deleting text, indentation, case, transposition, and
//! information commands.

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::kill;
use crate::commands::motion::{self, skip_whitespace};
use crate::display::layout::{self, current_column};
use crate::editor::{Editor, Input};
use crate::key::KeyCode;
use crate::settings::s;
use noel_text::Text;

pub use super::indent::*;
pub use super::transform::*;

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
            "sgml-maybe-name-self",
            sgml_maybe_name_self,
            CH,
            "",
            "Insert the character typed to run this command, once whatever the\nprefix argument."
        ),
        cmd!(
            "sgml-slash",
            sgml_slash,
            CmdFlags::NONE,
            "ARG",
            "Insert a slash, or as many as the prefix argument says."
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
            // Checks read-only itself. A prefixed DEL can copy the prompt.
            CmdFlags::NONE,
            "N &optional KILLFLAG",
            "Delete the character before point, or the active region.\nWith a prefix argument, delete that many characters and save them in\nthe kill ring."
        ),
        cmd!(
            "python-indent-dedent-line-backspace",
            python_indent_dedent_line_backspace,
            CH,
            "N",
            "At the end of Python indentation, dedent to the next outer level.\nElse delete backward as usual."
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
            CH | CmdFlags::HANDLES_PROMPT,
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
            CH | CmdFlags::HANDLES_PROMPT,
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
            CH | CmdFlags::HANDLES_PROMPT,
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
            CH | CmdFlags::HANDLES_PROMPT,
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

/// `sgml-maybe-name-self`, which sgml-mode has on the characters from
/// 128 to 255. Without `sgml-name-8bit-mode`, which noel doesn't have, it
/// is `(self-insert-command 1)`: the prefix argument counts for nothing.
pub fn sgml_maybe_name_self(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    self_insert_command(ed, PrefixArg::None)
}

/// `sgml-slash`, which sgml-mode has on `/`. It inserts as `insert-char`
/// does and not as a typed character: on its own to undo, before the
/// text in Overwrite mode and not over it, and nothing for a count
/// below one. Emacs also blinks the `/` that ends a start tag before
/// this one (`<a/text/`, SGML's short form of an element), which noel
/// doesn't.
pub fn sgml_slash(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    match arg.count() {
        n if n > 0 => ed.insert(&"/".repeat(n as usize)),
        _ => Ok(()),
    }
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
    let quit = ed.frontend.quit_flag();
    let Some(m) = ed.structure().blink_open_until(pt, || {
        quit.as_ref()
            .is_some_and(|q| q.load(std::sync::atomic::Ordering::Relaxed))
    }) else {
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

/// Elixir strips the closing delimiter's margin from every heredoc
/// line. When a newline splits that margin, move it intact to the new
/// line. Trimming even one space could change the entire literal.
pub(super) fn elixir_margin_after_newline(ed: &mut Editor) -> Result<bool, CmdError> {
    let pt = ed.point();
    let t = &ed.cur().text;
    if ed.cur().mode.lang() != Some(noel_syntax::Lang::Elixir)
        || pt == t.point_min()
        || t.char_before(pt) != Some('\n')
    {
        return Ok(false);
    }
    let start = t.bol(pt - 1);
    let quote = skip_whitespace(t, pt, t.line_limit(pt));
    if start < t.point_min()
        || quote + 3 > t.point_max()
        || !(t.starts_with_at(quote, "\"\"\"") || t.starts_with_at(quote, "'''"))
        || skip_whitespace(t, start, pt - 1) != pt - 1
    {
        return Ok(false);
    }
    let closing = ed
        .structure()
        .tree
        .and_then(|tree| tree.root_node().descendant_for_byte_range(quote, quote + 3))
        .and_then(|n| n.parent())
        .is_some_and(|n| {
            matches!(n.kind(), "string" | "charlist" | "sigil")
                && n.start_byte() < start
                && n.end_byte() == quote + 3
        });
    if !closing {
        return Ok(false);
    }
    if start < pt - 1 {
        let margin = ed.cur().text.slice_string(start..pt - 1);
        ed.replace(start..pt, &format!("\n{margin}"))?;
    }
    ed.set_point(quote);
    Ok(true)
}

/// What `electric-indent-post-self-insert-function` does after a newline:
/// reindent the line the newline ends, where the mode can (design §15.5),
/// delete trailing whitespace before the newline, then indent the new
/// line.
fn electric_indent_after_newline(ed: &mut Editor) -> CmdResult {
    use noel_syntax::Lang;
    if elixir_margin_after_newline(ed)? {
        return Ok(());
    }
    // With a zero count the break is the one before the current
    // line. Reindent both sides of it just as for a newly typed RET.
    let pt = ed.cur().text.line_beginning(ed.point());
    ed.set_point(pt);
    if pt == ed.point_min() {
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
        let ind = lang_indentation(ed);
        // Electric indentation stops silently if these modes' indentation
        // functions fail on the line just ended. Its blanks stay put.
        if matches!(ind, Some(noel_syntax::Indentation::Error(_)))
            && matches!(
                ed.cur().mode.lang(),
                Some(Lang::C | Lang::Cpp | Lang::GoMod | Lang::GoWork | Lang::Java | Lang::Lua)
            )
        {
            ed.set_point(pt);
            return Ok(());
        }
        if let Some(ind) = ind
            && let Err(e) = indent_line_as(ed, Some(ind))
        {
            // An error ends it there, the new line as it is.
            let start = ed.cur().text.line_start(line);
            ed.set_point(start);
            return Err(e);
        }
        let start = ed.cur().text.line_start(line);
        ed.set_point(start);
    }
    // `(delete-horizontal-space t)` at the end of the previous line.
    let nl = ed.point() - 1;
    let t = &ed.cur().text;
    let mut s = nl;
    while s > t.point_min() && matches!(t.char_before(s), Some(' ' | '\t')) {
        s -= 1;
    }
    if s < nl {
        ed.delete_region(s..nl)?;
    }
    shell_newline_message(ed, s);
    if matches!(
        ed.cur().mode.lang(),
        Some(Lang::C | Lang::Cpp | Lang::GoMod | Lang::GoWork | Lang::Java | Lang::Lua)
    ) {
        return electric_indent_line(ed);
    }
    indent_according_to_mode(ed)
}

// Shell mode checks the matching keyword on RET and C-j after
// a loop's "do". M-j indents only the new line.
fn shell_newline_message(ed: &mut Editor, s: usize) {
    if ed.cur().mode.lang() == Some(noel_syntax::Lang::Bash)
        && s >= ed.point_min() + 2
        && ed.cur().text.starts_with_at(s - 2, "do")
        && ed.structure().shell_loop_do(s)
    {
        ed.message("Mismatched parentheses");
    }
}

/// Electric indentation quietly stops when the mode cannot find its
/// anchor. An explicit TAB on that line still reports the error.
fn electric_indent_line(ed: &mut Editor) -> CmdResult {
    let ind = lang_indentation(ed);
    if matches!(ind, Some(noel_syntax::Indentation::Error(_))) {
        return Ok(());
    }
    indent_line_as(ed, ind)
}

/// Reindents the line after typing `c`, if it is one of the language's
/// electric characters (`electric-indent-mode`).
fn electric_indent_char(ed: &mut Editor, c: char) -> CmdResult {
    let Some(lang) = ed.cur().mode.lang() else {
        return Ok(());
    };
    // In Python, typing immediately before a leading closer can
    // turn a closing line into a continuation. Only increase the
    // indentation and keep point on the inserted text.
    if lang == noel_syntax::Lang::Python
        && !matches!(c, '(' | '[' | '{' | ')' | ']' | '}' | '"' | '\'')
        && matches!(ed.char_at(ed.point()), Some(')' | ']' | '}'))
    {
        let t = &ed.cur().text;
        let pt = ed.point();
        let bol = t.line_beginning(pt);
        let tw = ed.get::<s::TabWidth>().max(1) as usize;
        let col = current_indentation(t, bol, tw);
        if skip_whitespace(t, bol, pt) >= t.prev_char_pos(pt)
            && ed.structure().python_continuation(pt)
            && let Some(noel_syntax::Indentation::Cycle(cols)) = lang_indentation(ed)
            && let Some(&goal) = cols.first()
            && goal > col
        {
            let marker = ed
                .cur_mut()
                .text
                .add_marker(pt, noel_text::Insertion::StayBefore);
            let result = indent_line_to(ed, goal);
            let p = ed.cur().text.marker_pos(marker);
            ed.cur_mut().text.remove_marker(marker);
            result?;
            ed.set_point(p);
        }
        return Ok(());
    }
    if !noel_syntax::electric(lang, &ed.cur().text, ed.point(), c) {
        return Ok(());
    }
    if lang == noel_syntax::Lang::C {
        return electric_indent_line(ed);
    }
    indent_according_to_mode(ed)
}

/// `indent-according-to-mode`: the language's indentation, or in text
/// mode, `indent-relative`'s.
pub fn duplicate_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let count = arg.count();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let pos = t.point();
    let col = current_column(t, pos, tw);
    let line = format!(
        "{}\n",
        t.slice_string(t.line_beginning(pos)..t.line_limit(pos))
    );
    // `forward-line`, which an error inserting leaves point after.
    let next = (t.line_limit(pos) + 1).min(t.point_max());
    let at_bol = t.line_beginning(next) == next;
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
        let (p, _) = layout::move_to_column(t, t.line_beginning(t.point()), col, tw);
        ed.set_point(p);
    }
    Ok(())
}

/// `indent-to`: inserts whitespace at point to reach `column`.
pub fn newline(ed: &mut Editor, n: usize, interactive: bool) -> CmdResult {
    ed.barf_if_read_only()?;
    // Emacs's `newline` calls `self-insert-command`, which amalgamates:
    // so does every command that breaks a line with it (`C-j`, `C-o`,
    // `C-M-o`, `M-j`), repeated.
    if n < 2 {
        ed.undo_auto_amalgamate();
    }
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
    newline(ed, arg.count() as usize, true)
}

pub fn electric_newline_and_maybe_indent(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if ed.get::<s::ElectricIndentMode>() {
        newline(ed, 1, false)?;
        shell_newline_message(ed, ed.point() - 1);
        Ok(())
    } else {
        newline_and_indent(ed, PrefixArg::None)
    }
}

pub fn newline_and_indent(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    // `delete-horizontal-space t`, newline, indent.
    let pt = ed.point();
    let t = &ed.cur().text;
    let mut s = pt;
    while s > t.point_min() && matches!(t.char_before(s), Some(' ' | '\t')) {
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
    let eol = ed.cur().text.line_limit(pt);
    ed.set_point(eol);
    Ok(())
}

pub fn split_line(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let pt = ed.point();
    let t = &ed.cur().text;
    let p = skip_whitespace(t, pt, t.point_max());
    ed.set_point(p);
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let col = if let Some(scan) = ed.mini_scan() {
        current_column(&scan.text, scan.point, tw)
    } else {
        current_column(&ed.cur().text, p, tw)
    };
    newline(ed, 1, false)?;
    indent_to(ed, col, 0)?;
    ed.set_point(p);
    Ok(())
}

/// Emacs's `delete-char`: with `killflag`, kills instead.
pub fn delete_char(ed: &mut Editor, n: i64, killflag: bool) -> CmdResult {
    delete_chars(ed, n, killflag, false)
}

/// A prefixed deletion passes the raw character positions to kill-region.
/// In the minibuffer those positions include the read-only prompt. Even
/// when deleting it fails, the requested text goes on the kill ring.
fn check_delete_range(ed: &mut Editor, n: i64, kill: bool) -> CmdResult {
    let t = &ed.cur().text;
    let mini = ed
        .mini
        .as_ref()
        .filter(|_| ed.current == ed.minibuffer && t.point_min() == 0);
    let prompt = mini.map_or("", |m| m.prompt.as_str());
    let offset = prompt.chars().count() as i64;
    let before = mini
        .and_then(|m| m.prompt_point)
        .map_or(offset, |p| prompt[..p].chars().count() as i64);
    let ci = t.char_index(t.point()) as i64 + before + 1;
    let target = ci.saturating_add(n);
    if kill
        && (target <= t.char_index(t.point_min()) as i64
            || target > t.char_index(t.point_max()) as i64 + offset + 1)
    {
        return Err(CmdError::user(format!(
            "Args out of range: #<buffer {}>, {ci}, {target}",
            ed.cur().name
        )));
    }
    if offset > 0 && ci.min(target) <= offset {
        if !kill {
            return Err(CmdError::user("Text is read-only"));
        }
        let killed = prompt
            .chars()
            .chain(t.chars_from(0).map(|(_, c)| c))
            .skip((ci.min(target) - 1) as usize)
            .take(n.unsigned_abs() as usize)
            .collect();
        kill::save_kill(ed, killed, n < 0);
        ed.this_command = Some("kill-region");
        return Err(CmdError::user(format!(
            "Text is read-only: #<buffer {}>",
            ed.cur().name
        )));
    }
    Ok(())
}

fn delete_chars(ed: &mut Editor, n: i64, killflag: bool, compositions: bool) -> CmdResult {
    if n.abs() < 2 {
        ed.undo_auto_amalgamate();
    }
    let pt = ed.point();
    if killflag || ed.current == ed.minibuffer {
        check_delete_range(ed, n, killflag)?;
    }
    let t = &ed.cur().text;
    let mut p = pt;
    for _ in 0..n.unsigned_abs() {
        if n > 0 {
            if p >= t.point_max() {
                return Err(CmdError::user("End of buffer"));
            }
            p = if compositions {
                t.next_grapheme(p).min(t.point_max())
            } else {
                t.next_char_pos(p)
            };
        } else {
            if p == t.point_min() {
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
        if !r.is_empty() {
            ed.deactivate_mark = true;
            if ed.cur().rectangle_mark {
                return Some(super::rectangle::delete_rectangle(ed, PrefixArg::None));
            }
            return Some(ed.delete_region(r));
        }
    }
    None
}

pub fn delete_forward_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if let Some(r) = delete_active_region(ed, arg) {
        return r;
    }
    delete_chars(ed, arg.count(), !arg.is_none(), true)
}

fn python_indent_dedent_line_backspace(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.barf_if_read_only()?;
    if let Some(r) = delete_active_region(ed, arg) {
        return r;
    }
    let pt = ed.point();
    let t = &ed.cur().text;
    if ed.cur().mode.lang() == Some(noel_syntax::Lang::Python)
        && pt > t.line_beginning(pt)
        && pt == skip_whitespace(t, t.line_beginning(pt), t.line_limit(pt))
        && ed.structure().context_at(pt) == noel_syntax::Context::Code
    {
        // Use the same possible enclosing levels as TAB. An
        // over-indented line can be several levels too far in.
        let tw = ed.get::<s::TabWidth>().max(1) as usize;
        let current = current_column(&ed.cur().text, pt, tw);
        if let Some(noel_syntax::Indentation::Cycle(cols)) = lang_indentation(ed) {
            let col = cols.into_iter().filter(|&c| c < current).max().unwrap_or(0);
            return indent_line_to(ed, col);
        }
    }
    // Python passes a count to backward-delete-char-untabify. Even
    // with a prefix this deletes without saving to the kill ring.
    // A deletion that ends within a tab leaves its remaining spaces.
    let n = arg.count();
    if n == 1 && ed.char_before(pt) != Some('\t') {
        return delete_char(ed, -1, false);
    }
    if n > 0 {
        let tw = ed.get::<s::TabWidth>().max(1) as usize;
        let t = &ed.cur().text;
        let mut left = n as usize;
        let mut p = pt;
        while left > 0 {
            if p <= t.point_min() {
                return Err(CmdError::user("Beginning of buffer"));
            }
            p = t.prev_char_pos(p);
            if t.byte_at(p) == Some(b'\t') {
                let width = tw - current_column(t, p, tw) % tw;
                if width > left {
                    ed.replace(p..pt, &" ".repeat(width - left))?;
                    ed.set_point(p + width - left);
                    return Ok(());
                }
                left -= width;
            } else {
                left -= 1;
            }
        }
        return ed.delete_region(p..pt);
    }
    delete_char(ed, -n, false)
}

pub fn delete_backward_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if !arg.is_none()
        && ed.current == ed.minibuffer
        && ed.mini.as_ref().is_some_and(|m| m.prompt_point.is_some())
    {
        check_delete_range(ed, -arg.count(), true)?;
    }
    ed.barf_if_read_only()?;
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
fn delete_space(ed: &mut Editor, chars: &[char], backward_only: bool) -> CmdResult {
    let pt = ed.point();
    let t = &ed.cur().text;
    let mut start = pt;
    while start > t.point_min() && t.char_before(start).is_some_and(|c| chars.contains(&c)) {
        start -= t.char_before(start).unwrap().len_utf8();
    }
    let mut end = pt;
    if !backward_only {
        while end < t.point_max() && t.char_at(end).is_some_and(|c| chars.contains(&c)) {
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
    while p > t.point_min() && t.char_before(p).is_some_and(|c| chars.contains(&c)) {
        p -= 1;
    }
    // Keep up to `num` existing spaces.
    let mut mid = p;
    while num > 0 && mid < t.point_max() && t.char_at(mid) == Some(' ') {
        mid += 1;
        num -= 1;
    }
    let mut end = mid;
    while end < t.point_max() && t.char_at(end).is_some_and(|c| chars.contains(&c)) {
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
    // Supplying a different prefix starts a new cycle.
    let repeat = ed.last_command == Some(KEY)
        && ed
            .cycle_spacing
            .as_ref()
            .is_some_and(|ctx| arg.is_none() || arg == ctx.n);
    if !repeat {
        let pt = ed.point();
        let t = &ed.cur().text;
        let ws = [' ', '\t', '\n', '\r'];
        let mut start = pt;
        while start > t.point_min() && t.char_before(start).is_some_and(|c| ws.contains(&c)) {
            start -= 1;
        }
        let mut end = pt;
        while end < t.point_max() && t.char_at(end).is_some_and(|c| ws.contains(&c)) {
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
    // Restore the original whitespace first (delete then insert, so
    // markers anywhere in `start..=end` collapse to `start` as in Emacs).
    let pt = ed.point();
    let t = &ed.cur().text;
    let ws = [' ', '\t', '\n', '\r'];
    let mut start = pt;
    while start > t.point_min() && t.char_before(start).is_some_and(|c| ws.contains(&c)) {
        start -= 1;
    }
    let mut end = pt;
    while end < t.point_max() && t.char_at(end).is_some_and(|c| ws.contains(&c)) {
        end += 1;
    }
    if start < end {
        ed.delete_region(start..end)?;
    }
    if !ctx.whitespace.is_empty() {
        ed.insert_at(start, &ctx.whitespace)?;
    }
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

pub(super) fn line_blank(t: &Text, bol: usize) -> bool {
    let eol = t.line_limit(bol);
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
        '\u{a0}' => !matches!(lang, Some(C | Cpp | CSharp | Java)),
        ' ' | '\t' | '\u{2000}'..='\u{200b}' | '\u{202f}' | '\u{205f}' | '\u{3000}' => true,
        '\r' => !matches!(
            lang,
            Some(C | Cpp | Java | JavaScript | TypeScript | Tsx | Proto | Rust | Toml)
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
        None => (ed.point_min(), ed.text_len()),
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
            let eol = t.line_limit(pos);
            if eol > t.marker_pos(end) {
                break;
            }
            let mut b = eol;
            if eol > start {
                let bol = t.line_beginning(pos);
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
            if b >= t.point_max() {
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
        let len = t.point_max();
        let mut q = len;
        while q > t.point_min() && t.byte_at(q - 1) == Some(b'\n') {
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
    let bol = t.line_beginning(pt);
    // The prompt is nonblank text on the first minibuffer line.
    let thisblank = !(bol == 0 && ed.current == ed.minibuffer) && line_blank(t, bol);
    let next_blank = {
        let e = t.line_limit(bol);
        e < t.point_max() && line_blank(t, e + 1)
    };
    let singleblank = thisblank
        && !next_blank
        && (bol == t.point_min() || !line_blank(t, t.line_beginning(bol - 1)));
    if thisblank {
        let mut from = bol;
        if singleblank {
            let e = t.line_limit(bol);
            from = if e < t.point_max() {
                e + 1
            } else {
                t.point_max()
            };
        }
        // Back to after the last non-blank character before.
        let mut q = from;
        let to = loop {
            if q == t.point_min() {
                break t.point_min();
            }
            q = t.prev_char_pos(q);
            if !matches!(t.char_at(q), Some(' ' | '\t' | '\n')) {
                let e = t.line_limit(q);
                break if e < t.point_max() {
                    e + 1
                } else {
                    t.point_max()
                };
            }
        };
        // Emacs deletes a lone blank line forward when it can back up
        // to a preceding nonblank line. At the start of the buffer, or
        // in a run of blank lines, undo sees a backward deletion.
        let forward = singleblank && to > t.point_min();
        ed.set_point(if forward { to } else { from });
        ed.delete_region(to.min(from)..from.max(to))?;
    }
    if !(thisblank && singleblank) {
        let t = &ed.cur().text;
        let pt = ed.point();
        let e = t.line_limit(pt);
        let start = if e < t.point_max() {
            e + 1
        } else {
            t.point_max()
        };
        let mut q = start;
        let end = loop {
            match ed.char_at(q) {
                None => break t.point_max(),
                Some(' ' | '\t' | '\n') => q += 1,
                Some(_) => break t.line_beginning(q),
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
    if t.line_beginning(pt) == pt {
        let e = t.line_limit(pt);
        if line_blank(t, pt) && e < t.point_max() && e + 1 == t.point_max() {
            let len = t.point_max();
            ed.delete_region(pt..len)?;
        }
    }
    Ok(())
}

/// `fixup-whitespace`: one space at a join, none at a line start or
/// before a closing or after an opening delimiter.
fn fixup_whitespace(ed: &mut Editor) -> CmdResult {
    delete_space(ed, &[' ', '\t'], false)?;
    let p = ed.point();
    let html = ed.cur().mode.lang() == Some(noel_syntax::Lang::Html);
    // In HTML a stray '>' has punctuation syntax. Only a tag's
    // closing bracket attaches to the text before the join.
    let tag_end = html
        && ed.cur().text.char_at(p) == Some('>')
        && ed.structure().closing_bracket_before(p + 1);
    let markup = ed.cur().mode.lang() == Some(noel_syntax::Lang::Heex)
        || (ed.cur().mode.lang() == Some(noel_syntax::Lang::Mhtml)
            && ed.lang_at(p) == Some(noel_syntax::Lang::Html));
    let t = &ed.cur().text;
    let at_bol = t.line_beginning(p) == p;
    let at_eol = matches!(t.char_at(p), None | Some('\n'));
    // In YAML parentheses are punctuation and apostrophes are quotes.
    let yaml = ed.cur().mode.lang() == Some(noel_syntax::Lang::Yaml);
    // HEEx and MHTML pair angle brackets even outside a tag.
    let close = tag_end
        || matches!(t.char_at(p), Some(']' | '}'))
        || (!yaml && t.char_at(p) == Some(')'))
        || (markup && t.char_at(p) == Some('>'));
    let after_open = match t.char_before(p) {
        Some('[' | '{' | '\n') | None => true,
        Some('(') => !yaml,
        // Declarations and processing instructions aren't opening tags.
        Some('<') => markup || (html && !matches!(t.char_at(p), Some('!' | '?'))),
        Some('\'') => {
            !yaml
                && !markup
                && !html
                && ed
                    .cur()
                    .mode
                    .lang()
                    .is_some_and(|l| l != noel_syntax::Lang::Sql)
        }
        _ => false,
    };
    if !(at_bol || at_eol || close || after_open) {
        ed.insert(" ")?;
        ed.set_point(p);
    }
    Ok(())
}

pub fn delete_indentation(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.current == ed.minibuffer
        && arg.is_none()
        && ed.cur().text.line_beginning(ed.point()) == 0
        && !ed.region_active()
    {
        motion::goto_bob(ed);
        return Ok(());
    }
    let mut joined = false;
    ed.deactivate_mark = true;
    // `use-region-p`: an empty region is no region to join the lines of.
    let region = crate::commands::replace::use_region(ed);
    let beg: isize;
    if let (Some(r), true) = (region.clone(), arg.is_none()) {
        ed.set_point(r.start);
        let eol = ed.cur().text.line_limit(r.start);
        if r.end > eol {
            ed.set_point(r.end);
        }
        beg = r.start as isize;
    } else {
        let pt = ed.point();
        let t = &ed.cur().text;
        let bol = t.line_beginning(pt);
        let line_bol = if arg.is_none() {
            bol
        } else {
            let e = t.line_limit(pt);
            if e < t.point_max() {
                e + 1
            } else {
                t.point_max()
            }
        };
        beg = line_bol as isize - 1;
        if !arg.is_none() {
            motion::forward_line(ed, 1);
        }
    }
    loop {
        let pt = ed.point();
        let bol = ed.cur().text.line_beginning(pt) as isize;
        if bol <= beg {
            break;
        }
        ed.set_point(bol as usize);
        if ed.char_before(bol as usize) != Some('\n') {
            if bol == 0 {
                motion::goto_bob(ed);
            }
            break;
        }
        // Repeated joins undo together. A no-op at the first line
        // must leave the preceding command's undo boundary intact.
        if !joined {
            ed.undo_auto_amalgamate();
            joined = true;
        }
        ed.delete_region(bol as usize - 1..bol as usize)?;
        fixup_whitespace(ed)?;
    }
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
