//! Projects as Emacs's project.el finds them, and `project-find-file`
//! (`C-x p f`). Unrelated to [`crate::project`], noel's `.noel.toml`.
//!
//! A buffer's project is the Git repository containing its directory,
//! found as project.el's VC backend finds it, and its files are those
//! `git ls-files` lists: untracked but not ignored, then tracked, then
//! those of the submodules `.gitmodules` names. Other version control
//! systems aren't recognized. Outside a repository, `C-x p f` asks for a
//! project: one it used earlier in the session, or any directory. A
//! directory outside a repository is a "transient" project, whose files
//! are every file under it except those project.el's `find` command
//! leaves out.

use std::fs;
use std::path::{Path, PathBuf};

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::buffers;
use crate::commands::shell::file_relative_name;
use crate::completion::{Table, common_prefix, expand_file_name_literally, normalize};
use crate::editor::Editor;
use crate::files;
use crate::minibuffer::{Completer, HistKind, ReadOpts, Require};
use crate::process::{Program, exit_code, run_sync_command, sync_error};
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "project-find-regexp",
            project_find_regexp,
            n,
            "REGEXP",
            "Find matches for REGEXP in the current project and list them in *xref*.\nWith a prefix argument, choose a base directory and file name patterns."
        ),
        cmd!(
            "project-find-dir",
            project_find_dir,
            n,
            "",
            "Start Dired in a directory of the current project."
        ),
        cmd!(
            "project-dired",
            project_dired,
            n,
            "",
            "Start Dired at the root of the current project."
        ),
        cmd!(
            "project-find-file",
            project_find_file,
            n,
            "&optional INCLUDE-ALL",
            "Visit a file in the current project, completing its name.\nM-n offers the visited file's name and the file name at point, then\nevery candidate. With a prefix argument, offer every file under the\nproject's root except in version control directories, ignored ones too."
        ),
        cmd!(
            "project-compile",
            project_compile,
            n,
            "",
            "Run `compile' in the project's root."
        ),
        cmd!(
            "project-shell-command",
            project_shell_command,
            n,
            "",
            "Run `shell-command' in the project's root."
        ),
        cmd!(
            "project-async-shell-command",
            project_async_shell_command,
            n,
            "",
            "Run `async-shell-command' in the project's root."
        ),
        cmd!(
            "project-switch-project",
            project_switch_project,
            n,
            "DIR",
            "\"Switch\" to another project by running a command in it.\nThe commands are offered as a menu: f to find a file, d a directory, g a regexp, o any\ncommand in the project's root."
        ),
        cmd!(
            "project-any-command",
            project_any_command,
            n,
            "",
            "Run the next command in the current project."
        ),
        cmd!(
            "project-execute-extended-command",
            project_execute_extended_command,
            n,
            "",
            "Execute an extended command in project root."
        ),
        cmd!(
            "project-query-replace-regexp",
            project_query_replace_regexp,
            n,
            "FROM TO",
            "Query-replace REGEXP in all the files of the project.\nStops when a match is found and asks whether to replace it, as\n\\[query-replace-regexp] does; Y replaces the rest of the matches in all the\nfiles, and N goes on to the next file. After quitting, \\[fileloop-continue]\ngoes on."
        ),
        cmd!(
            "project-switch-to-buffer",
            project_switch_to_buffer,
            n,
            "BUFFER-OR-NAME",
            "Switch to a buffer of the current project, completing its name.\nA buffer belongs to the project if its directory is in the project."
        ),
        cmd!(
            "project-kill-buffers",
            project_kill_buffers,
            n,
            "&optional NO-CONFIRM",
            "Kill the current project's buffers, after asking.\nThese are the buffers visiting files, and those of compilation, diff,\nfundamental and special modes other than help, whose directory is in the\nproject."
        ),
    ]
}

/// A project: its root, and whether it is a Git repository or a directory
/// outside one.
struct Project {
    root: PathBuf,
    git: bool,
}

/// `vc-directory-exclusion-list`.
const VC_DIRS: &[&str] = &[
    "SCCS", "RCS", "CVS", "MCVS", ".src", ".svn", ".git", ".hg", ".bzr", "_MTN", "_darcs", "{arch}",
];

/// The `Select project:` choice that asks for a directory instead.
const CHOOSE_DIR: &str = "... (choose a dir)";

/// The arguments of `git` that list a repository's files, as Emacs's
/// vc-git passes them to a git of version `version`: `--sparse` from 2.35
/// and `--deduplicate` from 2.31.
fn ls_files_args(version: &[u32]) -> Vec<&'static str> {
    let mut args = vec!["--no-pager", "ls-files", "-z", "-c", "--exclude-standard"];
    if version >= [2, 35].as_slice() {
        args.push("--sparse");
    }
    args.push("-o");
    if version >= [2, 31].as_slice() {
        args.push("--deduplicate");
    }
    args
}

/// The version of `git`, as `git version` gives its leading numbers, or
/// `[0]` if it doesn't run (`vc-git--program-version`). Asked once.
fn git_version() -> &'static [u32] {
    static VERSION: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| {
        let out = std::process::Command::new("git")
            .arg("version")
            .env("LC_MESSAGES", "C")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
        let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        parse_git_version(&text.unwrap_or_default())
    })
}

/// The numbers of `git version 2.47.3` and the like: those of the first
/// run of digits and dots after `git version `, or `[0]`.
fn parse_git_version(text: &str) -> Vec<u32> {
    let Some(i) = text.find("git version ") else {
        return vec![0];
    };
    let rest = &text[i + "git version ".len()..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(rest.len());
    let nums: Vec<u32> = rest[..end]
        .split('.')
        .map_while(|n| n.parse().ok())
        .collect();
    if nums.is_empty() { vec![0] } else { nums }
}

/// The root of the Git repository containing `dir`: the nearest directory,
/// `dir` or above, with a `.git` in it. A submodule's root is its parent
/// repository's (`project-vc-merge-submodules`).
pub fn git_root(dir: &Path) -> Option<PathBuf> {
    let has_git = |d: &&Path| d.join(".git").symlink_metadata().is_ok();
    let root = dir.ancestors().find(has_git)?;
    if is_submodule(root) {
        return root
            .parent()?
            .ancestors()
            .find(has_git)
            .map(Path::to_path_buf);
    }
    Some(root.to_path_buf())
}

/// Whether the repository at `root` is a submodule: its `.git` is a file
/// pointing into another repository's `.git/modules/`.
fn is_submodule(root: &Path) -> bool {
    let git = root.join(".git");
    if git.is_dir() {
        return false;
    }
    let Ok(text) = fs::read_to_string(&git) else {
        return false;
    };
    // `gitdir: .+/\.git/\(worktrees/.*\)?modules/`, from the start.
    let Some(rest) = text.lines().next().and_then(|l| l.strip_prefix("gitdir: ")) else {
        return false;
    };
    rest.match_indices("/.git/").any(|(i, m)| {
        let after = &rest[i + m.len()..];
        i > 0
            && (after.starts_with("modules/")
                || after
                    .strip_prefix("worktrees/")
                    .is_some_and(|w| w.contains("modules/")))
    })
}

/// The paths of the submodules `dir/.gitmodules` names.
fn submodules(dir: &Path) -> Vec<String> {
    let Ok(text) = fs::read_to_string(dir.join(".gitmodules")) else {
        return Vec::new();
    };
    // `^[ \t]*path *= *\(.+\)`, ignoring case.
    text.lines()
        .filter_map(|l| {
            let l = l.trim_start_matches([' ', '\t']);
            if !l.get(..4)?.eq_ignore_ascii_case("path") {
                return None;
            }
            let path = l[4..].trim_start_matches(' ').strip_prefix('=')?;
            let path = path.trim_start_matches(' ');
            (!path.is_empty()).then(|| path.to_string())
        })
        .collect()
}

/// The files of the Git repository at `dir`, relative to it: those
/// `git ls-files` lists, but for the directories of a sparse index, then
/// each submodule's.
fn git_files(ed: &mut Editor, dir: &Path) -> Result<Vec<String>, CmdError> {
    let version = git_version();
    let args = ls_files_args(version);
    let argv = std::iter::once("git")
        .chain(args.iter().copied())
        .map(str::to_string)
        .collect();
    let mut cmd = Program::Argv(argv).command();
    cmd.env_remove("GIT_DIR").env("LC_MESSAGES", "C");
    // Error output is mixed in, as Emacs reads it.
    let out = run_sync_command(ed, cmd, "git", dir, None, true, None).map_err(sync_error)?;
    let status = out.status.map_or(-1, exit_code);
    if status != 0 {
        return Err(CmdError::user(format!(
            "Failed (status {status}): git {}",
            args.join(" ")
        )));
    }
    let subs = submodules(dir);
    let mut list: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|f| !f.is_empty() && !f.ends_with('/') && !subs.iter().any(|s| s == f))
        .map(str::to_string)
        .collect();
    for sub in &subs {
        if dir.join(sub).is_dir() {
            let prefix = sub.trim_end_matches('/');
            for f in git_files(ed, &dir.join(sub))? {
                list.push(format!("{prefix}/{f}"));
            }
        }
    }
    // A file with a merge conflict is listed once for each side, unless
    // git leaves out the duplicates itself.
    if version < [2, 31].as_slice() {
        list.dedup();
    }
    Ok(list)
}

/// Whether `name` matches the shell pattern `pat`, in which `*` matches
/// any text, slashes too, and `?` any one character, as `find -path`
/// matches.
fn glob_match(pat: &[char], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star = None;
    while n < name.len() {
        if p < pat.len() && (pat[p] == '?' || pat[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pat.len() && pat[p] == '*' {
            star = Some((p, n));
            p += 1;
        } else if let Some((sp, sn)) = star {
            star = Some((sp, sn + 1));
            p = sp + 1;
            n = sn + 1;
        } else {
            return false;
        }
    }
    pat[p..].iter().all(|&c| c == '*')
}

/// Every regular file under `dir`, relative to it and sorted, as
/// project.el's `find -H . ( -path PATTERN -o ... ) -prune -o -type f`
/// lists them: an ignore ending in `/` leaves out everything in a
/// directory of that name, one starting with `*` whatever path ends so,
/// and any other whatever has a name starting with it. Nothing in a
/// directory left out is listed.
pub(super) fn files_in_directory(
    ed: &mut Editor,
    dir: &Path,
    ignores: Vec<String>,
) -> Result<Vec<String>, CmdError> {
    let dir = dir.to_owned();
    crate::worker::run(ed, move |cancel| walk_directory(&dir, &ignores, &cancel))
}

fn walk_directory(
    dir: &Path,
    ignores: &[String],
    cancel: &crate::worker::Cancel,
) -> Result<Vec<String>, CmdError> {
    let patterns: Vec<Vec<char>> = ignores
        .iter()
        .map(|i| {
            let i = if i.ends_with('/') {
                format!("{i}*")
            } else {
                i.clone()
            };
            let p = if i.starts_with('*') {
                i
            } else {
                format!("*/{i}")
            };
            p.chars().collect()
        })
        .collect();
    let mut out = Vec::new();
    let mut stack = vec![String::new()];
    while let Some(rel) = stack.pop() {
        cancel.check()?;
        let Ok(entries) = fs::read_dir(dir.join(&rel)) else {
            continue;
        };
        for e in entries.flatten() {
            cancel.check()?;
            let path = format!("{rel}{}", e.file_name().to_string_lossy());
            let dotted: Vec<char> = format!("./{path}").chars().collect();
            if patterns.iter().any(|p| glob_match(p, &dotted)) {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(format!("{path}/")),
                Ok(t) if t.is_file() => out.push(path),
                _ => {}
            }
        }
    }
    out.sort();
    Ok(out)
}

/// What `files_in_directory` leaves out of a transient project:
/// version control directories, and `grep-find-ignored-files`, the
/// files `completion-ignored-extensions` names and lock files.
fn transient_ignores(ed: &Editor) -> Vec<String> {
    let mut v: Vec<String> = VC_DIRS.iter().map(|d| format!("{d}/")).collect();
    v.push(".#*".to_string());
    for ext in ed.get::<s::CompletionIgnoredExtensions>() {
        if !ext.ends_with('/') {
            v.push(format!("*{ext}"));
        }
    }
    v
}

/// A directory's name as Emacs writes it: abbreviated, ending in `/`.
fn dir_name(ed: &Editor, dir: &Path) -> String {
    let mut s = ed.abbreviate(dir);
    if !s.ends_with('/') {
        s.push('/');
    }
    s
}

/// The project's name in questions (`project-name`): its root's last
/// component.
fn project_name(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}

/// Runs `cmd` with the current buffer's directory set to the project's
/// root, as Emacs's project commands bind `default-directory` around the
/// command they call.
fn in_project_root(
    ed: &mut Editor,
    arg: PrefixArg,
    cmd: fn(&mut Editor, PrefixArg) -> CmdResult,
) -> CmdResult {
    let root = current_project(ed)?.root;
    let b = ed.current;
    let dir = std::mem::replace(&mut ed.buf_mut(b).default_directory, root);
    let result = cmd(ed, arg);
    if ed.buffers.contains_key(b) {
        ed.buf_mut(b).default_directory = dir;
    }
    result
}

pub fn project_compile(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    in_project_root(ed, arg, crate::compile::mode::compile)
}

pub fn project_shell_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    in_project_root(ed, arg, crate::commands::shell::shell_command)
}

pub fn project_async_shell_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    in_project_root(ed, arg, crate::commands::shell::async_shell_command)
}

pub fn project_execute_extended_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    in_project_root(ed, arg, crate::commands::control::execute_extended_command)
}

fn project_find_regexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let default = super::search::symbol_at_point(ed).map(|s| crate::isearch::regexp_quote(&s));
    let pattern = ed.read_string(
        &crate::minibuffer::format_prompt("Find regexp", default.as_deref()),
        default.as_deref(),
        HistKind::Regexp,
    )?;
    if pattern.is_empty() {
        return Err(CmdError::user("Empty search pattern"));
    }
    let re = super::replace::line_regex(ed, &pattern)?;
    let project = current_project(ed)?;
    let mut files = project_files(ed, &project)?;
    if !arg.is_none() {
        let root = project.root;
        let dir = ed.read_file_name(
            "Base directory: ",
            Some(root.clone()),
            Some(root),
            true,
            None,
        )?;
        let default = ed
            .cur()
            .file
            .as_ref()
            .and_then(|f| f.path.extension())
            .map_or_else(|| "*".into(), |ext| format!("*.{}", ext.to_string_lossy()));
        let quoted = crate::compile::mode::prin1_string(&pattern);
        let patterns = ed.read_string(
            &crate::minibuffer::format_prompt(
                &format!("Search for {quoted} in files matching wildcard"),
                Some(&default),
            ),
            Some(&default),
            HistKind::Minibuffer,
        )?;
        let patterns: Vec<Vec<char>> = patterns
            .split_whitespace()
            .flat_map(|pat| match pat {
                "ch" => vec!["*.c", "*.h"],
                "cc" => vec!["*.cc", "*.cpp", "*.cxx", "*.h", "*.hpp"],
                "all" => vec!["*"],
                s => vec![s],
            })
            .map(|p| p.chars().collect())
            .collect();
        files.retain(|path| {
            path.starts_with(&dir)
                && path.file_name().is_some_and(|f| {
                    let f: Vec<_> = f.to_string_lossy().chars().collect();
                    patterns.iter().any(|pat| glob_match(pat, &f))
                })
        });
    }
    search_files(ed, files, &pattern, re)
}

/// Project search and Dired's marked-file search share the byte offsets,
/// cancellation checks and xref presentation of matches.
pub(super) fn search_files(
    ed: &mut Editor,
    files: Vec<PathBuf>,
    pattern: &str,
    re: noel_text::Regex,
) -> CmdResult {
    let items = crate::worker::run(ed, move |cancel| {
        let mut items = Vec::new();
        for path in files {
            cancel.check()?;
            let Ok(file) = crate::files::load_file(&path) else {
                continue;
            };
            if !file.decoded.valid_utf8 || file.decoded.text.contains('\0') {
                continue;
            }
            let text = noel_text::Text::from_str(&file.decoded.text);
            let position = |p| {
                let (line, character) = text.lsp_position(p, noel_text::ColumnUnit::Utf8);
                noel_lsp::types::Position {
                    line: line as u32,
                    character: character as u32,
                }
            };
            // Multiple matches on a single long line share the same text.
            let mut line_text: Option<(usize, std::sync::Arc<str>)> = None;
            for m in super::occur::matches(&text, &re, 0..text.len(), || cancel.check())? {
                let line = text.line_of(m.start());
                let bol = text.line_start(line);
                let eol = text.line_end(line);
                if line_text.as_ref().is_none_or(|(l, _)| *l != line) {
                    line_text = Some((line, text.slice_string(bol..eol).into()));
                }
                items.push(crate::lsp::xref::Item {
                    path: path.clone(),
                    line: line + 1,
                    range: noel_lsp::types::Range {
                        start: position(m.start()),
                        end: position(m.end()),
                    },
                    summary: line_text.as_ref().unwrap().1.clone(),
                    matched: m.start() - bol..m.end().min(eol) - bol,
                });
            }
        }
        Ok(items)
    })?;
    if items.is_empty() {
        return Err(CmdError::user(format!("No matches for: {pattern}")));
    }
    crate::lsp::xref::show_project_matches(ed, items, pattern)
}

/// `project-query-replace-regexp`: `C-M-%` in each of the project's files
/// with a match, in turn.
pub fn project_query_replace_regexp(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (from, to, _) =
        crate::commands::replace::read_args_symbol_default(ed, "Query replace (regexp)")?;
    let pr = current_project(ed)?;
    let files = project_files(ed, &pr)?;
    crate::commands::fileloop::replace(ed, from, to, files)
}

/// `project-switch-commands`, as far as noel has them: each key, command
/// and label of `C-x p p`'s menu. Emacs also offers VC-Dir and Eshell.
const SWITCH_COMMANDS: &[(&str, &str, &str)] = &[
    ("f", "project-find-file", "Find file"),
    ("g", "project-find-regexp", "Find regexp"),
    ("d", "project-find-dir", "Find directory"),
    ("o", "project-any-command", "Other"),
];

/// `project-switch-project`: asks for a project, then runs a command of
/// the menu in it (`project-current-directory-override`), with the prefix
/// argument given before.
pub fn project_switch_project(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let dir = prompt_project_dir(ed)?;
    remember(ed, &dir);
    // `project--menu-prompt`, the keys in `help-key-binding`.
    let mut prompt = String::from("Choose: ");
    let mut faces = Vec::new();
    for (i, (key, _, label)) in SWITCH_COMMANDS.iter().enumerate() {
        if i > 0 {
            prompt.push_str("  ");
        }
        faces.push((prompt.len()..prompt.len() + key.len(), "help-key-binding"));
        prompt.push_str(&format!("{key} {label}"));
    }
    let mut asked = (prompt.clone(), faces.clone());
    let name = loop {
        ed.message_nolog(asked.0.clone());
        ed.echo.message_faces = Some(asked.clone());
        let (keys, _) = ed.read_key_sequence().map_err(|_| CmdError::Quit)?;
        ed.clear_message();
        let desc = crate::key::describe_keys(&keys);
        if let Some(&(_, name, _)) = SWITCH_COMMANDS.iter().find(|(k, _, _)| *k == desc) {
            break name;
        }
        // The global map's `keyboard-quit` and `keyboard-escape-quit` run.
        let maps = [ed.global_map];
        if let crate::keymap::Lookup::Command(c) = ed.keymaps.lookup(&maps, &keys)
            && matches!(
                ed.commands.get(c).name,
                "keyboard-quit" | "keyboard-escape-quit"
            )
        {
            run_command(ed, c, PrefixArg::None)?;
        }
        // Asked again, saying what was wrong.
        let (mut p, mut f) = (prompt.clone(), faces.clone());
        p.push(' ');
        f.push((p.len()..p.len() + "Unrecognized input".len(), "warning"));
        p.push_str("Unrecognized input: ");
        f.push((p.len()..p.len() + desc.len(), "help-key-binding"));
        p.push_str(&desc);
        asked = (p, f);
    };
    let id = ed
        .commands
        .lookup(name)
        .ok_or_else(|| CmdError::user(format!("No such command: {name}")))?;
    in_directory(ed, dir, |ed| run_command(ed, id, arg))
}

/// `project-any-command` (`C-x p o`): runs the next command in the
/// project's root, with the prefix argument given before. An undefined
/// key runs nothing.
pub fn project_any_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let root = current_project(ed)?.root;
    let shown = format!("{}/", dir_name(ed, &root).trim_end_matches('/'));
    let (_, id) = ed.read_key_sequence_with_prompt(&format!("[execute in {shown}]:"))?;
    let Some(id) = id else {
        return Ok(());
    };
    in_directory(ed, root, |ed| run_command(ed, id, arg))
}

/// Runs `f` with the current buffer's directory `dir`.
fn in_directory(
    ed: &mut Editor,
    dir: PathBuf,
    f: impl FnOnce(&mut Editor) -> CmdResult,
) -> CmdResult {
    let b = ed.current;
    let saved = std::mem::replace(&mut ed.buf_mut(b).default_directory, dir);
    let result = f(ed);
    if ed.buffers.contains_key(b) {
        ed.buf_mut(b).default_directory = saved;
    }
    result
}

/// Runs command `id` as the command loop would.
fn run_command(ed: &mut Editor, id: crate::command::CommandId, arg: PrefixArg) -> CmdResult {
    let spec = ed.commands.get(id);
    let (name, run, flags) = (spec.name, spec.run, spec.flags);
    ed.this_command = Some(name);
    ed.call_command(name, run, flags, arg)
}

/// The files of the project rooted at `root`, as `project-files` lists
/// them: Git's if it is a repository's root, else those under it.
pub fn files_of(ed: &mut Editor, root: &Path) -> Result<Vec<PathBuf>, CmdError> {
    let git = git_root(root).as_deref() == Some(root);
    project_files(
        ed,
        &Project {
            root: root.to_path_buf(),
            git,
        },
    )
}

/// The project's files, as `C-x p f` offers them (`project-files`).
fn project_files(ed: &mut Editor, pr: &Project) -> Result<Vec<PathBuf>, CmdError> {
    let files = if pr.git {
        git_files(ed, &pr.root)?
    } else {
        files_in_directory(ed, &pr.root, transient_ignores(ed))?
    };
    Ok(files.iter().map(|f| pr.root.join(f)).collect())
}

/// The buffers whose directory is in the project, in `buffer-list` order
/// (`project-buffers`).
fn project_buffers(ed: &Editor, root: &Path) -> Vec<BufferId> {
    ed.buffer_list
        .iter()
        .copied()
        .filter(|&b| ed.buf(b).default_directory.starts_with(root))
        .collect()
}

pub fn project_switch_to_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let root = current_project(ed)?.root;
    let bufs = project_buffers(ed, &root);
    let cur = ed.current;
    let other = buffers::other_buffer(ed, cur, false);
    let default = bufs.contains(&other).then(|| ed.buf(other).name.clone());
    let names: Vec<String> = bufs
        .iter()
        .map(|&b| ed.buf(b).name.clone())
        .filter(|n| !n.starts_with(' '))
        .collect();
    let name = ed.read_buffer_among("Switch to buffer", default.as_deref(), names, false)?;
    if name.is_empty() {
        return Err(CmdError::user(
            "Empty string for buffer name is not allowed",
        ));
    }
    let b = match ed.find_buffer(&name) {
        Some(b) => b,
        None => {
            // A new buffer is in the project's root unless the current
            // buffer's directory is in the project already.
            let here = ed.cur().default_directory.clone();
            let b = ed.create_buffer(&name, BufferKind::Special, Mode::Text);
            ed.buf_mut(b).default_directory = if here.starts_with(&root) { here } else { root };
            b
        }
    };
    buffers::switch_to_buffer_in_selected(ed, b);
    Ok(())
}

/// Whether `project-kill-buffers` kills buffer `b`, by Emacs's
/// `project-kill-buffer-conditions`: it visits a file, or is in
/// fundamental mode without a leading space in its name, or in
/// compilation, diff or comint mode (`M-&`'s output), or in a special
/// mode other than help.
fn killable(ed: &Editor, b: BufferId) -> bool {
    let buf = ed.buf(b);
    buf.file.is_some()
        || match buf.mode {
            Mode::Fundamental => !buf.name.starts_with(' '),
            Mode::Lang(noel_syntax::Lang::Diff)
            | Mode::Compilation
            | Mode::ShellCommand
            | Mode::Messages
            | Mode::BufferMenu
            | Mode::ProcessMenu
            | Mode::Apropos => true,
            _ => false,
        }
}

pub fn project_kill_buffers(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let root = current_project(ed)?.root;
    // Killed last first, as Emacs collects them.
    let mut bufs: Vec<BufferId> = project_buffers(ed, &root)
        .into_iter()
        .filter(|&b| killable(ed, b))
        .collect();
    bufs.reverse();
    if bufs.is_empty() {
        ed.message("No buffers to kill");
        return Ok(());
    }
    let q = format!("Kill {} buffers in {}?", bufs.len(), project_name(&root));
    if !ed.yes_or_no_p(&q)? {
        return Ok(());
    }
    for b in bufs {
        if ed.buffers.contains_key(b) {
            buffers::kill_buffer_confirmed(ed, b)?;
        }
    }
    Ok(())
}

/// `file-name-absolute-p`.
fn is_absolute(name: &str) -> bool {
    name.starts_with('/') || name == "~" || name.starts_with("~/")
}

/// `expand-file-name`: `name` against the directory `dir`, with `~` for
/// the home directory.
fn expand(ed: &Editor, name: &str, dir: &Path) -> PathBuf {
    expand_file_name_literally(name, dir, ed.options.paths.home.as_deref())
}

/// Puts `root` first in the session's known projects
/// (`project-remember-project`).
fn remember(ed: &mut Editor, root: &Path) {
    ed.known_projects.retain(|r| r != root);
    ed.known_projects.insert(0, root.to_path_buf());
}

/// The current buffer's project, asking for one if its directory isn't
/// in a repository (`project-current` with MAYBE-PROMPT).
fn current_project(ed: &mut Editor) -> Result<Project, CmdError> {
    let dir = ed.cur().default_directory.clone();
    let dir = match git_root(&dir) {
        Some(root) => {
            remember(ed, &root);
            return Ok(Project { root, git: true });
        }
        None => prompt_project_dir(ed)?,
    };
    if let Some(root) = git_root(&dir) {
        remember(ed, &root);
        return Ok(Project { root, git: true });
    }
    if let Some(i) = ed.known_projects.iter().position(|r| *r == dir) {
        ed.known_projects.remove(i);
        let name = dir_name(ed, &dir);
        ed.message(format!("Project ‘{name}’ not found; removed from list"));
    }
    Ok(Project {
        root: dir,
        git: false,
    })
}

/// Asks `Select project:` among the known projects, or for any directory
/// (`project-prompt-project-dir`).
fn prompt_project_dir(ed: &mut Editor) -> Result<PathBuf, CmdError> {
    let roots: Vec<String> = ed.known_projects.iter().map(|r| dir_name(ed, r)).collect();
    let mut choices = roots.clone();
    choices.push(CHOOSE_DIR.to_string());
    let choice = loop {
        // The known roots are the history, and the answer isn't added.
        ed.histories
            .lists
            .insert(HistKind::ProjectDir, roots.clone());
        let opts = ReadOpts {
            completion: Some(Completer {
                table: Table::ProjectFiles(choices.clone()),
                require: Require::Yes,
                annotations: Default::default(),
            }),
            history: Some(HistKind::ProjectDir),
            // `minibuffer-default-add-completions`.
            defaults: choices.clone(),
            ..ReadOpts::default()
        };
        let s = ed.read_from_minibuffer("Select project: ", opts);
        ed.histories.lists.remove(&HistKind::ProjectDir);
        let s = s?;
        if !s.is_empty() {
            break s;
        }
    };
    let dir = ed.cur().default_directory.clone();
    if choice == CHOOSE_DIR {
        return ed.read_file_name(
            "Select directory: ",
            Some(dir.clone()),
            Some(dir),
            true,
            None,
        );
    }
    Ok(expand(ed, &choice, &dir))
}

/// `thing-at-point 'filename`: the file name characters around point, or
/// just before it.
fn filename_at_point(ed: &Editor) -> Option<String> {
    let t = &ed.cur().text;
    let is_name = |c: &char| c.is_alphanumeric() || "-@~/_.${}#%,:".contains(*c);
    let mut end = ed.point();
    while let Some(c) = t.char_at(end).filter(is_name) {
        end += c.len_utf8();
    }
    let mut beg = end;
    while let Some(c) = t.char_before(beg).filter(is_name) {
        beg -= c.len_utf8();
    }
    (beg < end).then(|| t.slice_string(beg..end))
}

fn project_dired(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let root = current_project(ed)?.root;
    let b = super::dired::open(ed, &root, None)?;
    buffers::switch_to_buffer_in_selected(ed, b);
    Ok(())
}

fn project_find_dir(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let pr = current_project(ed)?;
    let mut dirs = std::collections::BTreeSet::new();
    dirs.insert("./".to_string());
    for path in project_files(ed, &pr)? {
        for dir in path.ancestors().skip(1) {
            if dir == pr.root {
                break;
            }
            if let Ok(r) = dir.strip_prefix(&pr.root) {
                dirs.insert(format!("{}/", r.display()));
            }
        }
    }
    let opts = ReadOpts {
        completion: Some(Completer {
            table: Table::ProjectFiles(dirs.into_iter().collect()),
            require: Require::Yes,
            annotations: Default::default(),
        }),
        history: Some(HistKind::File),
        ..Default::default()
    };
    let prompt = format!("Find directory in {}: ", dir_name(ed, &pr.root));
    let dir = ed.read_from_minibuffer(&prompt, opts)?;
    let b = super::dired::open(ed, &pr.root.join(dir), None)?;
    buffers::switch_to_buffer_in_selected(ed, b);
    Ok(())
}

pub fn project_find_file(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let pr = current_project(ed)?;
    let mut suggested = Vec::new();
    if let Some(f) = &ed.cur().file {
        suggested.push(f.path.to_string_lossy().into_owned());
    }
    suggested.extend(filename_at_point(ed));
    let files = if !arg.is_none() {
        let ignores: Vec<String> = VC_DIRS.iter().map(|d| format!("{d}/")).collect();
        files_in_directory(ed, &pr.root, ignores)?
    } else if pr.git {
        git_files(ed, &pr.root)?
    } else {
        files_in_directory(ed, &pr.root, transient_ignores(ed))?
    };
    let path = read_project_file(ed, &pr.root, &files, &suggested)?;
    let b = files::find_file_noselect(ed, &path)?;
    buffers::switch_to_buffer_in_selected(ed, b);
    Ok(())
}

/// Reads one of `files`, which are relative to `root`, as Emacs's
/// `project--read-file-cpd-relative` does: relative to their common
/// directory, which the prompt names, with `suggested` and then every
/// candidate as defaults for `M-n`, and `file-name-history`'s entries in
/// that directory as history. A name that isn't a candidate needs a
/// second `RET`. Returns the absolute name, which is added to the history.
fn read_project_file(
    ed: &mut Editor,
    root: &Path,
    files: &[String],
    suggested: &[String],
) -> Result<PathBuf, CmdError> {
    if files.is_empty() {
        return Err(CmdError::user("Empty file list"));
    }
    let common = common_prefix(files);
    let cpd = &common[..common.rfind('/').map_or(0, |i| i + 1)];
    let dir = normalize(&root.join(cpd));
    let prompt = format!("Find file in {}{cpd}: ", dir_name(ed, root));
    let candidates: Vec<String> = files.iter().map(|f| f[cpd.len()..].to_string()).collect();
    let mut defaults: Vec<String> = suggested
        .iter()
        .map(|s| {
            if is_absolute(s) {
                file_relative_name(&expand(ed, s, root), &dir)
            } else {
                s.clone()
            }
        })
        .collect();
    defaults.extend(candidates.iter().cloned());
    // While reading, the history has just the entries in the directory,
    // relative to it, and the answer isn't added.
    let saved = ed.histories.get(HistKind::File).to_vec();
    let mut prefix = dir.to_string_lossy().into_owned();
    if !prefix.ends_with('/') {
        prefix.push('/');
    }
    let relative: Vec<String> = saved
        .iter()
        .filter_map(|h| {
            let mut e = expand(ed, h, root).to_string_lossy().into_owned();
            if h.ends_with('/') && !e.ends_with('/') {
                e.push('/');
            }
            e.strip_prefix(&prefix)
                .filter(|r| !r.is_empty())
                .map(str::to_string)
        })
        .collect();
    ed.histories.lists.insert(HistKind::File, relative);
    let opts = ReadOpts {
        completion: Some(Completer {
            table: Table::ProjectFiles(candidates),
            require: Require::Confirm,
            annotations: Default::default(),
        }),
        history: Some(HistKind::File),
        defaults,
        ..ReadOpts::default()
    };
    let read = ed.read_from_minibuffer(&prompt, opts);
    ed.histories.lists.insert(HistKind::File, saved);
    let path = expand(ed, &read?, &dir);
    let max = ed.get::<s::HistoryLength>() as usize;
    ed.histories
        .add(HistKind::File, &path.to_string_lossy(), max);
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_versions_and_their_ls_files_arguments() {
        assert_eq!(parse_git_version("git version 2.47.3\n"), vec![2, 47, 3]);
        assert_eq!(
            parse_git_version("git version 2.39.5 (Apple Git-154)"),
            vec![2, 39, 5]
        );
        assert_eq!(
            parse_git_version("git version 2.45.1.windows.1"),
            vec![2, 45, 1]
        );
        assert_eq!(parse_git_version(""), vec![0]);
        let base = ["--no-pager", "ls-files", "-z", "-c", "--exclude-standard"];
        let with = |extra: &[&'static str]| -> Vec<&'static str> {
            base.iter().copied().chain(extra.iter().copied()).collect()
        };
        assert_eq!(ls_files_args(&[2, 30]), with(&["-o"]));
        assert_eq!(ls_files_args(&[2, 31]), with(&["-o", "--deduplicate"]));
        assert_eq!(
            ls_files_args(&[2, 47, 3]),
            with(&["--sparse", "-o", "--deduplicate"])
        );
        assert_eq!(ls_files_args(&[0]), with(&["-o"]));
    }

    #[test]
    fn submodule_gitdirs() {
        let yes = [
            "gitdir: ../.git/modules/sub",
            "gitdir: /r/.git/modules/a/b",
            "gitdir: /r/.git/worktrees/w/modules/sub",
        ];
        let no = [
            "gitdir: /r/.git/worktrees/w",
            "gitdir: .git/modules/sub",
            "gitdir:../.git/modules/sub",
            "ref: refs/heads/main",
        ];
        let t = crate::testing::TempDir::new("submodule");
        for (text, want) in yes
            .iter()
            .map(|y| (y, true))
            .chain(no.iter().map(|n| (n, false)))
        {
            fs::write(t.path().join(".git"), format!("{text}\n")).unwrap();
            assert_eq!(is_submodule(t.path()), want, "{text}");
        }
    }

    #[test]
    fn gitmodules_paths() {
        let t = crate::testing::TempDir::new("gitmodules");
        fs::write(
            t.path().join(".gitmodules"),
            "[submodule \"a\"]\n\tpath = a\n\turl = x\n[submodule \"b\"]\n  Path=lib/b\npathx = c\n",
        )
        .unwrap();
        assert_eq!(submodules(t.path()), ["a", "lib/b"]);
    }

    #[test]
    fn globs() {
        let m = |p: &str, n: &str| {
            let p: Vec<char> = p.chars().collect();
            let n: Vec<char> = n.chars().collect();
            glob_match(&p, &n)
        };
        assert!(m("*/.git/*", "./.git/HEAD"));
        assert!(m("*/.git/*", "./a/.git/x/y"));
        assert!(!m("*/.git/*", "./.git"));
        assert!(!m("*/.git/*", "./.github/x"));
        assert!(m("*.o", "./b.o"));
        assert!(m("*.o", "./a/b.o"));
        assert!(!m("*.o", "./b.org"));
        assert!(m("*/.#*", "./.#lock"));
        assert!(m("*/.#*", "./d/.#lock"));
        assert!(!m("*/.#*", "./a.#b"));
        assert!(m("*~", "./é~"));
        assert!(m("?x", "éx"));
    }
}
