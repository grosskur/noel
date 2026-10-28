//! Help commands, built from the command and setting registries.

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandId, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::key::describe_keys;
use crate::minibuffer::{HistKind, Require};
use crate::settings::{SettingId, Source};
use crate::window::QuitRestore;

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "emacs-version",
            emacs_version,
            n,
            "&optional HERE",
            "Show the version of gmacs that is running.\nWith a prefix argument, insert it at point instead."
        ),
        cmd!(
            "version",
            emacs_version,
            n,
            "&optional HERE",
            "Show the version of gmacs that is running.\nWith a prefix argument, insert it at point instead."
        ),
        cmd!(
            "gmacs-reload-queries",
            gmacs_reload_queries,
            n,
            "",
            "Compile the highlight queries again, reading the ones in\n~/.config/gmacs/queries afresh. Problems are listed in *Warnings*."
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
    Command { id: CommandId, header: String },
    /// A setting, with its value in a buffer.
    Variable { id: SettingId, buffer: BufferId },
    /// A buffer's key bindings.
    Bindings { buffer: BufferId },
    /// A buffer's major mode.
    Mode { buffer: BufferId },
    /// `help-for-help`'s list.
    HelpCommands,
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
        HelpItem::Command { id, header } => command_help(ed, *id, header),
        HelpItem::Variable { id, buffer } => variable_help(ed, *id, live(*buffer)),
        HelpItem::Bindings { buffer } => bindings_help(ed, live(*buffer)),
        HelpItem::Mode { buffer } => mode_help(ed, live(*buffer)),
        HelpItem::HelpCommands => HELP_COMMANDS.to_string(),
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
    ed.buf_mut(hb).help = None;
    ed.buf_mut(hb).set_contents(text);
    ed.buf_mut(hb).text.set_modified(false);
    ed.buf_mut(hb).text.set_read_only(true);
    let (w, _created) = crate::commands::windows::display_buffer(ed, hb);
    ed.set_window_start(w, 0);
    ed.set_window_point(w, 0);
    let msg = match ed.win(w).quit_restore {
        Some(QuitRestore::Delete) => "Type q in help window to delete it",
        _ => "Type q in help window to restore its previous buffer",
    };
    ed.message(msg);
    hb
}

/// The keys bound to a command in the global map, for "It is bound to".
fn bindings_of(ed: &Editor, id: CommandId) -> Vec<String> {
    ed.keymaps
        .where_is(ed.global_map, id)
        .iter()
        .map(|k| describe_keys(k))
        .collect()
}

fn command_help(ed: &Editor, id: CommandId, header: &str) -> String {
    let spec = ed.commands.get(id);
    let mut s = fill(header, 70);
    s.push_str("\n\n");
    let keys = bindings_of(ed, id);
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
    let mut rest = doc;
    while let Some(i) = rest.find("\\[") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let Some(j) = after.find(']') else {
            out.push_str(&rest[i..]);
            return out;
        };
        let name = &after[..j];
        let keys = ed
            .commands
            .lookup(name)
            .map(|id| bindings_of(ed, id))
            .unwrap_or_default();
        match keys.first() {
            Some(k) => out.push_str(k),
            None => out.push_str(&format!("M-x {name}")),
        }
        rest = &after[j + 1..];
    }
    out.push_str(rest);
    out.replace('`', "‘").replace("'", "’").replace("‘‘", "``")
}

fn describe_command_at_keys(
    ed: &Editor,
    keys: &[crate::key::Key],
    cmd: Option<CommandId>,
) -> Result<(String, CommandId), String> {
    let desc = describe_keys(keys);
    match cmd {
        None => Err(format!("{desc} is undefined")),
        Some(id) => {
            let name = ed.commands.get(id).name;
            Ok((
                format!(
                    "{desc} runs the command {name} (found in global-map), which is an interactive command in ‘gmacs’."
                ),
                id,
            ))
        }
    }
}

pub fn describe_key(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (keys, cmd) = ed
        .read_key_sequence_with_prompt("Describe the following key, mouse click, or menu item: ")?;
    match describe_command_at_keys(ed, &keys, cmd) {
        Err(m) => {
            ed.message(m);
            Ok(())
        }
        Ok((header, id)) => {
            show_help_item(ed, HelpItem::Command { id, header });
            Ok(())
        }
    }
}

pub fn describe_key_briefly(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (keys, cmd) = ed.read_key_sequence_with_prompt(
        "Describe the following key, mouse click, or menu item briefly: ",
    )?;
    let desc = describe_keys(&keys);
    match cmd {
        None => ed.message(format!("{desc} is undefined")),
        Some(id) => {
            let name = ed.commands.get(id).name;
            ed.message(format!("{desc} runs the command {name}"));
        }
    }
    Ok(())
}

fn read_command_name(ed: &mut Editor, prompt: &str) -> Result<CommandId, CmdError> {
    let names = ed.commands.names();
    let p = format!("{prompt}: ");
    let name = ed.completing_read(&p, names, Require::Yes, "", HistKind::Function, Vec::new())?;
    ed.commands
        .lookup(&name)
        .ok_or_else(|| CmdError::user(format!("No such command: {name}")))
}

pub fn describe_function(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let id = read_command_name(ed, "Describe function")?;
    describe_command(ed, id);
    Ok(())
}

/// Shows a command's documentation in `*Help*`, as `describe-function`
/// does.
pub(crate) fn describe_command(ed: &mut Editor, id: CommandId) {
    let name = ed.commands.get(id).name;
    let header = format!("{name} is an interactive command in ‘gmacs’.");
    show_help_item(ed, HelpItem::Command { id, header });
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
        HistKind::Variable,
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
    let mut s = format!("{name} is a variable defined in ‘gmacs’.\n\n");
    let where_ = match &src {
        Source::Runtime if spec.scope == crate::settings::Scope::PerBuffer => {
            format!("Its value in buffer ‘{}’ is {v}", ed.buf(b).name)
        }
        _ => format!("Its value is {v}"),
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
        s.push_str(&format!("\nOriginal value was {default}\n"));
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
    if let Some(m) = crate::keymaps::mode_map(ed, mode) {
        sections.push((format!("{} Mode Bindings", mode.name()), m));
    }
    sections.push(("Global Bindings".to_string(), ed.global_map));
    for (title, map) in sections {
        s.push_str(&format!("{title}:\n\n"));
        for (keys, id) in ed.keymaps.bindings(map) {
            let k = describe_keys(&keys);
            let name = ed.commands.get(id).name;
            if name == "self-insert-command" {
                continue;
            }
            s.push_str(&format!("{k:<16}{name}\n"));
        }
        s.push('\n');
    }
    s
}

pub fn where_is(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let id = read_command_name(ed, "Where is command")?;
    let name = ed.commands.get(id).name;
    let keys = bindings_of(ed, id);
    if keys.is_empty() {
        ed.message(format!("{name} is not on any key"));
    } else {
        ed.message(format!("{name} is on {}", keys.join(", ")));
    }
    Ok(())
}

/// `M-x gmacs-reload-queries`: compiles the highlight queries again,
/// reading the override directory afresh (design §15.2).
pub fn gmacs_reload_queries(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let errors = gmacs_syntax::reload_queries();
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
        "The major mode is {} mode, defined in ‘gmacs’:\n\n",
        mode.name()
    );
    s.push_str(match mode {
        crate::buffer::Mode::Text => "Major mode for editing text written for humans to read.\nTAB indents like the previous nonblank line (`indent-relative').\n",
        crate::buffer::Mode::Help => "Major mode for viewing help text.\nq leaves the help window; SPC and DEL scroll.\n",
        crate::buffer::Mode::BufferMenu => "Major mode for the buffer menu.\nd marks a buffer for killing, s for saving, u unmarks, and x does it.\nRET shows the buffer on the line.\n",
        crate::buffer::Mode::Completions => "Major mode for the list of completions.\nRET chooses the completion at point.\n",
        crate::buffer::Mode::Messages => "Major mode for the log of echo-area messages.\n",
        _ => "Major mode with no special features.\n",
    });
    s.push_str(&format!("\nIn this mode, ‘{}’ runs.\n", mode.command()));
    strip_command_keys(ed, &s)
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
// gmacs-reload-queries is gmacs's own; the oracle can't cover it. The
// override directory is global, so this test only overrides Diff, which
// no other test highlights.
/// The version of gmacs, as `emacs-version` gives Emacs's: `gmacs 0.1.0
/// (x86_64-unknown-linux-gnu, commit 12d47a9) of 2026-10-26`, the date
/// being the commit's. A build outside a git checkout has neither.
pub fn version_string() -> String {
    let mut s = format!(
        "gmacs {} ({}",
        env!("CARGO_PKG_VERSION"),
        env!("GMACS_TARGET")
    );
    let commit = env!("GMACS_COMMIT");
    if !commit.is_empty() {
        s.push_str(&format!(", commit {commit}"));
    }
    s.push(')');
    let date = env!("GMACS_COMMIT_DATE");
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

    // gmacs's help text isn't Emacs's, so the batch oracle only sees that
    // `g` asks and says nothing (help-revert*); these check the text.
    #[test]
    fn g_makes_the_help_again_where_point_was() {
        let mut h = Harness::new().file("t.txt", "abc\n");
        h.type_keys("C-h v fill-column RET C-u 40 C-x f C-x o");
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
            h.type_keys(&format!("C-x o {keys} C-x o"));
            let text = h.text();
            h.type_keys("C-x x g");
            assert_eq!(h.text(), text, "{keys}");
            assert_eq!(h.message(), None, "{keys}");
        }
    }

    // `version` describes gmacs, not Emacs, so the oracle can't compare
    // its text; these check Emacs's behavior around it.
    #[test]
    fn version_shows_or_inserts_the_version() {
        let v = super::version_string();
        assert!(v.starts_with(&format!("gmacs {} (", env!("CARGO_PKG_VERSION"))));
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

    #[test]
    fn reload_queries_reports_problems() {
        let mut h = Harness::new();
        let dir = h.dir.path().join("queries");
        std::fs::create_dir_all(dir.join("diff")).unwrap();
        std::fs::write(dir.join("diff/highlights.scm"), "(no_such_node) @keyword\n").unwrap();
        gmacs_syntax::set_query_dir(Some(dir.clone()));
        h.type_keys("M-x g m a c s - r e l o a d - q u e r i e s RET");
        assert_eq!(
            h.message().as_deref(),
            Some("Reloaded the highlight queries, with 1 problem")
        );
        assert!(h.ed.buffers.values().any(|b| b.name == "*Warnings*"));
        std::fs::write(dir.join("diff/highlights.scm"), "(comment) @comment\n").unwrap();
        h.type_keys("M-x g m a c s - r e l o a d - q u e r i e s RET");
        assert_eq!(
            h.message().as_deref(),
            Some("Reloaded the highlight queries")
        );
        gmacs_syntax::set_query_dir(None);
        gmacs_syntax::reload_queries();
    }
}
