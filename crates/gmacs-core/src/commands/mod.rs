//! Command implementations, grouped by subject.

pub mod buffers;
pub mod control;
pub mod edit;
pub mod files;
pub mod fill;
pub mod help;
pub mod kill;
pub mod mark;
pub mod minibuf;
pub mod motion;
pub mod scroll;
pub mod search;
pub mod settings_cmds;
pub mod undo;
pub mod windows;

use crate::cmd;
use crate::command::{CmdFlags, CmdResult, CommandSpec, Commands, PrefixArg};
use crate::editor::Editor;

/// Registers every built-in command.
pub fn register_all(c: &mut Commands) {
    for group in [
        motion::commands(),
        edit::commands(),
        kill::commands(),
        mark::commands(),
        undo::commands(),
        control::commands(),
        files::commands(),
        buffers::commands(),
        windows::commands(),
        scroll::commands(),
        search::commands(),
        minibuf::commands(),
        help::commands(),
        settings_cmds::commands(),
        fill::commands(),
        aliases(),
    ] {
        for spec in group {
            c.register(spec);
        }
    }
}

/// Commands Emacs binds to arrow keys, which move by characters or words
/// in the text's direction; gmacs has left-to-right text only.
fn aliases() -> Vec<CommandSpec> {
    let ss = CmdFlags::SHIFT_SELECT;
    vec![
        cmd!(
            "right-char",
            right_char,
            ss,
            "&optional N",
            "Move point N characters to the right."
        ),
        cmd!(
            "left-char",
            left_char,
            ss,
            "&optional N",
            "Move point N characters to the left."
        ),
        cmd!(
            "right-word",
            right_word,
            ss,
            "&optional N",
            "Move point N words to the right."
        ),
        cmd!(
            "left-word",
            left_word,
            ss,
            "&optional N",
            "Move point N words to the left."
        ),
    ]
}

fn right_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    motion::forward_char(ed, arg)
}

fn left_char(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    motion::backward_char(ed, arg)
}

fn right_word(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    motion::forward_word_cmd(ed, arg)
}

fn left_word(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    motion::backward_word_cmd(ed, arg)
}
