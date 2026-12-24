//! Language support diagnostics. Use a disposable editor with the normal
//! setting and project lookup rules. Visiting a buffer would also start
//! eglot and ask trust questions, neither of which belongs in --health.

use std::fs;
use std::io;
use std::path::Path;

use noel_syntax::{Detected, LANGUAGES, Lang};

use crate::buffer::Mode;
use crate::editor::Editor;
use crate::format::FormatOnSave;
use crate::lsp;
use crate::project;
use crate::settings::{SettingId, Source, s};

/// Report the selected mode of a file, or all languages in the current
/// directory. Configuration problems are returned separately for stderr.
pub fn report(mut ed: Editor, file: Option<&Path>) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut warnings = Vec::new();
    let config = ed.options.paths.config_file.clone();
    let user = if ed.options.no_config {
        "skipped (-Q)".to_string()
    } else if let Some(path) = &config {
        warnings.extend(super::load_user_config(&mut ed));
        let status = if path.exists() { "" } else { " (absent)" };
        format!("{}{status}", path.display())
    } else {
        "no config directory".to_string()
    };
    out.push_str(&format!("User config: {user}\n"));
    let queries = config
        .filter(|_| !ed.options.no_config)
        .and_then(|p| p.parent().map(|dir| dir.join("queries")));

    let mut dir = ed.options.cwd.clone();
    let selected = if let Some(path) = file {
        let mut path = crate::completion::normalize(&dir.join(path));
        if ed.get::<s::FindFileVisitTruename>() {
            path = crate::files::truename(&path);
        }
        out.push_str(&format!("File: {}\n", path.display()));
        let mode = match detect(&path) {
            Ok(mode) => mode,
            Err(e) => {
                warnings.push(format!("{}: {e}", path.display()));
                return (out, warnings);
            }
        };
        if let Some(parent) = path.parent() {
            dir = parent.to_path_buf();
        }
        Some(mode)
    } else {
        None
    };
    let b = ed.current;
    ed.buf_mut(b).default_directory = dir.clone();
    warnings.extend(project::load_directory(&mut ed, b, &dir));
    if let Some(p) = ed
        .buf(b)
        .local
        .project_path
        .as_ref()
        .and_then(|path| ed.projects.get(path))
    {
        let trust = match p.trusted {
            Some(true) => "trusted",
            Some(false) => "denied",
            None => "undecided",
        };
        out.push_str(&format!(
            "Project config: {} (trust: {trust})\n",
            p.path.display()
        ));
        if p.trusted != Some(true) {
            out.push_str("Project commands are inactive until trusted.\n");
        }
    } else {
        out.push_str("Project config: none\n");
    }
    let root = lsp::project_root(&ed, b);
    out.push_str(&format!("Server root: {}\n", root.display()));
    if selected == Some(Mode::Text) {
        out.push_str("Mode: text-mode\nGrammar: none\nQuery overrides: none\nServer: none\nFormatter: none\n");
        return (out, warnings);
    }
    if selected.is_none() {
        out.push_str(&format!("Languages: {}\n", LANGUAGES.len()));
    }
    for info in LANGUAGES {
        let mode = Mode::Lang(info.lang);
        if selected.is_some_and(|only| only != mode) {
            continue;
        }
        ed.buf_mut(b).mode = mode;
        project::apply(&mut ed, b);
        let grammar = info.lang.grammar();
        out.push_str(&format!(
            "\nMode: {}\nGrammar: {} (tree-sitter ABI {})\n",
            mode.command(),
            grammar.name().unwrap_or(info.name),
            grammar.abi_version()
        ));
        let (paths, problems) = queries
            .as_ref()
            .map(|dir| noel_syntax::queries::check_overrides(info.lang, dir))
            .unwrap_or_default();
        warnings.extend(problems);
        if paths.is_empty() {
            out.push_str("Query overrides: none (built-in)\n");
        } else {
            for path in paths {
                out.push_str(&format!("Query override: {}\n", path.display()));
            }
        }
        let (server, source) = server(&ed, info.lang, &root);
        let ensure = ed.get_in::<s::EglotEnsure>(b);
        out.push_str(&format!(
            "Server: {server} ({source}, eglot-ensure = {ensure})\n"
        ));
        let (formatter, source) = formatter(&ed, info.name, &dir);
        out.push_str(&format!("Formatter: {formatter} ({source})\n"));
    }
    (out, warnings)
}

fn detect(path: &Path) -> io::Result<Mode> {
    let text = match fs::metadata(path) {
        Ok(meta) if meta.is_file() => noel_text::decode_owned(fs::read(path)?).text,
        Ok(_) => return Err(io::Error::other("expected a regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    Ok(match noel_syntax::detect(path, &text) {
        Detected::Lang(lang) => Mode::Lang(lang),
        Detected::Text => Mode::Text,
    })
}

fn executable(program: &str, dir: &Path) -> String {
    let path = if program.contains('/') {
        dir.join(program).to_string_lossy().into_owned()
    } else {
        program.to_string()
    };
    match lsp::programs::executable_find(&path) {
        Some(p) => crate::completion::normalize(&p).display().to_string(),
        None => format!("{program} (unavailable)"),
    }
}

fn server(ed: &Editor, lang: Lang, root: &Path) -> (String, &'static str) {
    let b = ed.current;
    let Some(contact) = lsp::contact_for(ed, b, lang) else {
        return ("none".into(), "built-in");
    };
    let (_, source) = ed.settings.lookup(
        SettingId::EglotServerProgram,
        Some(&ed.buf(b).local),
        Some(lang.info().name),
    );
    let source = match source {
        Source::UserConfig => "user settings",
        Source::UserConfigLanguage(_) => "user language",
        Source::ProjectConfig(_) => "project",
        _ => "built-in",
    };
    let paths: Vec<_> = contact
        .programs
        .iter()
        .filter_map(|argv| argv.first())
        .map(|program| executable(program, root))
        .collect();
    (paths.join(", "), source)
}

fn formatter(ed: &Editor, lang: &str, dir: &Path) -> (String, &'static str) {
    let project = ed
        .cur()
        .local
        .project_path
        .as_ref()
        .and_then(|path| ed.projects.get(path))
        .and_then(|p| {
            p.format_on_save
                .get(lang)
                .filter(|f| **f == FormatOnSave::Off || p.trusted == Some(true))
        });
    let (formatter, source) = if let Some(f) = project {
        (f, "project")
    } else if let Some(f) = ed.settings.user_format_on_save.get(lang) {
        (f, "user language")
    } else {
        return ("off".into(), "built-in");
    };
    let name = match formatter {
        FormatOnSave::Off => "off".to_string(),
        FormatOnSave::Eglot => "eglot (server above)".to_string(),
        FormatOnSave::Command { argv, .. } => executable(&argv[0], dir),
    };
    (name, source)
}
