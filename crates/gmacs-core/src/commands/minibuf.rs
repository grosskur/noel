//! Commands bound in the minibuffer (design §12).

use crate::cmd;
use crate::command::{CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::{Editor, Input};
use crate::key::KeyCode;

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
            "minibuffer-complete",
            minibuffer_complete,
            n,
            "",
            "Complete the minibuffer input as far as possible.\nIf nothing can be added, list the possible completions; repeating\nscrolls that list."
        ),
        cmd!(
            "minibuffer-complete-word",
            minibuffer_complete,
            n,
            "",
            "Complete the minibuffer input as far as possible."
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
            "y-or-n-p-insert-other",
            y_or_n_p_insert_other,
            n,
            "",
            "Complain about a key that isn't an answer to a yes-or-no question."
        ),
        cmd!(
            "choose-completion",
            choose_completion,
            n,
            "&optional EVENT NO-EXIT NO-QUIT",
            "Use the completion candidate at point in the completions buffer."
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
    ed.minibuffer_move_completion(arg.count());
    Ok(())
}

pub fn minibuffer_previous_completion(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.minibuffer_move_completion(-arg.count());
    Ok(())
}

pub fn minibuffer_choose_completion(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if !ed.choose_selected_completion() {
        ed.exit_minibuffer();
    }
    Ok(())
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

pub fn y_or_n_p_insert_other(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.set_minibuffer_contents("");
    ed.ding();
    ed.minibuffer_message("Please answer y or n");
    Ok(())
}

/// `RET` in `*Completions*`: use the candidate at point.
pub fn choose_completion(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.cur();
    let pt = b.point();
    let text = b.contents();
    let Some(cands) = ed.mini.as_ref().map(|m| m.candidates.clone()) else {
        return Ok(());
    };
    // The candidate whose text covers point.
    let line_start = text[..pt].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[pt..].find('\n').map_or(text.len(), |i| pt + i);
    let line = &text[line_start..line_end];
    let col = pt - line_start;
    let chosen = cands.iter().find(|c| {
        line.match_indices(c.as_str()).any(|(i, _)| {
            i <= col && col <= i + c.len() && (i == 0 || line.as_bytes()[i - 1] == b' ')
        })
    });
    if let Some(c) = chosen.cloned() {
        if let Some(m) = &mut ed.mini {
            m.selected_candidate = m.candidates.iter().position(|x| *x == c);
        }
        let mw = ed.mini_window;
        ed.select_window(mw);
        ed.choose_selected_completion();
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
    if let Some((w, _)) = ed.mini.as_ref().and_then(|m| m.completions_window) {
        ed.select_window(w);
    }
    let _ = matches!(ed.last_input, Some(Input::Key(k)) if k.code == KeyCode::Tab);
    Ok(())
}
