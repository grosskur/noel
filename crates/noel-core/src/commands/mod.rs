//! Command implementations, grouped by subject.

pub mod align;
pub mod apropos;
pub mod autorevert;
pub mod buffers;
pub mod c_ts;
pub mod comment;
pub mod control;
pub mod css;
pub mod dabbrev;
pub mod diff;
pub mod dired;
pub mod edit;
pub mod fileloop;
pub mod files;
pub mod fill;
pub mod help;
pub mod hilock;
pub mod imenu;
pub mod indent;
pub mod kill;
pub mod mark;
pub mod markdown;
pub mod mdfill;
pub mod mdtable;
pub mod minibuf;
pub mod motion;
pub mod narrow;
pub mod novice;
pub mod occur;
pub mod outline;
pub mod project;
pub mod rectangle;
pub mod register;
pub mod replace;
pub mod scroll;
pub mod search;
pub mod settings_cmds;
pub mod sexp;
pub mod shell;
pub mod sort;
pub mod sql;
pub mod tabify;
pub mod transform;
pub mod undo;
pub mod windows;

use crate::cmd;
use crate::command::{CmdFlags, CmdResult, CommandSpec, Commands, PrefixArg};
use crate::editor::Editor;

/// Registers the built-in commands and aliases.
pub fn register_all(c: &mut Commands) {
    for group in [
        motion::commands(),
        narrow::commands(),
        edit::commands(),
        kill::commands(),
        mark::commands(),
        register::commands(),
        rectangle::commands(),
        undo::commands(),
        control::commands(),
        fileloop::commands(),
        align::commands(),
        autorevert::commands(),
        tabify::commands(),
        hilock::commands(),
        dired::commands(),
        occur::commands(),
        outline::commands(),
        markdown::commands(),
        mdtable::commands(),
        novice::commands(),
        files::commands(),
        diff::commands(),
        project::commands(),
        crate::format::commands(),
        buffers::commands(),
        windows::commands(),
        scroll::commands(),
        search::commands(),
        c_ts::commands(),
        css::commands(),
        comment::commands(),
        sexp::commands(),
        crate::compile::mode::commands(),
        crate::compile::nav::commands(),
        shell::commands(),
        replace::commands(),
        sort::commands(),
        sql::commands(),
        minibuf::commands(),
        help::commands(),
        imenu::commands(),
        apropos::commands(),
        settings_cmds::commands(),
        fill::commands(),
        dabbrev::commands(),
        crate::lsp::commands(),
        crate::lsp::xref::commands(),
        crate::lsp::flymake::commands(),
        crate::lsp::eldoc::commands(),
        crate::lsp::refactor::commands(),
        crate::lsp::capf::commands(),
        aliases(),
    ] {
        for spec in group {
            c.register(spec);
        }
    }
    c.aliases.insert("help".into(), c.id("help-for-help"));
}

/// Commands Emacs binds to arrow keys, which move by characters or words
/// in the text's direction; noel has left-to-right text only.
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
