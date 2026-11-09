//! Disabled commands (novice.el's `disabled-command-function`): a command
//! with Emacs's `disabled` property asks before it runs, in
//! `*Disabled Command*`, whether to run it once, enable it for the session,
//! or enable every disabled command. The config's `[disabled-commands]`
//! enables or disables commands, as `(put 'CMD 'disabled nil)` does in an
//! init file.

use crate::command::{CmdFlags, CmdResult, CommandFn, PrefixArg};
use crate::editor::Editor;
use crate::key::describe_keys;
use crate::minibuffer::RmcHelp;

/// The commands noel has that `emacs -Q` disables.
pub const DISABLED: &[&str] = &["upcase-region", "downcase-region"];

/// Asks about running disabled command `name`, then runs it as told:
/// `n` (or `C-g`) doesn't; `y` enables it for the session (an `emacs -Q`
/// has no init file to enable it in for good); `SPC` runs it this once;
/// `!` enables every disabled command for the session.
pub fn disabled_command(
    ed: &mut Editor,
    name: &'static str,
    run: CommandFn,
    flags: CmdFlags,
    arg: PrefixArg,
    by_name: bool,
) -> CmdResult {
    let help = help(ed, name, by_name);
    let choices = [
        ('n', "no", ""),
        ('y', "yes", ""),
        (' ', "(space bar) only once", ""),
        ('!', "use and enable all", ""),
    ];
    let answer = ed.read_multiple_choice_with_help("Use this command?", &choices, Some(help))?;
    match answer {
        Some('n') | None => return Ok(()),
        Some('!') => ed.disabled_command_function = false,
        Some('y') => {
            ed.disabled_commands.remove(name);
        }
        _ => {}
    }
    ed.call_command(name, run, flags, arg)
}

/// `*Disabled Command*`'s text, as `disabled-command-function` writes it:
/// how the command was invoked, the first paragraph of its documentation,
/// and the answers, keys in `help-key-binding`.
fn help(ed: &Editor, name: &str, by_name: bool) -> RmcHelp {
    let mut text = String::new();
    let mut faces = Vec::new();
    let mut key = |text: &mut String, k: &str| {
        faces.push((text.len()..text.len() + k.len(), "help-key-binding"));
        text.push_str(k);
    };
    if by_name {
        text.push_str(&format!("You have invoked the disabled command {name}.\n"));
    } else {
        text.push_str("You have typed ");
        key(&mut text, &describe_keys(&ed.this_command_keys));
        text.push_str(&format!(", invoking disabled command {name}.\n"));
    }
    text.push_str(
        "It is disabled because new users often find it confusing.\n\
         Here's the first part of its description:\n\n",
    );
    let doc = ed
        .commands
        .lookup(name)
        .map(|id| ed.commands.get(id).doc)
        .unwrap_or("<< not documented >>");
    let first = doc.split("\n\n").next().unwrap_or("");
    let indented: Vec<String> = first
        .lines()
        .map(|l| {
            if l.is_empty() {
                String::new()
            } else {
                format!("   {l}")
            }
        })
        .collect();
    text.push_str(&indented.join("\n"));
    text.push_str("\n\nDo you want to use this command anyway?\n\nYou can now type:\n ");
    for (k, pad, what) in [
        (
            "n",
            "    ",
            "(also C-g) to cancel--don't try the command; it remains disabled.\n ",
        ),
        (
            "y",
            "    ",
            "to enable the command (no questions if you use it again).\n ",
        ),
        (
            "SPC",
            "  ",
            "to try the command just this once, but leave it disabled.\n ",
        ),
        (
            "!",
            "    ",
            "to enable it and all the disabled commands for this session.",
        ),
    ] {
        key(&mut text, k);
        text.push_str(pad);
        text.push_str(what);
    }
    RmcHelp {
        buffer: "*Disabled Command*".to_string(),
        text,
        faces,
    }
}
