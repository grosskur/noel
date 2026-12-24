//! Disabled commands (novice.el's `disabled-command-function`): a command
//! with Emacs's `disabled` property asks before it runs, in
//! `*Disabled Command*`, whether to run it once, enable it, or enable
//! every disabled command. The config's `[disabled-commands]` enables or
//! disables commands, as `(put 'CMD 'disabled nil)` does in an init file,
//! and `enable-command` and `disable-command` write it there, as Emacs's
//! write the init file.

use std::path::PathBuf;

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandFn, CommandSpec, PrefixArg};

use crate::editor::Editor;
use crate::key::describe_keys;
use crate::minibuffer::{HistKind, Require, RmcHelp};

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "enable-command",
            enable_command,
            CmdFlags::NONE,
            "COMMAND",
            "Allow COMMAND to be executed without special confirmation from now on.\nCOMMAND must be a symbol.\nThis command alters the user's config file (`[disabled-commands]')\nso that this will apply to future sessions."
        ),
        cmd!(
            "disable-command",
            disable_command,
            CmdFlags::NONE,
            "COMMAND",
            "Require special confirmation to execute COMMAND from now on.\nCOMMAND must be a symbol.\nThis command alters the user's config file (`[disabled-commands]')\nso that this will apply to future sessions."
        ),
    ]
}

/// The commands noel has that `emacs -Q` disables.
pub const DISABLED: &[&str] = &[
    "dired-find-alternate-file",
    "narrow-to-region",
    "narrow-to-page",
    "set-goal-column",
    "upcase-region",
    "downcase-region",
];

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
    // The fitted help window can borrow rows from several windows. On
    // closing, restore their normal sizes, sharing the rows of an even
    // split with any spare row going to the lower window.
    let saved = ed.tree.clone();
    let answer = ed.read_multiple_choice_with_help("Use this command?", &choices, Some(help));
    if saved.leaves() == ed.tree.leaves() {
        let (width, height) = (ed.tree.width, ed.tree.height);
        ed.tree = saved;
        let min = ed.min_size();
        let windows = ed.tree.rects();
        if let [(top, a), (_, b)] = windows.as_slice()
            && a.h == b.h + 1
        {
            let _ = ed.tree.resize(*top, crate::window::Dir::Vertical, -1, min);
        }
        if (width, height) != (ed.tree.width, ed.tree.height) {
            ed.tree.set_size(width, height, min);
        }
    }
    let answer = answer?;
    match answer {
        Some('n') | None => return Ok(()),
        // `(setq disabled-command-function nil)`.
        Some('!') => ed.set_setting(
            crate::settings::SettingId::DisabledCommandFunction,
            crate::settings::Value::Sym("nil".into()),
        ),
        Some('y') => {
            // With a config to remember it in, Emacs's init file.
            if config_file(ed).is_some()
                && ed.y_or_n_p("Enable command for future editing sessions also?")?
            {
                en_disable_command(ed, name, false)?;
            } else {
                ed.disabled_commands.remove(name);
            }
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
         Here’s the first part of its description:\n\n",
    );
    let doc = ed
        .commands
        .lookup(name)
        .map(|id| ed.commands.get(id).doc)
        .unwrap_or("<< not documented >>");
    let first = doc.split("\n\n").next().unwrap_or("");
    for (i, line) in first.lines().enumerate() {
        if i != 0 {
            text.push('\n');
        }
        text.push_str("   ");
        super::help::expand_command_keys(ed, line, |s, binding| {
            if binding {
                key(&mut text, s);
            } else {
                text.push_str(s);
            }
        });
    }
    text.push_str("\n\nDo you want to use this command anyway?\n\nYou can now type:\n ");
    for (k, pad, what) in [
        (
            "n",
            "    ",
            "(also C-g) to cancel--don’t try the command; it remains disabled.\n ",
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

/// The user config, if noel read one (or would have: there was none).
fn config_file(ed: &Editor) -> Option<PathBuf> {
    if ed.options.no_config {
        return None;
    }
    ed.options.paths.config_file.clone()
}

fn read_command(ed: &mut Editor, prompt: &str) -> Result<&'static str, CmdError> {
    let names = ed.commands.names();
    let name = ed.completing_read(
        prompt,
        names,
        Require::Yes,
        "",
        HistKind::Minibuffer,
        Vec::new(),
    )?;
    match ed.commands.lookup(&name) {
        Some(id) => Ok(ed.commands.get(id).name),
        None => Err(CmdError::user(format!("Invalid command name ‘{name}’"))),
    }
}

fn enable_command(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let name = read_command(ed, "Enable command: ")?;
    en_disable_command(ed, name, false)
}

fn disable_command(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let name = read_command(ed, "Disable command: ")?;
    en_disable_command(ed, name, true)
}

/// `en/disable-command`: disables or enables `name` for the session, and
/// says so in the config's `[disabled-commands]`, keeping the rest of the
/// file as it is, as Emacs rewrites the `put` form in the init file.
/// Started with `-q`, a config there would lose its settings, which
/// Emacs refuses as well.
pub fn en_disable_command(ed: &mut Editor, name: &'static str, disable: bool) -> CmdResult {
    let Some(path) = ed.options.paths.config_file.clone() else {
        return Err(CmdError::user("No config file to save the setting in"));
    };
    if ed.options.no_config && path.exists() {
        return Err(CmdError::user(
            "Saving settings from \"noel -q\" would overwrite existing customizations",
        ));
    }
    if disable {
        ed.disabled_commands.insert(name);
    } else {
        ed.disabled_commands.remove(name);
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(CmdError::user(format!("{}: {e}", path.display()))),
    };
    let mut doc: toml_edit::DocumentMut = text
        .parse()
        .map_err(|e| CmdError::user(format!("{}: {e}", path.display())))?;
    let table = doc
        .entry("disabled-commands")
        .or_insert_with(toml_edit::table)
        .as_table_mut()
        .ok_or_else(|| {
            CmdError::user(format!(
                "{}: [disabled-commands] must be a table",
                path.display()
            ))
        })?;
    table[name] = toml_edit::value(disable);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&path, doc.to_string())
        .map_err(|e| CmdError::user(format!("{}: {e}", path.display())))?;
    ed.message(format!("Wrote {}", path.display()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::Harness;

    // The batch oracle can't cover these: its `emacs -Q` has no init file,
    // and `enable-command` would write the real `~/.emacs`. They follow
    // what novice.el does with an init file.

    /// A harness whose user config is `config.toml` in its directory,
    /// holding `text`.
    fn with_config(text: &str) -> (Harness, std::path::PathBuf) {
        let mut h = Harness::new().file("t.txt", "abc def\n");
        let path = h.dir.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        h.ed.options.no_config = false;
        h.ed.options.paths.config_file = Some(path.clone());
        (h, path)
    }

    #[test]
    fn y_and_y_again_enables_it_in_the_config() {
        let (mut h, path) = with_config("# mine\n[settings]\nfill-column = 72\n");
        h.type_keys("C-x h C-x C-u y y");
        assert_eq!(h.text(), "ABC DEF\n");
        let log = h.ed.buf(h.ed.messages).contents();
        assert!(
            log.contains("Enable command for future editing sessions also? (y or n) y"),
            "{log}"
        );
        assert!(log.contains(&format!("Wrote {}", path.display())), "{log}");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "# mine\n[settings]\nfill-column = 72\n\n[disabled-commands]\nupcase-region = false\n"
        );
        // It asks no more.
        h.type_keys("C-x h C-x C-u");
        assert!(h.ed.find_buffer("*Disabled Command*").is_none());
    }

    #[test]
    fn y_and_n_enables_it_for_the_session_only() {
        let (mut h, path) = with_config("");
        h.type_keys("C-x h C-x C-u y n");
        assert_eq!(h.text(), "ABC DEF\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        assert!(!h.ed.disabled_commands.contains("upcase-region"));
    }

    #[test]
    fn disable_command_writes_true_over_the_old_entry() {
        #[cfg(debug_assertions)]
        let _trace =
            crate::testing::CommandTrace::start("workflow", "novice_update_disabled_commands");
        let (mut h, path) = with_config("[disabled-commands]\nupcase-region = false # yes\n");
        h.ed.disabled_commands.remove("upcase-region");
        h.type_keys("M-x disable-command RET upcase-region RET");
        assert!(h.ed.disabled_commands.contains("upcase-region"));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("upcase-region = true"), "{text}");
        assert_eq!(text.matches("upcase-region").count(), 1, "{text}");
        h.type_keys("M-x enable-command RET downcase-region RET");
        assert!(!h.ed.disabled_commands.contains("downcase-region"));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("downcase-region = false"), "{text}");
    }

    #[test]
    fn started_with_q_it_keeps_the_config() {
        let (mut h, path) = with_config("[settings]\n");
        h.ed.options.no_config = true;
        h.type_keys("M-x enable-command RET upcase-region RET");
        assert_eq!(
            h.message().as_deref(),
            Some("Saving settings from \"noel -q\" would overwrite existing customizations")
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[settings]\n");
        // And the question doesn't offer it.
        h.type_keys("C-x h C-x C-u y");
        assert_eq!(h.text(), "ABC DEF\n");
    }

    // Only noel persists disabled commands in TOML.
    #[test]
    fn depth_cancel_disabled_commands() {
        #[cfg(debug_assertions)]
        let _trace = crate::testing::CommandTrace::start("workflow", "cancel_disabled_commands");
        let config = "[settings]\nfill-column = 72\n";
        let (mut h, path) = with_config(config);
        let disabled = h.ed.disabled_commands.clone();
        for keys in [
            "M-x disable-command RET forward-char C-g",
            "M-x enable-command RET upcase-region C-g",
        ] {
            h.type_keys(keys);
            assert_eq!(h.message().as_deref(), Some("Quit"));
            assert!(h.ed.mini.is_none());
            assert_eq!(h.ed.disabled_commands, disabled);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), config);
        }
        h.type_keys("M-x disable-command RET forward-char RET");
        assert!(h.ed.disabled_commands.contains("forward-char"));
        h.type_keys("M-x enable-command RET forward-char RET");
        assert_eq!(h.ed.disabled_commands, disabled);
        let saved = std::fs::read_to_string(path).unwrap();
        assert!(saved.contains("forward-char = false"));
        assert!(saved.starts_with(config));
    }
}
