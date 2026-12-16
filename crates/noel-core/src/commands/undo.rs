//! Undo and redo (design §8.4).

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "undo",
            undo,
            CmdFlags::CHANGES,
            "&optional ARG",
            "Undo the last change; repeat it to undo earlier changes.\nAfter another command, undoing undoes the undos, which redoes.  A numeric\nargument undoes that many changes.  With an active region or a non-numeric\nprefix argument, undo only changes within the region."
        ),
        cmd!(
            "undo-only",
            undo_only,
            CmdFlags::CHANGES,
            "&optional ARG",
            "Undo earlier changes, like `undo'."
        ),
        cmd!(
            "undo-redo",
            undo_redo,
            CmdFlags::CHANGES,
            "&optional ARG",
            "Redo changes undone by the last undo commands."
        ),
    ]
}

pub fn undo(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let continuing = ed.last_command == Some("undo") && ed.cur().text.undo_can_continue();
    ed.this_command = Some("undo-start");
    let n = if arg.is_num() {
        arg.count().max(0) as usize
    } else {
        1
    };
    let region = if continuing {
        None
    } else if arg.is_raw() || arg == PrefixArg::Minus {
        Some(ed.region_or_error()?)
    } else if ed.region_active() {
        ed.cur().region()
    } else {
        None
    };
    let was_modified = ed.cur().is_modified();
    match ed.cur_mut().text.undo(continuing, n, region) {
        Ok(outcome) => {
            ed.this_command = Some("undo");
            if !ed.in_minibuffer() {
                let msg = match (outcome.redo, outcome.in_region) {
                    (true, true) => "Redo in region",
                    (true, false) => "Redo",
                    (false, true) => "Undo in region",
                    (false, false) => "Undo",
                };
                ed.message(msg);
            }
            if was_modified && !ed.cur().is_modified() {
                crate::files::delete_auto_save(ed, ed.current);
            }
            Ok(())
        }
        Err(f) => {
            if f.chained {
                ed.this_command = Some("undo");
            }
            Err(match f.error {
                noel_text::UndoError::ReadOnly => ed.read_only_error(ed.current),
                e => CmdError::user(e.to_string()),
            })
        }
    }
}

pub fn undo_only(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    undo(ed, arg)
}

pub fn undo_redo(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = arg.count().max(1) as usize;
    let was_modified = ed.cur().is_modified();
    match ed.cur_mut().text.undo_redo(n) {
        Ok(outcome) => {
            if !ed.in_minibuffer() {
                ed.message(if outcome.in_region {
                    "Redo in region"
                } else {
                    "Redo"
                });
            }
            ed.this_command = Some("undo");
            if was_modified && !ed.cur().is_modified() {
                crate::files::delete_auto_save(ed, ed.current);
            }
            Ok(())
        }
        Err(noel_text::UndoError::ReadOnly) => Err(ed.read_only_error(ed.current)),
        Err(e) => Err(CmdError::user(e.to_string())),
    }
}
