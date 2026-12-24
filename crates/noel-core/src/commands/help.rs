//! Help commands, built from the command and setting registries.

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandId, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::key::describe_keys;
use crate::minibuffer::{HistKind, Require};
use crate::settings::{SettingId, Source};
use crate::window::{QuitRestore, WindowId};

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "emacs-version",
            emacs_version,
            n,
            "&optional HERE",
            "Show the version of noel that is running.\nWith a prefix argument, insert it at point instead."
        ),
        cmd!(
            "version",
            emacs_version,
            n,
            "&optional HERE",
            "Show the version of noel that is running.\nWith a prefix argument, insert it at point instead."
        ),
        cmd!(
            "view-lossage",
            view_lossage,
            n,
            "",
            "Display last few input keystrokes and the commands run."
        ),
        cmd!(
            "describe-command",
            describe_command_cmd,
            n,
            "COMMAND",
            "Display the full documentation of COMMAND (a symbol)."
        ),
        cmd!(
            "describe-symbol",
            describe_symbol,
            n,
            "SYMBOL &optional BUFFER FRAME",
            "Display the full documentation of SYMBOL.\nWill show the info of SYMBOL as a function and/or variable."
        ),
        cmd!(
            "describe-char",
            describe_char,
            n,
            "POS &optional BUFFER",
            "Describe position POS (interactively, point) and the char after POS."
        ),
        cmd!(
            "noel-reload-queries",
            noel_reload_queries,
            n,
            "",
            "Compile the highlight queries again, reading the ones in\n~/.config/noel/queries afresh. Problems are listed in *Warnings*."
        ),
        cmd!(
            "describe-key",
            describe_key,
            n,
            "&optional KEY-LIST BUFFER UP-EVENT",
            "Show the documentation of the command a key sequence runs."
        ),
        cmd!(
            "describe-key-briefly",
            describe_key_briefly,
            n,
            "&optional KEY INSERT UNTRANSLATED",
            "Say in the echo area which command a key sequence runs."
        ),
        cmd!(
            "describe-function",
            describe_function,
            n,
            "FUNCTION",
            "Show the documentation of a command."
        ),
        cmd!(
            "describe-variable",
            describe_variable,
            n,
            "VARIABLE &optional BUFFER FRAME",
            "Show a setting's value, where it came from, and its documentation."
        ),
        cmd!(
            "describe-bindings",
            describe_bindings,
            n,
            "&optional PREFIX BUFFER",
            "List every key binding active in the current buffer."
        ),
        cmd!(
            "where-is",
            where_is,
            n,
            "DEFINITION &optional INSERT",
            "Say which keys run a command."
        ),
        cmd!(
            "describe-mode",
            describe_mode,
            n,
            "&optional BUFFER",
            "Describe the current major mode and its key bindings."
        ),
        cmd!(
            "view-echo-area-messages",
            view_echo_area_messages,
            n,
            "",
            "Show the *Messages* buffer, which logs every message shown."
        ),
        cmd!(
            "help-for-help",
            help_for_help,
            n,
            "",
            "Summarize the help commands."
        ),
    ]
}

/// Fills `text` to `width` columns at spaces, keeping blank lines.
pub(crate) fn fill(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut col = 0;
    for (i, word) in text.split(' ').enumerate() {
        let w = unicode_width::UnicodeWidthStr::width(word);
        if i > 0 {
            if col + 1 + w > width {
                out.push('\n');
                col = 0;
            } else {
                out.push(' ');
                col += 1;
            }
        }
        out.push_str(word);
        col += w;
    }
    out
}

/// What a `*Help*` buffer shows, so that `g` can make it again (Emacs's
/// `help-xref-stack-item`).
#[derive(Clone, Debug)]
pub enum HelpItem {
    /// A command, as `describe-function` describes it, or `describe-key`
    /// with its own first line.
    Command {
        id: CommandId,
        header: String,
        buffer: BufferId,
    },
    /// What keys run in a buffer (`describe-key`).
    Key {
        keys: Vec<crate::key::Key>,
        buffer: BufferId,
    },
    /// A setting, with its value in a buffer.
    Variable { id: SettingId, buffer: BufferId },
    /// A buffer's key bindings.
    Bindings { buffer: BufferId },
    /// A buffer's major mode.
    Mode { buffer: BufferId },
    /// `help-for-help`'s list.
    HelpCommands,
    /// The keys typed and the commands run (`view-lossage`).
    Lossage,
    /// A command, a setting, or both, by name (`describe-symbol`).
    Symbol { name: String, buffer: BufferId },
    /// The character at a position of a buffer (`describe-char`).
    Char { buffer: BufferId, pos: usize },
}

/// The text of `item`'s help, as it is now. A buffer since killed is the
/// current one.
fn help_text(ed: &Editor, item: &HelpItem) -> String {
    let live = |b: BufferId| {
        if ed.buffers.contains_key(b) {
            b
        } else {
            ed.current
        }
    };
    match item {
        HelpItem::Command { id, header, buffer } => command_help(ed, *id, header, live(*buffer)),
        HelpItem::Key { keys, buffer } => {
            let maps = ed.buffer_keymaps(live(*buffer));
            let cmd = match ed.keymaps.lookup(&maps, keys) {
                crate::keymap::Lookup::Command(c) => Some(c),
                _ => None,
            };
            match describe_command_at_keys(ed, &maps, keys, cmd) {
                Ok((header, id)) => command_help(ed, id, &header, live(*buffer)),
                Err(m) => format!("{m}\n"),
            }
        }
        HelpItem::Variable { id, buffer } => variable_help(ed, *id, live(*buffer)),
        HelpItem::Bindings { buffer } => bindings_help(ed, live(*buffer)),
        HelpItem::Mode { buffer } => mode_help(ed, live(*buffer)),
        HelpItem::HelpCommands => HELP_COMMANDS.to_string(),
        HelpItem::Lossage => lossage_help(ed),
        HelpItem::Symbol { name, buffer } => symbol_help(ed, name, live(*buffer)),
        HelpItem::Char { buffer, pos } => char_help(ed, live(*buffer), *pos),
    }
}

/// Shows `item`'s help in `*Help*`, which keeps it for `g`.
fn show_help_item(ed: &mut Editor, item: HelpItem) {
    let text = help_text(ed, &item);
    let hb = show_help(ed, &text);
    ed.buf_mut(hb).help = Some(item);
}

/// `help-mode-revert-buffer` (`g` in `*Help*`): makes buffer `b`'s help
/// again, unasked, keeping point; `None` if `b` has none.
pub fn revert_help(ed: &mut Editor, b: BufferId) -> Option<CmdResult> {
    let item = ed.buf(b).help.clone()?;
    let text = help_text(ed, &item);
    let pos = ed.buf(b).point();
    let buf = ed.buf_mut(b);
    buf.set_contents(&text);
    buf.text.set_modified(false);
    buf.text.set_read_only(true);
    let pos = pos.min(buf.len());
    let pos = buf.text.rope().floor_char_boundary(pos);
    buf.text.set_point(pos);
    for w in ed.windows_showing(b) {
        ed.set_window_point(w, pos);
    }
    Some(Ok(()))
}

/// Shows `text` in `*Help*` in another window, as `help-mode` buffers are
/// shown, and returns it.
pub fn show_help(ed: &mut Editor, text: &str) -> BufferId {
    let hb = ed.get_buffer_create("*Help*", BufferKind::Help, Mode::Help);
    let shown = !ed.windows_showing(hb).is_empty();
    ed.buf_mut(hb).help = None;
    ed.buf_mut(hb).set_contents(text);
    ed.buf_mut(hb).text.set_modified(false);
    ed.buf_mut(hb).text.set_read_only(true);
    let (w, _created) = crate::commands::windows::display_buffer(ed, hb);
    ed.set_window_start(w, 0);
    ed.set_window_point(w, 0);
    if ed.get::<crate::settings::s::HelpWindowSelect>() {
        ed.select_window(w);
    }
    if let Some(msg) = help_window_message(ed, w, shown) {
        ed.message(msg);
    }
    hb
}

/// What `help-window-setup` says about help window `w`: how to quit it
/// and, unless its text ends on the screen, how to scroll it. Nothing if
/// `w` already showed `*Help*`.
fn help_window_message(ed: &mut Editor, w: WindowId, shown: bool) -> Option<String> {
    let delete = match ed.win(w).quit_restore {
        _ if shown => return None,
        Some(QuitRestore::Delete) => true,
        Some(QuitRestore::PreviousBuffer) => false,
        None => return None,
    };
    let (quit, scroll) = if w == ed.selected {
        let quit = if delete {
            "Type q to delete help window"
        } else {
            "Type q to restore previous buffer"
        };
        (quit, Some(", C-v to scroll help."))
    } else if ed.tree.leaves().len() == 2 {
        let quit = if delete {
            "Type C-x 1 to delete the help window"
        } else {
            "Type q in help window to restore its previous buffer"
        };
        (quit, Some(", C-M-v to scroll help."))
    } else {
        let quit = if delete {
            "Type q in help window to delete it"
        } else {
            "Type q in help window to restore previous buffer"
        };
        (quit, None)
    };
    let end = ed.buf(ed.win(w).buffer).len();
    let scroll = if crate::commands::motion::pos_visible(ed, w, end) {
        Some(".")
    } else {
        scroll
    };
    Some(format!("{quit}{}", scroll.unwrap_or("")))
}

/// The effective keys of a command, for "It is bound to".
fn bindings_of(ed: &Editor, id: CommandId, b: BufferId) -> Vec<String> {
    ed.keymaps
        .effective_keys(&ed.buffer_keymaps(b), id)
        .iter()
        .map(|k| describe_keys(k))
        .collect()
}

fn command_help(ed: &Editor, id: CommandId, header: &str, b: BufferId) -> String {
    let spec = ed.commands.get(id);
    let mut s = fill(header, 70);
    s.push_str("\n\n");
    let keys = bindings_of(ed, id, b);
    if !keys.is_empty() {
        s.push_str(&fill(&format!("It is bound to {}.", keys.join(", ")), 70));
        s.push_str("\n\n");
    }
    if spec.args.is_empty() {
        s.push_str(&format!("({})\n\n", spec.name));
    } else {
        s.push_str(&format!("({} {})\n\n", spec.name, spec.args));
    }
    s.push_str(&strip_command_keys(ed, spec.doc));
    s.push('\n');
    s
}

/// Replaces `\\[command]` in doc strings with its key, as
/// `substitute-command-keys` does.
pub(crate) fn strip_command_keys(ed: &Editor, doc: &str) -> String {
    let mut out = String::new();
    expand_command_keys(ed, doc, |s, _| out.push_str(s));
    out.replace('`', "‘").replace("'", "’").replace("‘‘", "``")
}

/// Keep the key spans separate for help buffers that style them.
pub(super) fn expand_command_keys(ed: &Editor, doc: &str, mut emit: impl FnMut(&str, bool)) {
    let mut rest = doc;
    while let Some(i) = rest.find("\\[") {
        emit(&rest[..i], false);
        let after = &rest[i + 2..];
        let Some(j) = after.find(']') else {
            emit(&rest[i..], false);
            return;
        };
        let name = &after[..j];
        let keys = ed
            .commands
            .lookup(name)
            .map(|id| bindings_of(ed, id, ed.current))
            .unwrap_or_default();
        // Prefer a conventional keyboard chord to its terminal
        // function-key equivalent, e.g. C-n over <down>.
        match keys
            .iter()
            .min_by_key(|k| (k.matches(' ').count(), k.contains('<')))
        {
            Some(k) => emit(k, true),
            None => emit(&format!("M-x {name}"), true),
        }
        rest = &after[j + 1..];
    }
    emit(rest, false);
}

fn describe_command_at_keys(
    ed: &Editor,
    maps: &[crate::keymap::KeymapId],
    keys: &[crate::key::Key],
    cmd: Option<CommandId>,
) -> Result<(String, CommandId), String> {
    let desc = describe_keys(keys);
    match cmd {
        None => Err(match ed.keymaps.source(maps, keys) {
            Some(origin) => format!("{desc} is undefined (unbound by {origin})"),
            None => format!("{desc} is undefined"),
        }),
        Some(id) => {
            let name = ed.commands.get(id).name;
            let origin = ed.keymaps.origin(maps, keys).unwrap_or("global-map");
            Ok((
                format!(
                    "{desc} runs the command {name} (found in {origin}), which is an interactive command in ‘noel’."
                ),
                id,
            ))
        }
    }
}

pub fn describe_key(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (keys, cmd) = ed
        .read_key_sequence_with_prompt("Describe the following key, mouse click, or menu item: ")?;
    ed.record_command_history();
    match describe_command_at_keys(ed, &ed.active_keymaps(), &keys, cmd) {
        Err(m) => {
            ed.message(m);
            Ok(())
        }
        Ok(_) => {
            let buffer = ed.current;
            let keys = keys.to_vec();
            show_help_item(ed, HelpItem::Key { keys, buffer });
            Ok(())
        }
    }
}

pub fn describe_key_briefly(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (keys, cmd) = ed.read_key_sequence_with_prompt(
        "Describe the following key, mouse click, or menu item briefly: ",
    )?;
    ed.record_command_history();
    let desc = describe_keys(&keys);
    let mut message = match cmd {
        None => format!("{desc} is undefined"),
        Some(id) => format!("{desc} runs the command {}", ed.commands.get(id).name),
    };
    if let Some(origin) = ed.keymaps.source(&ed.active_keymaps(), &keys) {
        message.push_str(&format!(" ({origin})"));
    }
    ed.message(message);
    Ok(())
}

/// Reads a command's name, which empty input takes `default` for or is
/// the error `none` without one (`help-fns--describe-function-or-command-prompt`).
fn read_command_name(
    ed: &mut Editor,
    prompt: &str,
    default: Option<&'static str>,
    none: &str,
) -> Result<CommandId, CmdError> {
    let names = ed.commands.names();
    let p = crate::minibuffer::format_prompt(prompt, default);
    let defaults = default.map(str::to_string).into_iter().collect();
    let name = ed.completing_read(&p, names, Require::Yes, "", HistKind::Minibuffer, defaults)?;
    let name = match (name.is_empty(), default) {
        (false, _) => name,
        (true, Some(d)) => d.to_string(),
        (true, None) => return Err(CmdError::user(none)),
    };
    ed.commands
        .lookup(&name)
        .ok_or_else(|| CmdError::user(format!("Symbol is not a command: {name}")))
}

pub fn describe_function(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let id = read_command_name(
        ed,
        "Describe function",
        None,
        "You didn’t specify a function symbol",
    )?;
    describe_command(ed, id);
    Ok(())
}

/// Shows a command's documentation in `*Help*`, as `describe-function`
/// does.
pub(crate) fn describe_command(ed: &mut Editor, id: CommandId) {
    let name = ed.commands.get(id).name;
    let header = format!("{name} is an interactive command in ‘noel’.");
    show_help_item(
        ed,
        HelpItem::Command {
            id,
            header,
            buffer: ed.current,
        },
    );
}

pub fn describe_variable(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let names: Vec<String> = SettingId::ALL
        .iter()
        .map(|id| id.name().to_string())
        .collect();
    let name = ed.completing_read(
        "Describe variable: ",
        names,
        Require::Yes,
        "",
        HistKind::Minibuffer,
        Vec::new(),
    )?;
    let id = SettingId::from_name(&name)
        .ok_or_else(|| CmdError::user(format!("No such variable: {name}")))?;
    let buffer = ed.current;
    show_help_item(ed, HelpItem::Variable { id, buffer });
    Ok(())
}

/// `describe-variable`'s text for setting `id` in buffer `b`.
fn variable_help(ed: &Editor, id: SettingId, b: BufferId) -> String {
    let name = id.name();
    let (v, src) = ed.settings.lookup(id, Some(&ed.buf(b).local), None);
    let spec = id.spec();
    let mut s = format!("{name} is a variable defined in ‘noel’.\n\n");
    let where_ = match &src {
        Source::Runtime if spec.scope == crate::settings::Scope::PerBuffer => {
            format!("Its value in buffer ‘{}’ is {}", ed.buf(b).name, id.show(v))
        }
        _ => format!("Its value is {}", id.show(v)),
    };
    s.push_str(&where_);
    s.push('\n');
    let origin = match src {
        Source::Default => "the built-in default".to_string(),
        Source::LanguageDefault(l) => format!("the built-in default for {l}"),
        Source::UserConfig => "your config file".to_string(),
        Source::UserConfigLanguage(l) => format!("your config file's [language.{l}]"),
        Source::ProjectConfig(p) => format!("the project config {}", p.display()),
        Source::Runtime => "set in this session".to_string(),
    };
    s.push_str(&format!("It comes from {origin}.\n"));
    if spec.scope == crate::settings::Scope::PerBuffer {
        s.push_str("\n  Automatically becomes buffer-local when set.\n");
    }
    let default = ed.settings.default_value(id);
    if default != v {
        s.push_str(&format!("\nOriginal value was {}\n", id.show(default)));
    }
    s.push_str("\nDocumentation:\n");
    s.push_str(&strip_command_keys(ed, spec.doc));
    s.push('\n');
    s
}

pub fn describe_bindings(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let buffer = ed.current;
    show_help_item(ed, HelpItem::Bindings { buffer });
    Ok(())
}

/// `describe-bindings`'s text for buffer `b`.
fn bindings_help(ed: &Editor, b: BufferId) -> String {
    let mode = ed.buf(b).mode;
    let mut s = String::from("Key             Binding\n\n");
    let mut sections = Vec::new();
    let active = ed.buffer_keymaps(b);
    let mut seen = std::collections::HashSet::new();
    for m in crate::keymaps::minor_mode_maps(ed, b) {
        sections.push((ed.keymaps.get(m).name.clone(), m));
    }
    if let Some(m) = ed.keymaps.by_name(mode.command()) {
        sections.push((format!("{} Mode Overrides", mode.name()), m));
    }
    if let Some(m) = crate::keymaps::mode_map(ed, mode) {
        sections.push((format!("{} Mode Bindings", mode.name()), m));
    }
    sections.push(("Global Bindings".to_string(), ed.global_map));
    for (title, map) in sections {
        s.push_str(&format!("{title}:\n\n"));
        for (keys, id) in ed.keymaps.bindings(map) {
            let id = ed.keymaps.remapped(&active, id);
            if ed.keymaps.lookup(&active, &keys) != crate::keymap::Lookup::Command(id)
                || !seen.insert(keys.clone())
            {
                continue;
            }
            let k = describe_keys(&keys);
            let name = ed.commands.get(id).name;
            if name == "self-insert-command" {
                continue;
            }
            s.push_str(&format!("{k:<16}{name}"));
            if let Some(source) = ed.keymaps.source(&active, &keys) {
                s.push_str(&format!(" ({source})"));
            }
            s.push('\n');
        }
        s.push('\n');
    }
    s
}

pub fn where_is(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let id = read_command_name(ed, "Where is command", None, "No command")?;
    let name = ed.commands.get(id).name;
    let keys = bindings_of(ed, id, ed.current);
    if keys.is_empty() {
        ed.message(format!("{name} is not on any key"));
    } else {
        ed.message(format!("{name} is on {}", keys.join(", ")));
    }
    Ok(())
}

/// `M-x noel-reload-queries`: compiles the highlight queries again,
/// reading the override directory afresh (design §15.2).
pub fn noel_reload_queries(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let errors = noel_syntax::reload_queries();
    ed.needs_redisplay = true;
    if errors.is_empty() {
        ed.message("Reloaded the highlight queries");
    } else {
        let n = errors.len();
        crate::config::show_warnings(ed, &errors);
        ed.message(format!(
            "Reloaded the highlight queries, with {n} problem{}",
            if n == 1 { "" } else { "s" }
        ));
    }
    Ok(())
}

pub fn describe_mode(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let buffer = ed.current;
    show_help_item(ed, HelpItem::Mode { buffer });
    Ok(())
}

/// `describe-mode`'s text for buffer `b`.
fn mode_help(ed: &Editor, b: BufferId) -> String {
    let mode = ed.buf(b).mode;
    let mut s = format!(
        "The major mode is {} mode, defined in ‘noel’:\n\n",
        mode.name()
    );
    s.push_str(match mode {
        crate::buffer::Mode::Text => "Major mode for editing text written for humans to read.\nTAB indents like the previous nonblank line (`indent-relative').\n",
        crate::buffer::Mode::Dired => "Directory editor.  RET visits a file, o visits in another window, ^ goes up.\nm marks, u unmarks, C copies, R renames, D deletes.  d flags for x.\ng rereads the directory.  q quits.\n",
        crate::buffer::Mode::Help => "Major mode for viewing help text.\nq leaves the help window; SPC and DEL scroll.\n",
        crate::buffer::Mode::BufferMenu => "Major mode for the buffer menu.\nd marks a buffer for killing, s for saving, u unmarks, and x does it.\nRET shows the buffer on the line.\n",
        crate::buffer::Mode::Completions => "Major mode for the list of completions.\nRET chooses the completion at point.\n",
        crate::buffer::Mode::Messages => "Major mode for the log of echo-area messages.\n",
        _ => "Major mode with no special features.\n",
    });
    s.push_str(&format!("\nIn this mode, ‘{}’ runs.\n", mode.command()));
    strip_command_keys(ed, &s)
}

/// `view-lossage` (`C-h l`): the last keys typed, each command's after
/// them as a comment, with point at the end of the last line.
pub fn view_lossage(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    show_help_item(ed, HelpItem::Lossage);
    if let Some(hb) = ed.find_buffer("*Help*") {
        let t = &ed.buf(hb).text;
        let end = t
            .len()
            .saturating_sub(usize::from(t.char_before(t.len()) == Some('\n')));
        ed.buf_mut(hb).text.set_point(end);
        for w in ed.windows_showing(hb) {
            ed.set_window_point(w, end);
        }
    }
    Ok(())
}

/// `view-lossage`'s text: the keys, and after the keys of each command
/// the command, as a comment. A command a keyboard macro ran has no keys,
/// and an undefined key's command is `nil`.
fn lossage_help(ed: &Editor) -> String {
    let parts: Vec<String> = ed
        .lossage
        .iter()
        .map(|l| match l {
            crate::editor::Lossage::Key(k) => describe_keys(&[*k]),
            crate::editor::Lossage::Command(c) => format!(";; {c}\n"),
        })
        .collect();
    let text = format!(" {}", parts.join(" "));
    let fill = match ed.settings.default_value(SettingId::FillColumn) {
        crate::settings::Value::Int(n) => *n,
        _ => 70,
    };
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    for i in 0..lines.len() {
        if let Some(line) = comment_indent(&lines, i, fill) {
            lines[i] = line;
        }
    }
    // `indent-to` pads with tabs where `indent-tabs-mode` has it.
    let tabs =
        ed.setting_value(SettingId::IndentTabsMode, None) == &crate::settings::Value::Bool(true);
    let tw = match ed.setting_value(SettingId::TabWidth, None) {
        crate::settings::Value::Int(n) => *n as usize,
        _ => 8,
    };
    if tabs {
        use unicode_width::UnicodeWidthStr;
        for line in &mut lines {
            if let Some((col, _, keys)) = comment_columns(line)
                && !keys.is_empty()
            {
                let comment = &line[line.find(";; ").unwrap_or(0)..];
                let pad =
                    crate::commands::edit::indent_string_with(keys.width(), col as usize, true, tw);
                *line = format!("{keys}{pad}{comment}");
            }
        }
    }
    lines.concat()
}

/// A line's comment's column, its end's, and its keys, if it has one.
fn comment_columns(line: &str) -> Option<(i64, i64, &str)> {
    use unicode_width::UnicodeWidthStr;
    let (before, _) = line.split_once(";; ")?;
    let body = line.trim_end_matches('\n');
    let keys = before.trim_end_matches([' ', '\t']);
    Some((before.width() as i64, body.width() as i64, keys))
}

/// The column `view-lossage` aligns its comments to (`comment-column`).
const LOSSAGE_COMMENT_COLUMN: i64 = 24;

/// Line `i` of `lines` with its `;; ` comment moved as `comment-indent`
/// moves it with `view-lossage`'s `comment-column` of 24: after keys, to
/// the comment column of the line before if that fits, or else to the
/// column nearest 24 among those that fit it and the lines after it up to
/// one that it can't share a column with, a column fitting a line if it
/// is past its keys and the comment then ends by `fill-column`. A comment
/// with no keys before it is indented as the line before. None if the
/// line has no comment.
fn comment_indent(lines: &[String], i: usize, fill: i64) -> Option<String> {
    use unicode_width::UnicodeWidthStr;
    let columns = comment_columns;
    let line = &lines[i];
    let (col, eol, keys) = columns(line)?;
    let comment = &line[line.find(";; ")?..];
    let indentation = |l: &str| l.len() - l.trim_start_matches([' ', '\t']).len();
    if keys.is_empty() {
        // `indent-according-to-mode` with `indent-relative`: the previous
        // line's indentation, or none after a blank line or at the top.
        let to = match i.checked_sub(1).map(|j| lines[j].as_str()) {
            Some(prev) if !prev.trim().is_empty() => indentation(prev),
            _ => 0,
        };
        return Some(format!("{}{comment}", " ".repeat(to)));
    }
    let mut min = keys.width() as i64 + 1;
    let mut max = (col + fill - eol).max(min);
    let prev = i.checked_sub(1).and_then(|j| columns(&lines[j]));
    let to = match prev {
        Some((other, _, _)) if min <= other && other <= max => other,
        _ => {
            for next in &lines[i + 1..] {
                let Some((ocol, oeol, okeys)) = columns(next) else {
                    break;
                };
                let (omin, omax) = (okeys.width() as i64 + 1, ocol + fill - oeol);
                if omax >= min && omin <= max {
                    min = min.max(omin);
                    max = max.min(omax);
                } else {
                    break;
                }
            }
            min.max(max.min(LOSSAGE_COMMENT_COLUMN))
        }
    };
    let pad = (to - keys.width() as i64).max(0) as usize;
    Some(format!("{keys}{}{comment}", " ".repeat(pad)))
}

/// `describe-command` (`C-h x`): a command's documentation, the last one
/// that read its arguments the default.
pub fn describe_command_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let default = ed.command_history.first().copied();
    let id = read_command_name(
        ed,
        "Describe command",
        default,
        "You didn’t specify a command’s symbol",
    )?;
    describe_command(ed, id);
    Ok(())
}

/// `describe-symbol` (`C-h o`): what a name is, as a command and as a
/// setting.
pub fn describe_symbol(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let known =
        |ed: &Editor, n: &str| ed.commands.lookup(n).is_some() || SettingId::from_name(n).is_some();
    let default = crate::commands::search::symbol_at_point(ed).filter(|s| known(ed, s));
    let mut names = ed.commands.names();
    names.extend(SettingId::ALL.iter().map(|id| id.name().to_string()));
    names.sort();
    names.dedup();
    let prompt = crate::minibuffer::format_prompt("Describe symbol", default.as_deref());
    let name = ed.completing_read(
        &prompt,
        names,
        Require::Yes,
        "",
        HistKind::Minibuffer,
        default.clone().into_iter().collect(),
    )?;
    let name = match (name.is_empty(), default) {
        (true, Some(d)) => d,
        (true, None) => return Err(CmdError::user("You didn't specify a function or variable")),
        (false, _) => name,
    };
    let buffer = ed.current;
    show_help_item(ed, HelpItem::Symbol { name, buffer });
    Ok(())
}

/// `describe-symbol`'s text: a command's help, and a setting's after it if
/// the name is both, with a line between.
fn symbol_help(ed: &Editor, name: &str, b: BufferId) -> String {
    let command = ed.commands.lookup(name).map(|id| {
        let header = format!("{name} is an interactive command in ‘noel’.");
        command_help(ed, id, &header, b)
    });
    let setting = SettingId::from_name(name).map(|id| variable_help(ed, id, b));
    match (command, setting) {
        (Some(c), Some(v)) => {
            // `make-separator-line` on a terminal.
            let width = ed.tree.rect(ed.selected).map_or(80, |r| r.w as usize);
            let line = "-".repeat(width.saturating_sub(1));
            format!(
                "{}\n\n{line}\n{name} is also a variable.\n\n{v}",
                c.trim_end()
            )
        }
        (Some(c), None) => c,
        (None, Some(v)) => v,
        (None, None) => String::new(),
    }
}

/// `describe-char` (`C-u C-x =`): what the character after point is.
pub fn describe_char(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let scan = ed.mini_scan();
    let (t, pos) = scan
        .as_ref()
        .map_or((&ed.cur().text, ed.point()), |s| (&s.text, s.point));
    if t.char_at(pos).is_none() {
        return Err(CmdError::user("No character follows specified position"));
    }
    let buffer = ed.current;
    show_help_item(ed, HelpItem::Char { buffer, pos });
    Ok(())
}

/// Unicode names of the printable ASCII characters. Like the rest of
/// the help text, these are also a source for `dabbrev-expand`.
fn ascii_name(c: char) -> Option<String> {
    const DIGITS: [&str; 10] = [
        "ZERO", "ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX", "SEVEN", "EIGHT", "NINE",
    ];
    let name = match c {
        'A'..='Z' => return Some(format!("LATIN CAPITAL LETTER {c}")),
        'a'..='z' => return Some(format!("LATIN SMALL LETTER {}", c.to_ascii_uppercase())),
        '0'..='9' => return Some(format!("DIGIT {}", DIGITS[(c as u8 - b'0') as usize])),
        ' ' => "SPACE",
        '!' => "EXCLAMATION MARK",
        '"' => "QUOTATION MARK",
        '#' => "NUMBER SIGN",
        '$' => "DOLLAR SIGN",
        '%' => "PERCENT SIGN",
        '&' => "AMPERSAND",
        '\'' => "APOSTROPHE",
        '(' => "LEFT PARENTHESIS",
        ')' => "RIGHT PARENTHESIS",
        '*' => "ASTERISK",
        '+' => "PLUS SIGN",
        ',' => "COMMA",
        '-' => "HYPHEN-MINUS",
        '.' => "FULL STOP",
        '/' => "SOLIDUS",
        ':' => "COLON",
        ';' => "SEMICOLON",
        '<' => "LESS-THAN SIGN",
        '=' => "EQUALS SIGN",
        '>' => "GREATER-THAN SIGN",
        '?' => "QUESTION MARK",
        '@' => "COMMERCIAL AT",
        '[' => "LEFT SQUARE BRACKET",
        '\\' => "REVERSE SOLIDUS",
        ']' => "RIGHT SQUARE BRACKET",
        '^' => "CIRCUMFLEX ACCENT",
        '_' => "LOW LINE",
        '`' => "GRAVE ACCENT",
        '{' => "LEFT CURLY BRACKET",
        '|' => "VERTICAL LINE",
        '}' => "RIGHT CURLY BRACKET",
        '~' => "TILDE",
        _ => return None,
    };
    Some(name.to_string())
}

/// Former Unicode names shown by describe-char. Controls use
/// these names in the absence of a printable character name.
fn ascii_old_name(c: char) -> Option<&'static str> {
    const CONTROLS: [&str; 32] = [
        "NULL",
        "START OF HEADING",
        "START OF TEXT",
        "END OF TEXT",
        "END OF TRANSMISSION",
        "ENQUIRY",
        "ACKNOWLEDGE",
        "BELL",
        "BACKSPACE",
        "CHARACTER TABULATION",
        "LINE FEED (LF)",
        "LINE TABULATION",
        "FORM FEED (FF)",
        "CARRIAGE RETURN (CR)",
        "SHIFT OUT",
        "SHIFT IN",
        "DATA LINK ESCAPE",
        "DEVICE CONTROL ONE",
        "DEVICE CONTROL TWO",
        "DEVICE CONTROL THREE",
        "DEVICE CONTROL FOUR",
        "NEGATIVE ACKNOWLEDGE",
        "SYNCHRONOUS IDLE",
        "END OF TRANSMISSION BLOCK",
        "CANCEL",
        "END OF MEDIUM",
        "SUBSTITUTE",
        "ESCAPE",
        "INFORMATION SEPARATOR FOUR",
        "INFORMATION SEPARATOR THREE",
        "INFORMATION SEPARATOR TWO",
        "INFORMATION SEPARATOR ONE",
    ];
    Some(match c {
        '\0'..='\x1f' => CONTROLS[c as usize],
        '\'' => "APOSTROPHE-QUOTE",
        '(' => "OPENING PARENTHESIS",
        ')' => "CLOSING PARENTHESIS",
        '.' => "PERIOD",
        '/' => "SLASH",
        '[' => "OPENING SQUARE BRACKET",
        '\\' => "BACKSLASH",
        ']' => "CLOSING SQUARE BRACKET",
        '^' => "SPACING CIRCUMFLEX",
        '_' => "SPACING UNDERSCORE",
        '`' => "SPACING GRAVE",
        '{' => "OPENING CURLY BRACKET",
        '|' => "VERTICAL BAR",
        '}' => "CLOSING CURLY BRACKET",
        '\x7f' => "DELETE",
        _ => return None,
    })
}

fn ascii_categories(c: char) -> Option<&'static str> {
    match c {
        'a'..='z' | 'A'..='Z' => Some(".:Base, L:Strong L2R, a:ASCII, l:Latin, r:Roman"),
        '0'..='9' => Some(".:Base, 6:digit, a:ASCII, l:Latin, r:Roman"),
        ' ' | '\\' | '~' => Some(".:Base, a:ASCII, l:Latin"),
        '\x7f' => Some("a:ASCII, l:Latin"),
        _ if c.is_ascii_graphic() => Some(".:Base, a:ASCII, l:Latin, r:Roman"),
        _ => None,
    }
}

/// Character help on a terminal. Script, category and character
/// names are currently available for ASCII.
fn char_help(ed: &Editor, b: BufferId, pos: usize) -> String {
    let buf = ed.buf(b);
    let scan = (b == ed.minibuffer).then(|| ed.mini_scan()).flatten();
    let t = scan.as_ref().map_or(&buf.text, |s| &s.text);
    let pos = t.rope().floor_char_boundary(pos.min(t.len()));
    let Some(c) = t.char_at(pos) else {
        return "No character follows specified position\n".to_string();
    };
    let p = t.char_index(pos) + 1;
    let total = t.char_count();
    let percent = ((100.0 * (p as f64 - 1.0)) / total.max(1) as f64).round_ties_even() as i64;
    let tw = ed.get_in::<crate::settings::s::TabWidth>(b).max(1) as usize;
    let col = crate::display::layout::current_column(t, pos, tw);
    let desc = if (c as u32) < 128 {
        crate::commands::edit::char_description(c)
    } else {
        c.to_string()
    };
    let n = c as u32;
    let mut bytes = [0u8; 4];
    let code: Vec<String> = c
        .encode_utf8(&mut bytes)
        .bytes()
        .map(|b| format!("#x{b:02X}"))
        .collect();
    let code = code.join(" ");
    let eol = match buf.file.as_ref().map(|f| f.format.eol) {
        Some(noel_text::Eol::Dos) => "dos",
        _ => "unix",
    };
    let coding = if buf.file.as_ref().is_some_and(|f| f.ascii_only) {
        "undecided"
    } else {
        "utf-8"
    };
    let charset = match n {
        0..=127 => "ascii (ASCII (ISO646 IRV))",
        128..=0xffff => "unicode-bmp (Unicode Basic Multilingual Plane (U+0000..U+FFFF))",
        _ => "unicode (Unicode (ISO10646))",
    };
    let name = ascii_name(c);
    let old_name = ascii_old_name(c);
    let mut s = String::new();
    let mut field = |label: &str, value: &str| {
        s.push_str(&format!("{label:>21}: {value}\n"));
    };
    field(
        "position",
        &format!("{p} of {total} ({percent}%), column: {col}"),
    );
    field(
        "character",
        &format!("{desc} (displayed as {desc}) (codepoint {n}, #o{n:o}, #x{n:x})"),
    );
    field("charset", charset);
    field("code point in charset", &format!("0x{n:02X}"));
    if c.is_ascii() {
        field("script", "latin");
    }
    field("syntax", &syntax_description(buf.mode, c));
    if let Some(categories) = ascii_categories(c) {
        field("category", categories);
    }
    let mut input = format!("type \"C-x 8 RET {n:x}\"");
    let input_name = match c {
        '\x07' => Some("BELL (BEL)"),
        _ => name.as_deref().or(old_name),
    };
    if let Some(label) = input_name {
        input.push_str(&format!(" or \"C-x 8 RET {label}\""));
    }
    field("to input", &input);
    field("buffer code", &code);
    field(
        "file code",
        &format!("{code} (encoded by coding system {coding}-{eol})"),
    );
    field("display", &format!("terminal code {code}"));
    if c < ' ' && !matches!(c, '\t' | '\n') {
        field("hardcoded face", "escape-glyph");
    }
    let (cat, cat_desc) = noel_text::regex::general_category(c);
    s.push_str("\nCharacter code properties: customize what to show\n");
    if let Some(name) = name {
        s.push_str(&format!("  name: {name}\n"));
    }
    if let Some(old) = old_name {
        s.push_str(&format!("  old-name: {old}\n"));
    }
    s.push_str(&format!("  general-category: {cat} ({cat_desc})\n"));
    if (' '..='\x7f').contains(&c) {
        s.push_str(&format!("  decomposition: ({n}) ('{c}')\n"));
    }
    s
}

/// A character's syntax in `mode`, as `describe-char` says it.
fn syntax_description(mode: Mode, c: char) -> String {
    if mode == Mode::Text && c == '\'' {
        return "w p\twhich means: word,\n\t  is a prefix character for ‘backward-prefix-chars’"
            .into();
    }
    let (class, means) = match c {
        '(' | '[' | '{' => {
            let close = match c {
                '(' => ')',
                '[' => ']',
                _ => '}',
            };
            return format!("({close}\twhich means: open, matches {close}");
        }
        ')' | ']' | '}' => {
            let open = match c {
                ')' => '(',
                ']' => '[',
                _ => '{',
            };
            return format!("){open}\twhich means: close, matches {open}");
        }
        c if c.is_whitespace() && c != '\x0b' => (' ', "whitespace"),
        c if crate::commands::motion::is_word_char_in(c, mode.word_punct()) => ('w', "word"),
        c if crate::commands::sexp::symbol_constituent_in(mode, c) => ('_', "symbol"),
        _ => ('.', "punctuation"),
    };
    format!("{class} \twhich means: {means}")
}

pub fn view_echo_area_messages(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let mb = ed.messages_buffer();
    let (w, _) = crate::commands::windows::display_buffer(ed, mb);
    let len = ed.buf(mb).len();
    ed.set_window_point(w, len);
    Ok(())
}

pub fn help_for_help(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    show_help_item(ed, HelpItem::HelpCommands);
    Ok(())
}

/// `help-for-help`'s list.
const HELP_COMMANDS: &str = "Help commands:\n\n\
C-h b  list key bindings (describe-bindings)\n\
C-h c  say which command a key runs (describe-key-briefly)\n\
C-h e  show the *Messages* log (view-echo-area-messages)\n\
C-h f  describe a command (describe-function)\n\
C-h k  describe the command a key runs (describe-key)\n\
C-h m  describe the current mode (describe-mode)\n\
C-h v  describe a setting (describe-variable)\n\
C-h w  say which keys run a command (where-is)\n";
// noel-reload-queries is noel's own; the oracle can't cover it. The
// override directory is global, so this test only overrides Diff, which
// no other test highlights.
/// The version of noel, as `emacs-version` gives Emacs's: `noel 0.1.0
/// (x86_64-unknown-linux-gnu, commit 12d47a9) of 2026-10-26`, the date
/// being the commit's. A build outside a git checkout has neither.
pub fn version_string() -> String {
    let mut s = format!(
        "noel {} ({}",
        env!("CARGO_PKG_VERSION"),
        env!("NOEL_TARGET")
    );
    let commit = env!("NOEL_COMMIT");
    if !commit.is_empty() {
        s.push_str(&format!(", commit {commit}"));
    }
    s.push(')');
    let date = env!("NOEL_COMMIT_DATE");
    if !date.is_empty() {
        s.push_str(&format!(" of {date}"));
    }
    s
}

/// `emacs-version` (also `version`): shows the version, or with a prefix
/// argument inserts it at point.
pub fn emacs_version(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let v = version_string();
    if arg.is_none() {
        ed.message(v);
        return Ok(());
    }
    ed.insert(&v)
}

#[cfg(test)]
mod tests {
    use crate::testing::Harness;

    // Emacs reads another key in its help screen, so the batch oracle
    // can check completion of `help` but not noel's summary after RET.
    #[test]
    fn m_x_help_shows_the_help_commands() {
        let h = Harness::new()
            .set("help-window-select", "t")
            .keys("M-x help RET");
        assert_eq!(h.ed.cur().name, "*Help*");
        assert_eq!(h.text(), super::HELP_COMMANDS);
    }

    // Sample the names directly as well as through the help buffer
    // recorded in the batch cases.
    #[test]
    fn describe_char_ascii_names() {
        for (c, name) in [
            ('a', "LATIN SMALL LETTER A"),
            ('Z', "LATIN CAPITAL LETTER Z"),
            ('0', "DIGIT ZERO"),
            ('"', "QUOTATION MARK"),
            ('\\', "REVERSE SOLIDUS"),
        ] {
            let h = Harness::new()
                .set("help-window-select", "t")
                .file("t.txt", &c.to_string())
                .keys("C-u C-x =");
            assert!(h.text().contains(&format!("  name: {name}\n")));
        }
    }

    // The batch oracle doesn't see noel's own help text, which isn't
    // Emacs's: these check it.
    #[test]
    fn describe_char_and_symbol() {
        let mut h = Harness::new()
            .set("help-window-select", "t")
            .file("t.txt", "é\n");
        h.type_keys("C-u C-x =");
        let text = h.text();
        for line in [
            "   position: 1 of 2 (0%), column: 0",
            "  character: é (displayed as é) (codepoint 233, #o351, #xe9)",
            "     syntax: w \twhich means: word",
            "buffer code: #xC3 #xA9",
            "  file code: #xC3 #xA9 (encoded by coding system utf-8-unix)",
            "  general-category: Ll (Letter, Lowercase)",
        ] {
            assert!(text.contains(line), "{line:?} in {text}");
        }
        // A name both a command and a setting has both helps.
        let both = crate::settings::SettingId::ALL
            .iter()
            .map(|id| id.name())
            .find(|n| h.ed.commands.lookup(n).is_some())
            .expect("a command that is also a setting");
        h.type_keys(&format!("C-h o {both} RET"));
        let text = h.text();
        assert!(
            text.contains(&format!("{both} is an interactive command")),
            "{text}"
        );
        assert!(
            text.contains(&format!("{both} is also a variable.")),
            "{text}"
        );
        assert!(
            text.contains(&format!("{both} is a variable defined")),
            "{text}"
        );
    }

    #[test]
    fn g_after_c_h_k_looks_the_key_up_again() {
        // In a diff, `o` inserts itself, and once it is read-only, goes to
        // the hunk's source.
        let mut h = Harness::new()
            .set("help-window-select", "t")
            .file("p.diff", "@@ -1 +1 @@\n-a\n+b\n");
        h.type_keys("C-h k o C-x o C-x C-q C-x o");
        assert!(
            h.text()
                .starts_with("o runs the command self-insert-command"),
            "{}",
            h.text()
        );
        h.type_keys("g");
        assert!(
            h.text().starts_with("o runs the command diff-goto-source"),
            "{}",
            h.text()
        );
    }

    #[test]
    fn view_lossage_made_again_has_the_keys_since() {
        let mut h = Harness::new()
            .set("help-window-select", "t")
            .file("t.txt", "abc\n");
        h.type_keys("x C-h l g");
        let text = h.text();
        assert!(text.ends_with(" g\t\t\t;; revert-buffer\n"), "{text}");
        assert!(
            text.starts_with(" x\t\t\t;; self-insert-command\n"),
            "{text}"
        );
    }

    // noel's help text isn't Emacs's, so the batch oracle only sees that
    // `g` asks and says nothing (help-revert*); these check the text.
    #[test]
    fn g_makes_the_help_again_where_point_was() {
        let mut h = Harness::new()
            .set("help-window-select", "t")
            .file("t.txt", "abc\n");
        h.type_keys("C-h v fill-column RET C-x o C-u 40 C-x f C-x o");
        let before = h.text();
        assert!(!before.contains("is 40"), "{before}");
        h.type_keys("C-n M-f g");
        let pt = h.point();
        assert!(
            h.text().contains("Its value in buffer ‘t.txt’ is 40"),
            "{}",
            h.text()
        );
        assert_eq!(h.point(), pt);
        assert_eq!(h.ed.cur().name, "*Help*");
        // C-x x g too, and for the other kinds of help.
        for keys in [
            "C-h k C-f",
            "C-h f forward-char RET",
            "C-h b",
            "C-h m",
            "C-h C-h",
        ] {
            h.type_keys(keys);
            let text = h.text();
            h.type_keys("C-x x g");
            assert_eq!(h.text(), text, "{keys}");
            assert_eq!(h.message(), None, "{keys}");
        }
    }

    // `version` describes noel, not Emacs, so the oracle can't compare
    // its text; these check Emacs's behavior around it.
    #[test]
    fn version_shows_or_inserts_the_version() {
        let v = super::version_string();
        assert!(v.starts_with(&format!("noel {} (", env!("CARGO_PKG_VERSION"))));
        assert!(!v.contains('\n'));
        let h = Harness::new().keys("M-x v e r s i o n RET");
        assert_eq!(h.message(), Some(v.clone()));
        let h = h.keys("M-x e m a c s - v e r s i o n RET");
        assert_eq!(h.message(), Some(v.clone()));
        // With a prefix argument, at point, with point after it.
        let h = Harness::new().keys("a b C-b C-u M-x v e r s i o n RET");
        assert_eq!(h.text(), format!("a{v}b"));
        assert_eq!(h.point(), 1 + v.len());
        // Not in a read-only buffer.
        let h = Harness::new().keys("C-h e C-x o C-u M-x v e r s i o n RET");
        assert_eq!(
            h.message().as_deref(),
            Some("Buffer is read-only: #<buffer *Messages*>")
        );
    }
}
