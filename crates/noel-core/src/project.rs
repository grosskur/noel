//! Project config (design §20): the nearest `.noel.toml` going up from a
//! visited file's directory, read when the file is visited.
//!
//! It may have `[settings]`, `[language.NAME]` settings for buffers in
//! that language, and `[language.NAME.format-on-save]` formatters, as the
//! user config has them. Its per-buffer settings come right after values
//! set at runtime (`LocalSettings::project`, design §9.3); global
//! settings and the user config's other sections are warned about in
//! `*Warnings*` and ignored.
//!
//! Settings that run programs, `compile-command` and formatters, count
//! only once the file is trusted. `Trust /path/.noel.toml? (y or n)` is
//! asked when one would first be used, never when visiting, and the
//! answer is kept in the trust store, `$XDG_STATE_HOME/noel/trust/`,
//! like Emacs's record of safe local variables. The store keeps the text
//! the answer was about, so a file that changes is asked about again;
//! either answer is remembered until then (delete the file's entry in
//! the store to be asked again). Until trusted, those settings are left
//! out, and the user config's or the built-in ones apply. Turning a
//! formatter off runs nothing, so it needs no trust.
//!
//! [`compile_command`] is how `M-x compile` gets its command.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::buffer::BufferId;
use crate::command::CmdError;
use crate::config::{language_table, setting_from};
use crate::editor::Editor;
use crate::format::FormatOnSave;
use crate::settings::{Scope, SettingId, Value, s};

/// The project config's file name.
pub const FILE_NAME: &str = ".noel.toml";

/// A project config as read.
#[derive(Clone, Debug, Default)]
pub struct Project {
    pub path: PathBuf,
    /// The text read, which trusting the file is about.
    pub text: String,
    /// `[settings]`.
    pub settings: HashMap<SettingId, Value>,
    /// `[language.NAME]` settings, by language name.
    pub languages: HashMap<String, HashMap<SettingId, Value>>,
    /// `[language.NAME.format-on-save]`, by language name.
    pub format_on_save: HashMap<String, FormatOnSave>,
    /// `[eglot-workspace-configuration]`, which can make a language server
    /// run programs, so it counts only once the file is trusted (design
    /// §27.10).
    pub workspace_configuration: Option<serde_json::Value>,
    /// Whether the file is trusted, once that is known: from the trust
    /// store, or asked this session.
    pub trusted: Option<bool>,
}

/// Settings whose values run programs, which need the file trusted.
fn runs_programs(id: SettingId) -> bool {
    matches!(
        id,
        SettingId::CompileCommand | SettingId::EglotServerProgram
    )
}

impl Project {
    /// The settings for a buffer in language `lang`: `[settings]`, with
    /// `[language.NAME]` over them.
    fn settings_for(&self, lang: Option<&str>) -> HashMap<SettingId, Value> {
        let mut m = self.settings.clone();
        if let Some(l) = lang.and_then(|l| self.languages.get(l)) {
            m.extend(l.iter().map(|(id, v)| (*id, v.clone())));
        }
        m
    }
}

/// The nearest project file at or above `dir`.
pub fn find(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .map(|d| d.join(FILE_NAME))
        .find(|p| p.is_file())
}

/// Reads a project file's text, returning the project and its warnings.
pub fn parse(path: &Path, text: &str) -> (Project, Vec<String>) {
    let mut p = Project {
        path: path.to_path_buf(),
        text: text.to_string(),
        ..Project::default()
    };
    let mut warnings = Vec::new();
    let file = path.display().to_string();
    let doc: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => {
            warnings.push(format!("{file}: {e}"));
            return (p, warnings);
        }
    };
    let per_buffer = |id: SettingId, k: &str, ctx: &str, w: &mut Vec<String>| {
        let ok = id.spec().scope == Scope::PerBuffer;
        if !ok {
            w.push(format!(
                "{ctx}: ‘{k}’ is a global setting, which only the user config sets"
            ));
        }
        ok
    };
    for (section, v) in &doc {
        if section == "eglot-workspace-configuration" {
            match v.as_table() {
                Some(t) => p.workspace_configuration = serde_json::to_value(t).ok(),
                None => warnings.push(format!("{file}: [{section}] must be a table")),
            }
            continue;
        }
        let t = match (section.as_str(), v.as_table()) {
            ("settings" | "language", Some(t)) => t,
            ("settings" | "language", None) => {
                warnings.push(format!("{file}: [{section}] must be a table"));
                continue;
            }
            ("aliases" | "keys" | "faces", _) => {
                warnings.push(format!(
                    "{file}: [{section}] is only read from the user config"
                ));
                continue;
            }
            _ => {
                warnings.push(format!("{file}: unknown section [{section}]"));
                continue;
            }
        };
        if section == "settings" {
            let ctx = format!("{file}: [settings]");
            for (k, v) in t {
                if let Some((id, val)) = setting_from(k, v, &mut warnings, &ctx)
                    && per_buffer(id, k, &ctx, &mut warnings)
                {
                    p.settings.insert(id, val);
                }
            }
            continue;
        }
        for (lang, lt) in t {
            let Some(lt) = lt.as_table() else {
                warnings.push(format!("{file}: [language.{lang}] must be a table"));
                continue;
            };
            let prefix = format!("{file}: ");
            let (map, format) = language_table(lang, lt, &prefix, &mut warnings);
            if noel_syntax::Lang::from_name(lang).is_none() {
                continue;
            }
            p.languages.insert(lang.clone(), map);
            if let Some(f) = format {
                p.format_on_save.insert(lang.clone(), f);
            }
        }
    }
    (p, warnings)
}

/// Finds and reads the project config of newly visited buffer `b`, and
/// gives `b` its settings. A file read for the first time, or changed
/// since it was last read, has its problems shown in `*Warnings*`, and
/// every buffer of that project takes its new settings.
pub fn visit(ed: &mut Editor, b: BufferId) {
    let Some(dir) = ed
        .buf(b)
        .file
        .as_ref()
        .and_then(|f| f.path.parent())
        .map(Path::to_path_buf)
    else {
        return;
    };
    let warnings = load_directory(ed, b, &dir);
    crate::config::show_warnings(ed, &warnings);
}

/// Read the nearest project file and its stored trust decision, without
/// prompting. Both file visits and --health use these same settings.
pub(crate) fn load_directory(ed: &mut Editor, b: BufferId, dir: &Path) -> Vec<String> {
    let Some(path) = find(dir) else {
        return Vec::new();
    };
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => return vec![format!("{}: {e}", path.display())],
    };
    ed.buf_mut(b).local.project_path = Some(path.clone());
    if ed.projects.get(&path).is_some_and(|p| p.text == text) {
        apply(ed, b);
        return Vec::new();
    }
    let (mut project, warnings) = parse(&path, &text);
    project.trusted = stored_answer(ed, &path, &text);
    ed.projects.insert(path.clone(), project);
    apply_all(ed, &path);
    warnings
}

/// Gives `b` its project's settings, those that run programs only if
/// the project is trusted.
pub(crate) fn apply(ed: &mut Editor, b: BufferId) {
    let Some(p) = ed
        .buf(b)
        .local
        .project_path
        .as_ref()
        .and_then(|path| ed.projects.get(path))
    else {
        return;
    };
    let lang = ed.buf(b).mode.lang().map(|l| l.info().name);
    let trusted = p.trusted == Some(true);
    let mut settings = p.settings_for(lang);
    settings.retain(|id, _| trusted || !runs_programs(*id));
    ed.buf_mut(b).local.project = settings;
    ed.needs_redisplay = true;
}

/// Applies the project at `path` to every buffer of it.
fn apply_all(ed: &mut Editor, path: &Path) {
    let bufs: Vec<BufferId> = ed
        .buffer_list
        .iter()
        .copied()
        .filter(|&b| ed.buf(b).local.project_path.as_deref() == Some(path))
        .collect();
    for b in bufs {
        apply(ed, b);
    }
}

/// Whether the project file at `path` is trusted, asking
/// `Trust PATH? (y or n)` if that isn't known yet and remembering the
/// answer. `C-g` quits.
pub fn trusted(ed: &mut Editor, path: &Path) -> Result<bool, CmdError> {
    let Some(p) = ed.projects.get(path) else {
        return Ok(false);
    };
    if let Some(t) = p.trusted {
        return Ok(t);
    }
    let text = p.text.clone();
    let yes = ed.y_or_n_p(&format!("Trust {}?", path.display()))?;
    match ed.projects.get_mut(path) {
        Some(p) if p.text == text => p.trusted = Some(yes),
        // Visiting a file while the question was open read a newer
        // version, which this answer isn't about.
        _ => return Ok(false),
    }
    store_answer(ed, path, &text, yes);
    if yes {
        apply_all(ed, path);
    }
    Ok(yes)
}

/// Buffer `b`'s `compile-command`, as `M-x compile` should run it: one
/// set at runtime, else its project config's once the project file is
/// trusted (asking first, the first time), else the user config's or the
/// default. `C-g` at the question quits. After this, `ed.get_in` gives
/// the same value until the buffer's settings change.
pub fn compile_command(ed: &mut Editor, b: BufferId) -> Result<String, CmdError> {
    ensure_trusted_for(ed, b, SettingId::CompileCommand)?;
    Ok(ed.get_in::<s::CompileCommand>(b))
}

/// The `[eglot-workspace-configuration]` of the project file at or above
/// `root`, if it has one and is trusted (asking first, the first time).
pub fn workspace_configuration(ed: &mut Editor, root: &Path) -> Option<serde_json::Value> {
    let path = find(root)?;
    if !ed.projects.contains_key(&path) {
        let text = fs::read_to_string(&path).ok()?;
        let (mut project, warnings) = parse(&path, &text);
        project.trusted = stored_answer(ed, &path, &text);
        ed.projects.insert(path.clone(), project);
        crate::config::show_warnings(ed, &warnings);
    }
    let config = ed.projects.get(&path)?.workspace_configuration.clone()?;
    trusted(ed, &path).ok()?.then_some(config)
}

/// If `b`'s project sets `id`, a setting that runs programs, and isn't
/// known to be trusted yet, asks whether to trust it.
pub fn ensure_trusted_for(ed: &mut Editor, b: BufferId, id: SettingId) -> Result<(), CmdError> {
    let buf = ed.buf(b);
    if buf.local.runtime.contains_key(&id) {
        return Ok(());
    }
    let Some(path) = buf.local.project_path.clone() else {
        return Ok(());
    };
    let Some(p) = ed.projects.get(&path) else {
        return Ok(());
    };
    let lang = buf.mode.lang().map(|l| l.info().name);
    let sets = p.settings.contains_key(&id)
        || lang
            .and_then(|l| p.languages.get(l))
            .is_some_and(|m| m.contains_key(&id));
    if sets && p.trusted.is_none() {
        trusted(ed, &path)?;
    }
    Ok(())
}

/// The project config's `format-on-save` for `b`'s language, if it has
/// one that counts: turning the formatter off, or a command once the
/// project file is trusted (asking first, the first time).
pub fn format_on_save(ed: &mut Editor, b: BufferId) -> Result<Option<FormatOnSave>, CmdError> {
    let buf = ed.buf(b);
    let (Some(path), Some(lang)) = (buf.local.project_path.clone(), buf.mode.lang()) else {
        return Ok(None);
    };
    let Some(f) = ed
        .projects
        .get(&path)
        .and_then(|p| p.format_on_save.get(lang.info().name))
        .cloned()
    else {
        return Ok(None);
    };
    match f {
        FormatOnSave::Off => Ok(Some(f)),
        FormatOnSave::Command { .. } | FormatOnSave::Eglot if trusted(ed, &path)? => Ok(Some(f)),
        FormatOnSave::Command { .. } | FormatOnSave::Eglot => Ok(None),
    }
}

// ----------------------------------------------------------------
// The trust store: one file per project file, named as auto-save files
// are, holding `yes` or `no` on its first line and then the text the
// answer was about.

fn store_file(ed: &Editor, path: &Path) -> Option<PathBuf> {
    let dir = ed.options.paths.state_dir.as_ref()?.join("trust");
    Some(dir.join(crate::files::mangle_path(path)))
}

/// The stored answer about `path` with contents `text`, if there is one.
fn stored_answer(ed: &Editor, path: &Path, text: &str) -> Option<bool> {
    let stored = fs::read_to_string(store_file(ed, path)?).ok()?;
    let (answer, about) = stored.split_once('\n')?;
    if about != text {
        return None;
    }
    match answer {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

fn store_answer(ed: &mut Editor, path: &Path, text: &str, yes: bool) {
    let Some(file) = store_file(ed, path) else {
        return;
    };
    let answer = if yes { "yes" } else { "no" };
    let written = file
        .parent()
        .map_or(Ok(()), crate::files::create_private_dir)
        .and_then(|()| fs::write(&file, format!("{answer}\n{text}")));
    if let Err(e) = written {
        ed.message(format!(
            "Can't remember the answer in {}: {e}",
            file.display()
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_warns() {
        let (p, w) = parse(
            Path::new("/p/.noel.toml"),
            r#"
[settings]
fill-column = 70
compile-command = "go build ./..."
scroll-margin = 3
no-such-setting = 1

[language.go]
tab-width = 8
format-on-save = { command = ["gofmt"] }

[language.sql]
format-on-save = false

[language.cobol]
tab-width = 8

[keys.global]
"C-c c" = "compile"
"#,
        );
        assert_eq!(
            p.settings.get(&SettingId::FillColumn),
            Some(&Value::Int(70))
        );
        assert!(p.settings.contains_key(&SettingId::CompileCommand));
        assert!(!p.settings.contains_key(&SettingId::ScrollMargin));
        assert_eq!(
            p.languages["go"].get(&SettingId::TabWidth),
            Some(&Value::Int(8))
        );
        assert_eq!(
            p.format_on_save["go"],
            FormatOnSave::Command {
                argv: vec!["gofmt".into()],
                quiet: false,
            }
        );
        assert_eq!(p.format_on_save["sql"], FormatOnSave::Off);
        assert_eq!(
            w,
            [
                "/p/.noel.toml: [keys] is only read from the user config",
                "/p/.noel.toml: [language.cobol]: unknown language ‘cobol’",
                "/p/.noel.toml: [settings]: unknown setting ‘no-such-setting’",
                "/p/.noel.toml: [settings]: ‘scroll-margin’ is a global setting, which only the user config sets",
            ]
        );
        let (_, w) = parse(Path::new("/p/.noel.toml"), "[settings\n");
        assert_eq!(w.len(), 1);
        assert!(w[0].starts_with("/p/.noel.toml: "), "{w:?}");
    }

    #[test]
    fn finds_the_nearest_file_above() {
        let t = crate::testing::TempDir::new("project");
        let deep = t.path().join("a/b/c");
        fs::create_dir_all(&deep).unwrap();
        assert_eq!(find(&deep), None);
        fs::write(t.path().join(FILE_NAME), "").unwrap();
        assert_eq!(find(&deep), Some(t.path().join(FILE_NAME)));
        fs::write(t.path().join("a/b").join(FILE_NAME), "").unwrap();
        assert_eq!(find(&deep), Some(t.path().join("a/b").join(FILE_NAME)));
        // A directory with the name doesn't count.
        fs::create_dir_all(deep.join(FILE_NAME)).unwrap();
        assert_eq!(find(&deep), Some(t.path().join("a/b").join(FILE_NAME)));
    }
}
