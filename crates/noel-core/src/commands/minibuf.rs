//! Commands bound in the minibuffer (design §12).

use crate::buffer::{BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "exit-minibuffer",
            exit_minibuffer,
            n,
            "",
            "Finish reading input and return what the minibuffer contains."
        ),
        cmd!(
            "minibuffer-completion-exit",
            minibuffer_completion_exit,
            n,
            "&optional NO-EXIT",
            "Finish reading input, putting the candidate selected in the completions window in it first if there is one."
        ),
        cmd!(
            "minibuffer-complete",
            minibuffer_complete,
            n,
            "",
            "Complete the minibuffer input as far as possible.\nIf nothing can be added, list the possible completions; repeating\nscrolls that list."
        ),
        cmd!(
            "minibuffer-complete-word",
            minibuffer_complete_word,
            n,
            "",
            "Complete the input through the next word separator."
        ),
        cmd!(
            "minibuffer-complete-and-exit",
            minibuffer_complete_and_exit,
            n,
            "&optional NO-EXIT",
            "Finish reading input if it is a valid completion; otherwise complete it.\nIf completing makes it valid, a second RET finishes."
        ),
        cmd!(
            "minibuffer-completion-help",
            minibuffer_completion_help,
            n,
            "&optional START END",
            "List the possible completions of the minibuffer input."
        ),
        cmd!(
            "previous-history-element",
            previous_history_element,
            n,
            "N",
            "Replace the minibuffer input with the previous history entry."
        ),
        cmd!(
            "next-history-element",
            next_history_element,
            n,
            "N",
            "Replace the minibuffer input with the next history entry, or with\nthe default when there are no newer entries."
        ),
        cmd!(
            "minibuffer-next-completion",
            minibuffer_next_completion,
            n,
            "&optional N VERTICAL",
            "Select the next candidate in the completions window."
        ),
        cmd!(
            "minibuffer-previous-completion",
            minibuffer_previous_completion,
            n,
            "&optional N VERTICAL",
            "Select the previous candidate in the completions window."
        ),
        cmd!(
            "minibuffer-choose-completion",
            minibuffer_choose_completion,
            n,
            "&optional NO-EXIT NO-QUIT",
            "Use the selected candidate in the completions window as the input, and finish."
        ),
        cmd!(
            "y-or-n-p-insert-y",
            y_or_n_p_insert_y,
            n,
            "",
            "Answer the yes-or-no question with yes."
        ),
        cmd!(
            "y-or-n-p-insert-n",
            y_or_n_p_insert_n,
            n,
            "",
            "Answer the yes-or-no question with no."
        ),
        cmd!(
            "map-y-or-n-p-answer",
            map_y_or_n_p_answer,
            n,
            "",
            "Answer the question being asked with the key typed."
        ),
        cmd!(
            "map-y-or-n-p-help",
            map_y_or_n_p_help,
            n,
            "",
            "Say how to get help for the question being asked."
        ),
        cmd!(
            "rmc-char",
            rmc_char,
            n,
            "",
            "Answer a multiple-choice question with the key typed, or complain."
        ),
        cmd!(
            "rmc-help",
            rmc_help,
            n,
            "",
            "List the choices of a multiple-choice question and what they do."
        ),
        cmd!(
            "y-or-n-p-insert-other",
            y_or_n_p_insert_other,
            n,
            "",
            "Complain about a key that isn't an answer to a yes-or-no question."
        ),
        cmd!(
            "help-form-show",
            help_form_show,
            n,
            "",
            "Show the help for the question being asked, if it has any (`help-form')."
        ),
        cmd!(
            "choose-completion",
            choose_completion,
            n,
            "&optional EVENT NO-EXIT NO-QUIT",
            "Use the completion candidate at point in the completions buffer."
        ),
        cmd!(
            "delete-completion-window",
            delete_completion_window,
            n,
            "",
            "Dismiss the completions window and return to the active input."
        ),
        cmd!(
            "switch-to-completions",
            switch_to_completions,
            n,
            "",
            "Select the completions window."
        ),
    ]
}

pub fn exit_minibuffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.exit_minibuffer();
    Ok(())
}

pub fn minibuffer_complete(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.minibuffer_complete()
}

pub fn minibuffer_complete_word(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.minibuffer_complete_word();
    Ok(())
}

pub fn minibuffer_completion_exit(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.insert_selected_completion();
    ed.exit_minibuffer();
    Ok(())
}

pub fn minibuffer_complete_and_exit(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.minibuffer_complete_and_exit()
}

pub fn minibuffer_completion_help(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.minibuffer_completion_help();
    Ok(())
}

pub fn previous_history_element(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.history_move(arg.count())
}

pub fn next_history_element(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.history_move(-arg.count())
}

pub fn minibuffer_next_completion(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.mini.is_none() && crate::lsp::capf::in_region(ed) {
        crate::lsp::capf::move_selection(ed, arg.count());
        return Ok(());
    }
    ed.minibuffer_move_completion(arg.count());
    Ok(())
}

pub fn minibuffer_previous_completion(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.mini.is_none() && crate::lsp::capf::in_region(ed) {
        crate::lsp::capf::move_selection(ed, -arg.count());
        return Ok(());
    }
    ed.minibuffer_move_completion(-arg.count());
    Ok(())
}

pub fn minibuffer_choose_completion(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.mini.is_none() && crate::lsp::capf::in_region(ed) {
        // completion-in-region-mode's RET chooses only a selected
        // candidate; otherwise it is RET as it was.
        if !crate::lsp::capf::choose_selected(ed)? {
            crate::lsp::capf::hide(ed);
            if ed.last_input
                == Some(crate::editor::Input::Key(crate::key::Key::plain(
                    crate::key::KeyCode::Ret,
                )))
            {
                return crate::commands::edit::newline_cmd(ed, arg);
            }
        }
        return Ok(());
    }
    if ed
        .mini
        .as_ref()
        .and_then(|m| m.completions_window)
        .is_none()
    {
        ed.minibuffer_completion_help();
    }
    let Some((w, _)) = ed.mini.as_ref().and_then(|m| m.completions_window) else {
        return Ok(());
    };
    ed.choose_completion_at(ed.window_point(w), !arg.is_none())
}

fn answer(ed: &mut Editor, s: &str) {
    ed.set_minibuffer_contents(s);
    ed.exit_minibuffer();
}

pub fn y_or_n_p_insert_y(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    answer(ed, "y");
    Ok(())
}

pub fn y_or_n_p_insert_n(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    answer(ed, "n");
    Ok(())
}

/// The answer to a `map-y-or-n-p` question: the keys that ran this, which
/// become the input.
pub fn map_y_or_n_p_answer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let keys = crate::key::describe_keys(&crate::keymap::meta_fold(&ed.this_command_keys));
    ed.set_minibuffer_contents(&keys);
    ed.exit_minibuffer();
    Ok(())
}

pub fn map_y_or_n_p_help(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.message("Type C-h for help");
    Ok(())
}

pub fn y_or_n_p_insert_other(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.set_minibuffer_contents("");
    ed.ding();
    ed.minibuffer_message("Please answer y or n");
    Ok(())
}

/// `help-char` (`C-h`) while a question with a `help-form` is asked: the
/// help goes to ` *Char Help*` in another window, and the question stays.
/// Without one, `C-h` is just a wrong answer.
pub fn help_form_show(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let Some(text) = ed.help_form.clone() else {
        return y_or_n_p_insert_other(ed, arg);
    };
    let hb = ed.get_buffer_create(" *Char Help*", BufferKind::Help, Mode::Help);
    let b = ed.buf_mut(hb);
    b.set_contents(&text);
    // help-mode makes `symbol' a link.
    b.props = quoted_symbols(&text)
        .into_iter()
        .map(|r| (r, ["button"].into_iter().collect()))
        .collect();
    b.text.set_modified(false);
    b.text.set_read_only(true);
    let (w, _) = crate::commands::windows::display_buffer(ed, hb);
    ed.set_window_start(w, 0);
    ed.set_window_point(w, 0);
    Ok(())
}

/// The names quoted as `name' in `text`, which help buffers link.
fn quoted_symbols(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find('`') {
        let start = from + i + 1;
        let Some(j) = text[start..].find('\'') else {
            break;
        };
        let name = &text[start..start + j];
        if !name.is_empty() && !name.contains(char::is_whitespace) {
            out.push(start..start + j);
        }
        from = start + j + 1;
    }
    out
}

/// `RET` in `*Completions*`: use the candidate at point.
pub fn choose_completion(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let b = ed.cur();
    let pt = b.point();
    if ed.mini.is_none() && ed.lsp.capf.is_some() {
        let text = b.contents();
        // Completion in a buffer (design §27.7).
        let line_start = text[..pt].rfind('\n').map_or(0, |i| i + 1);
        let line_end = text[pt..].find('\n').map_or(text.len(), |i| pt + i);
        return crate::lsp::capf::choose_at(ed, &text[line_start..line_end], pt - line_start);
    }
    ed.choose_completion_at(pt, !arg.is_none())
}

/// C-g in *Completions* keeps the prompt and its text.
pub fn delete_completion_window(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if let Some(m) = &ed.mini {
        let parent = m.selected_window;
        ed.select_window(parent);
        ed.hide_completions();
        ed.select_window(ed.mini_window);
    } else {
        crate::lsp::capf::hide(ed);
    }
    Ok(())
}

pub fn switch_to_completions(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if ed
        .mini
        .as_ref()
        .and_then(|m| m.completions_window)
        .is_none()
    {
        ed.minibuffer_completion_help();
    }
    if let Some(m) = &ed.mini
        && let Some((w, _)) = m.completions_window
        && let Some(range) = m.candidate_ranges.get(m.selected_candidate.unwrap_or(0))
    {
        ed.set_window_point(w, range.start);
        ed.select_window(w);
    }
    Ok(())
}

/// A wrong answer rings the bell and lists the choices.
pub fn rmc_char(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let c = match ed.this_command_keys.last().map(|k| k.code) {
        Some(crate::key::KeyCode::Char(c)) => c,
        _ => '\0',
    };
    let Some(m) = ed.rmc.as_mut() else {
        return Ok(());
    };
    if m.choices.iter().any(|x| x.0 == c) {
        m.chosen = Some(c);
        ed.set_minibuffer_contents("");
        ed.exit_minibuffer();
        return Ok(());
    }
    ed.ding();
    show_rmc_help(ed)?;
    ed.minibuffer_message("Invalid choice");
    ed.echo.minibuffer_sit_for = true;
    // Let redisplay grow the minibuffer window for the message before it
    // expires on idle, as Emacs's `sit-for` does.
    ed.redisplay();
    Ok(())
}

/// A prompt that displayed its own help on entry does not offer `?`.
pub fn rmc_help(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.rmc.as_ref().is_some_and(|m| m.help.is_some()) {
        return rmc_char(ed, arg);
    }
    show_rmc_help(ed)
}

/// Show the choices at the bottom of the frame, fitted to their text.
pub(crate) fn show_rmc_help(ed: &mut Editor) -> CmdResult {
    let Some(m) = ed.rmc.clone() else {
        return Ok(());
    };
    let (name, text, faces) = match &m.help {
        Some(h) => (h.buffer.as_str(), h.text.clone(), h.faces.clone()),
        None => {
            let (text, keys) = crate::minibuffer::rmc_help_text(&m, ed.tree.width as usize);
            let faces = keys.into_iter().map(|r| (r, "read-multiple-choice-face"));
            (crate::minibuffer::RMC_HELP, text, faces.collect())
        }
    };
    let hb = ed.get_buffer_create(name, BufferKind::Help, Mode::Help);
    let b = ed.buf_mut(hb);
    b.set_contents(&text);
    b.props = faces
        .into_iter()
        .map(|(r, f)| (r, smallvec::smallvec![f]))
        .collect();
    b.text.set_modified(false);
    b.text.set_read_only(true);
    // Fitted to the text, as fit-window-to-buffer leaves it, not
    // dedicated, as *Completions*' window is.
    let lines = text.trim_end().lines().count();
    let (w, _) = crate::commands::windows::display_buffer_at_bottom(ed, hb, lines);
    ed.win_mut(w).dedicated = false;
    Ok(())
}
