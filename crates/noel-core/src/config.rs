//! The TOML config file (design §20). Problems are collected as warnings,
//! shown in `*Warnings*`; they never stop noel from starting.

use std::collections::HashMap;
use std::path::Path;

use crate::buffer::{BufferKind, Mode};
use crate::color::parse_color;
use crate::editor::Editor;
use crate::face::Face;
use crate::format::FormatOnSave;
use crate::key::parse_keys;
use crate::keymap::{Binding, KeymapId};
use crate::settings::{Scope, SettingId, Value};

pub mod health;

/// Converts a TOML value to a setting value.
fn to_value(v: &toml::Value) -> Option<Value> {
    Some(match v {
        toml::Value::Boolean(b) => Value::Bool(*b),
        toml::Value::Integer(n) => Value::Int(*n),
        toml::Value::String(s) => Value::Str(s.clone()),
        toml::Value::Array(a) => Value::StrList(
            a.iter()
                .map(|x| x.as_str().map(String::from))
                .collect::<Option<Vec<_>>>()?,
        ),
        _ => return None,
    })
}

pub(crate) fn setting_from(
    name: &str,
    v: &toml::Value,
    warnings: &mut Vec<String>,
    ctx: &str,
) -> Option<(SettingId, Value)> {
    let Some(id) = SettingId::from_name(name) else {
        warnings.push(format!("{ctx}: unknown setting ‘{name}’"));
        return None;
    };
    let val = match (id.spec().kind, v) {
        (crate::settings::Kind::Seconds, toml::Value::Float(f)) => {
            Some(Value::Int((f * 1000.0).round() as i64))
        }
        (crate::settings::Kind::Seconds, toml::Value::Integer(n)) => Some(Value::Int(n * 1000)),
        (crate::settings::Kind::Seconds, toml::Value::Boolean(false)) => Some(Value::Int(-1)),
        _ => to_value(v),
    };
    let Some(val) = val else {
        warnings.push(format!(
            "{ctx}: ‘{name}’ must be {}",
            id.spec().kind.describe()
        ));
        return None;
    };
    let val = id.spec().kind.coerce(val);
    if let Err(e) = id.spec().kind.check(&val) {
        warnings.push(format!("{ctx}: ‘{name}’: {e}"));
        return None;
    }
    Some((id, val))
}

fn face_from(name: &str, v: &toml::Value, warnings: &mut Vec<String>) -> Option<Face> {
    let Some(t) = v.as_table() else {
        warnings.push(format!(
            "[faces]: ‘{name}’ must be a table such as {{ fg = \"red\" }}"
        ));
        return None;
    };
    let mut f = Face::default();
    for (k, v) in t {
        let color = |v: &toml::Value| -> Option<(u8, u8, u8)> { v.as_str().and_then(parse_color) };
        match k.as_str() {
            "fg" | "foreground" => match color(v) {
                Some(c) => f.fg = Some(c),
                None => warnings.push(format!("[faces]: ‘{name}’: unknown color {v}")),
            },
            "bg" | "background" => match color(v) {
                Some(c) => f.bg = Some(c),
                None => warnings.push(format!("[faces]: ‘{name}’: unknown color {v}")),
            },
            "bold" => f.bold = v.as_bool(),
            "italic" => f.italic = v.as_bool(),
            "underline" => f.underline = v.as_bool(),
            "inverse" | "inverse-video" => f.inverse = v.as_bool(),
            "strike" | "strike-through" => f.strike = v.as_bool(),
            "dim" => f.dim = v.as_bool(),
            other => warnings.push(format!("[faces]: ‘{name}’: unknown attribute ‘{other}’")),
        }
    }
    Some(f)
}

/// Reads a `[language.NAME]` table: its per-buffer settings and its
/// `format-on-save` formatter. Warnings start with `prefix`.
pub(crate) fn language_table(
    lang: &str,
    t: &toml::Table,
    prefix: &str,
    warnings: &mut Vec<String>,
) -> (HashMap<SettingId, Value>, Option<FormatOnSave>) {
    let ctx = format!("{prefix}[language.{lang}]");
    if noel_syntax::Lang::from_name(lang).is_none() {
        warnings.push(format!("{ctx}: unknown language ‘{lang}’"));
    }
    let mut map = HashMap::new();
    let mut format = None;
    for (k, v) in t {
        if k == "format-on-save" {
            format = crate::format::parse_format_on_save(v, &ctx, warnings);
            continue;
        }
        if let Some((id, val)) = setting_from(k, v, warnings, &ctx) {
            if id.spec().scope == Scope::Global {
                warnings.push(format!("{ctx}: ‘{k}’ is a global setting"));
                continue;
            }
            map.insert(id, val);
        }
    }
    (map, format)
}

/// Existing Emacs maps can be shared by several modes. A mode-specific
/// table gets a separate map immediately above its built-in map, so
/// changing Rust bindings never changes other users of prog-mode-map.
fn config_map(ed: &mut Editor, name: &str) -> Option<KeymapId> {
    if name == "global" {
        return Some(ed.global_map);
    }
    if name.ends_with("-map")
        && let Some(m) = ed.keymaps.by_name(name)
    {
        return Some(m);
    }
    let mode = match name {
        "text" => Mode::Text,
        _ => {
            let command = name.strip_suffix("-map").unwrap_or(name);
            Mode::from_command(command)
                .or_else(|| noel_syntax::Lang::from_name(name).map(Mode::Lang))
                .or_else(|| {
                    [
                        Mode::Fundamental,
                        Mode::MarkdownView,
                        Mode::Special,
                        Mode::Messages,
                        Mode::Help,
                        Mode::BufferMenu,
                        Mode::Completions,
                        Mode::Compilation,
                        Mode::ShellCommand,
                        Mode::ProcessMenu,
                        Mode::Apropos,
                        Mode::Xref,
                        Mode::FlymakeDiagnostics,
                        Mode::Dired,
                        Mode::Occur,
                    ]
                    .into_iter()
                    .find(|mode| mode.command() == command)
                })?
        }
    };
    let command = mode.command();
    Some(
        ed.keymaps
            .by_name(command)
            .unwrap_or_else(|| ed.keymaps.create(command, None)),
    )
}

fn configure_keys(ed: &mut Editor, value: &toml::Value, file: &str, warnings: &mut Vec<String>) {
    let Some(maps) = value.as_table() else {
        warnings.push(format!("{file}: [keys] must be a table"));
        return;
    };
    for (name, contents) in maps {
        let section = format!("[keys.{name}]");
        let Some(map) = config_map(ed, name) else {
            warnings.push(format!("{section}: unknown keymap or mode"));
            continue;
        };
        let Some(bindings) = contents.as_table() else {
            warnings.push(format!("{section} must be a table"));
            continue;
        };
        for (keys, value) in bindings {
            let seq = match parse_keys(keys) {
                Ok(s) if !s.is_empty() => s,
                _ => {
                    warnings.push(format!("{section}: invalid key description ‘{keys}’"));
                    continue;
                }
            };
            let binding = match value {
                toml::Value::Boolean(false) => Binding::Undefined,
                toml::Value::String(command) => match ed.commands.lookup(command) {
                    Some(id) => Binding::Command(id),
                    None => {
                        warnings.push(format!("{section}: ‘{keys}’: unknown command ‘{command}’"));
                        continue;
                    }
                },
                _ => {
                    warnings.push(format!(
                        "{section}: ‘{keys}’ must name a command or be false"
                    ));
                    continue;
                }
            };
            if let Err(reason) =
                ed.keymaps
                    .configure(map, &seq, binding, format!("{section} in {file}"))
            {
                warnings.push(format!("{section}: ‘{keys}’: {reason}"));
            }
        }
    }
}

/// Applies a config file's contents, returning warnings.
pub fn apply_config(ed: &mut Editor, text: &str, path: &Path) -> Vec<String> {
    let mut warnings = Vec::new();
    let file = path.display().to_string();
    let doc: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => {
            warnings.push(format!("{file}: {e}"));
            return warnings;
        }
    };
    // A binding can name an alias regardless of the order of tables.
    let sections = doc
        .iter()
        .filter(|(name, _)| *name == "aliases")
        .chain(doc.iter().filter(|(name, _)| *name != "aliases"));
    for (section, v) in sections {
        match section.as_str() {
            "settings" => {
                let Some(t) = v.as_table() else {
                    warnings.push(format!("{file}: [settings] must be a table"));
                    continue;
                };
                for (k, v) in t {
                    if let Some((id, val)) = setting_from(k, v, &mut warnings, "[settings]") {
                        ed.settings.user.insert(id, val);
                    }
                }
            }
            "aliases" => {
                let Some(t) = v.as_table() else { continue };
                for (alias, target) in t {
                    let Some(name) = target.as_str() else {
                        warnings.push(format!("[aliases]: ‘{alias}’ must name a command"));
                        continue;
                    };
                    match ed.commands.lookup(name) {
                        Some(id) => {
                            ed.commands.aliases.insert(alias.clone(), id);
                        }
                        None => {
                            warnings.push(format!("[aliases]: ‘{alias}’: unknown command ‘{name}’"))
                        }
                    }
                }
            }
            "keys" => configure_keys(ed, v, &file, &mut warnings),
            "language" => {
                let Some(t) = v.as_table() else { continue };
                for (lang, settings) in t {
                    let Some(st) = settings.as_table() else {
                        continue;
                    };
                    let (map, format) = language_table(lang, st, "", &mut warnings);
                    ed.settings.user_language.insert(lang.clone(), map);
                    if let Some(f) = format {
                        ed.settings.user_format_on_save.insert(lang.clone(), f);
                    }
                }
            }
            "disabled-commands" => {
                // `(put 'upcase-region 'disabled nil)`.
                let Some(t) = v.as_table() else { continue };
                for (name, disabled) in t {
                    let Some(disabled) = disabled.as_bool() else {
                        warnings.push(format!(
                            "[disabled-commands]: ‘{name}’ must be true or false"
                        ));
                        continue;
                    };
                    match ed.commands.lookup(name) {
                        Some(id) => {
                            let name = ed.commands.get(id).name;
                            if disabled {
                                ed.disabled_commands.insert(name);
                            } else {
                                ed.disabled_commands.remove(name);
                            }
                        }
                        None => {
                            warnings.push(format!("[disabled-commands]: unknown command ‘{name}’"))
                        }
                    }
                }
            }
            "eglot-initialization-options" => {
                // What `initialize` sends each server program, by its
                // file name (design §27.10).
                match v.as_table() {
                    Some(t) => {
                        ed.lsp.initialization_options = serde_json::to_value(t).unwrap_or_default()
                    }
                    None => warnings.push(format!("{file}: [{section}] must be a table")),
                }
            }
            "eglot-workspace-configuration" => {
                // `eglot-workspace-configuration`, a section per server
                // (design §27.10).
                match v.as_table() {
                    Some(t) => {
                        ed.lsp.workspace_configuration = serde_json::to_value(t).unwrap_or_default()
                    }
                    None => warnings.push(format!("{file}: [{section}] must be a table")),
                }
            }
            "faces" => {
                let Some(t) = v.as_table() else { continue };
                for (name, spec) in t {
                    if let Some(f) = face_from(name, spec, &mut warnings) {
                        std::sync::Arc::make_mut(&mut ed.faces.overrides).insert(name.clone(), f);
                    }
                }
            }
            other => warnings.push(format!("{file}: unknown section [{other}]")),
        }
    }
    warnings
}

/// Loads the user config named in the editor's paths, if it exists.
pub fn load_user_config(ed: &mut Editor) -> Vec<String> {
    let Some(path) = ed.options.paths.config_file.clone() else {
        return Vec::new();
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => apply_config(ed, &text, &path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => vec![format!("{}: {e}", path.display())],
    }
}

/// What the settings are, for `noel --print-settings`, as tab-separated
/// lines an Emacs can check (`just config-diff`): each setting's value
/// outside any buffer, `NAME\tVALUE`; each language's indentation,
/// `LANG:NAME\tVALUE`; whether each command `emacs -Q` disables still is,
/// `disabled:COMMAND\tt` or `nil`; and the config's aliases,
/// `alias:NAME\tCOMMAND`. Values are printed as Emacs prints them.
pub fn settings_report(ed: &Editor) -> String {
    use crate::settings::{SettingId, Value};
    let mut out = String::new();
    for &id in SettingId::ALL {
        out.push_str(&format!(
            "{}\t{}\n",
            id.name(),
            id.show(ed.setting_value(id, None))
        ));
    }
    for l in noel_syntax::LANGUAGES {
        for id in [
            SettingId::TabWidth,
            SettingId::IndentTabsMode,
            SettingId::IndentOffset,
        ] {
            let v: &Value = ed.settings.lookup(id, None, Some(l.name)).0;
            out.push_str(&format!("{}:{}\t{v}\n", l.name, id.name()));
        }
    }
    for name in crate::commands::novice::DISABLED {
        let on = ed.disabled_commands.contains(name);
        out.push_str(&format!(
            "disabled:{name}\t{}\n",
            if on { "t" } else { "nil" }
        ));
    }
    let mut aliases: Vec<_> = ed.commands.aliases.iter().collect();
    aliases.sort();
    for (alias, &id) in aliases {
        out.push_str(&format!("alias:{alias}\t{}\n", ed.commands.get(id).name));
    }
    out
}

/// Shows warnings in `*Warnings*`, as Emacs's `display-warning` does.
pub fn show_warnings(ed: &mut Editor, warnings: &[String]) {
    if warnings.is_empty() {
        return;
    }
    let b = log_warnings(ed, "noel", warnings);
    crate::commands::windows::display_buffer(ed, b);
}

/// Adds warnings of `kind` to `*Warnings*` without showing it, as
/// `display-warning` does for a level below `warning-minimum-level`.
pub fn log_warnings(ed: &mut Editor, kind: &str, warnings: &[String]) -> crate::buffer::BufferId {
    let b = ed.get_buffer_create("*Warnings*", BufferKind::Warnings, Mode::Messages);
    let mut text = ed.buf(b).contents();
    for w in warnings {
        text.push_str(&format!("Warning ({kind}): {w}\n"));
    }
    ed.buf_mut(b).set_contents(&text);
    ed.buf_mut(b).text.set_read_only(true);
    ed.buf_mut(b).text.set_modified(false);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::s;
    use crate::testing::Harness;

    #[test]
    fn applies_and_warns() {
        let mut h = Harness::new();
        let w = apply_config(
            &mut h.ed,
            r#"
[settings]
fill-column = 70
no-such-setting = 1
tab-width = "x"

[aliases]
qrr = "query-replace-regexp"
ff = "find-file"

[keys.global]
"C-c f" = "find-file"
"C-c x" = "no-such-command"

[language.go]
tab-width = 8

[faces]
region = { bg = "dark slate blue" }

[disabled-commands]
upcase-region = false
"#,
            Path::new("config.toml"),
        );
        assert_eq!(h.ed.get::<s::FillColumn>(), 70);
        assert!(h.ed.commands.lookup("ff").is_some());
        assert_eq!(w.len(), 3, "{w:#?}");
        assert!(w.iter().any(|m| m.contains("no-such-setting")));
        assert!(h.ed.commands.lookup("qrr").is_some());
        assert!(w.iter().any(|m| m.contains("no-such-command")));
        assert!(w.iter().any(|m| m.contains("tab-width")));
        assert_eq!(h.ed.faces.face("region").bg, Some((72, 61, 139)));
        assert!(!h.ed.disabled_commands.contains("upcase-region"));
        assert!(h.ed.disabled_commands.contains("downcase-region"));
    }
}
