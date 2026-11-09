//! Emacs differential testing (design §24.4, §24.5).
//!
//! A case file describes files to create, where point and mark start, and
//! keys to type. The oracle Emacs runs each case and records what happened in a
//! `*.expected.json` (batch oracle) or `*.expected.txt` (terminal oracle)
//! file next to it. noel's tests run the same case headless and compare.
//!
//! ```text
//! # kill-line twice appends; yank twice
//! --- file t.txt
//! fn main() {
//! <point>    foo(bar);
//! }
//! --- keys
//! C-k C-k C-y C-y
//! ```
//!
//! Sections:
//!
//! - `--- file PATH`: a file created in the case's directory before the run.
//!   `PATH` may contain `/` to make subdirectories. The first file is visited
//!   and is the current buffer; the others only exist on disk. In the first
//!   file, `<point>` and `<mark>` set point and (an inactive) mark and are
//!   removed from the text. Each line of the section ends with a newline,
//!   except that `<eof>` ends the content right where it appears, so
//!   `hello<eof>` is a file without a final newline.
//! - `--- keys`: the keys to type, in `kbd` notation. Lines are joined with
//!   spaces. Each space-separated word is parsed on its own, so `abc` types
//!   three characters and `C-x (` at the start is kept (`kbd` would drop a
//!   leading `C-x (` and trailing `C-x )` from a whole sequence).
//! - `--- size COLSxROWS`: the terminal size, for terminal oracle cases.
//! - `--- mode NAME-mode`: the major mode of the first file, instead of
//!   text mode. The author's modes load from `~/.emacs.d/lisp`.
//!
//! Lines starting with `#` before the first section are the description.
//! With no `--- file` section, the case starts in an empty `*scratch*`.
//!
//! For the terminal oracle, [`tty`] runs cases in a pseudo-terminal, [`kbd`]
//! turns keys into the bytes a terminal sends, and [`screen`] holds the
//! recorded screens ([`TtyExpected`]) and the clock masking that both sides
//! apply ([`mask_screen`]).

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub mod kbd;
pub mod screen;
pub mod tty;

pub use screen::{TtyExpected, mask_screen, screen_text};

/// A parsed case file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    /// The file name without its extension.
    pub name: String,
    pub description: String,
    pub files: Vec<CaseFile>,
    /// Byte offset of `<point>` in the first file.
    pub point: Option<usize>,
    /// Byte offset of `<mark>` in the first file.
    pub mark: Option<usize>,
    /// Keys in `kbd` notation, joined with spaces.
    pub keys: String,
    /// Terminal size as `(cols, rows)`, for terminal cases.
    pub size: Option<(u16, u16)>,
    /// The Emacs major mode the first file is in (`python-mode`); without
    /// one, every file is in text mode.
    pub mode: Option<String>,
    /// Settings changed from `emacs -Q`'s, in order, from `--- set NAME
    /// VALUE` lines: the name, and the value as Emacs reads it (`t`, `20`,
    /// `forward`, `(".")`). Emacs sets them as an init file's
    /// `setq-default` or a `custom-set` would, before visiting the files.
    pub settings: Vec<(String, String)>,
    /// The script of the fake language server the first file's buffer is
    /// managed by, from a `--- server` section: JSON, as `noel-fake-lsp`
    /// reads it (design §27.12).
    pub server: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseFile {
    pub path: String,
    pub contents: String,
}

#[derive(Debug)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

enum Section {
    Preamble,
    File,
    Keys,
    Server,
    Done,
}

impl Case {
    pub fn parse(name: &str, src: &str) -> Result<Case, ParseError> {
        let mut case = Case {
            name: name.to_string(),
            description: String::new(),
            files: Vec::new(),
            point: None,
            mark: None,
            mode: None,
            keys: String::new(),
            size: None,
            settings: Vec::new(),
            server: None,
        };
        let mut section = Section::Preamble;
        let mut keys: Vec<&str> = Vec::new();
        let mut file_done = false;
        for (i, line) in src.split_inclusive('\n').enumerate() {
            let lineno = i + 1;
            let err = |message: String| ParseError {
                line: lineno,
                message,
            };
            if let Some(header) = line.strip_prefix("--- ") {
                let header = header.trim_end();
                let (kind, arg) = header.split_once(' ').unwrap_or((header, ""));
                match kind {
                    "file" => {
                        if arg.is_empty()
                            || arg.starts_with('/')
                            || arg.split('/').any(|c| c == "..")
                        {
                            return Err(err(format!("bad file path {arg:?}")));
                        }
                        case.files.push(CaseFile {
                            path: arg.to_string(),
                            contents: String::new(),
                        });
                        file_done = false;
                        section = Section::File;
                    }
                    "keys" => section = Section::Keys,
                    "server" => {
                        case.server = Some(String::new());
                        section = Section::Server;
                    }
                    "mode" => {
                        if !arg.ends_with("-mode") || arg.contains(' ') {
                            return Err(err(format!("bad mode {arg:?}")));
                        }
                        case.mode = Some(arg.to_string());
                        section = Section::Done;
                    }
                    "set" => {
                        let (name, value) = arg
                            .split_once(' ')
                            .map(|(n, v)| (n, v.trim()))
                            .filter(|(n, v)| !n.is_empty() && !v.is_empty())
                            .ok_or_else(|| err(format!("bad setting {arg:?}")))?;
                        case.settings.push((name.to_string(), value.to_string()));
                        section = Section::Done;
                    }
                    "size" => {
                        let (c, r) = arg
                            .split_once('x')
                            .and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)))
                            .ok_or_else(|| err(format!("bad size {arg:?}")))?;
                        case.size = Some((c, r));
                        section = Section::Done;
                    }
                    _ => return Err(err(format!("unknown section {kind:?}"))),
                }
                continue;
            }
            match section {
                Section::Preamble => {
                    if let Some(d) = line.strip_prefix('#') {
                        if !case.description.is_empty() {
                            case.description.push(' ');
                        }
                        case.description.push_str(d.trim());
                    } else if !line.trim().is_empty() {
                        return Err(err("text before the first section".into()));
                    }
                }
                Section::File => {
                    if file_done {
                        if !line.trim().is_empty() {
                            return Err(err("text after <eof>".into()));
                        }
                        continue;
                    }
                    let first = case.files.len() == 1;
                    let file = case.files.last_mut().unwrap();
                    let mut rest = line;
                    loop {
                        let next = [("<point>", 0), ("<mark>", 1), ("<eof>", 2)]
                            .into_iter()
                            .filter_map(|(m, k)| rest.find(m).map(|at| (at, m, k)))
                            .min();
                        let Some((at, m, kind)) = next else {
                            file.contents.push_str(rest);
                            break;
                        };
                        file.contents.push_str(&rest[..at]);
                        rest = &rest[at + m.len()..];
                        match kind {
                            0 | 1 if !first => {
                                return Err(err(format!("{m} is only allowed in the first file")));
                            }
                            0 => case.point = Some(file.contents.len()),
                            1 => case.mark = Some(file.contents.len()),
                            _ => {
                                if !rest.trim().is_empty() {
                                    return Err(err("text after <eof>".into()));
                                }
                                file_done = true;
                                break;
                            }
                        }
                    }
                }
                Section::Keys => {
                    let l = line.trim();
                    if !l.is_empty() {
                        keys.push(l);
                    }
                }
                Section::Server => case.server.as_mut().unwrap().push_str(line),
                Section::Done => {
                    if !line.trim().is_empty() {
                        return Err(err("unexpected text".into()));
                    }
                }
            }
        }
        if let Some(s) = &case.server
            && let Err(e) = serde_json::from_str::<serde_json::Value>(s)
        {
            return Err(ParseError {
                line: 0,
                message: format!("the server script isn't JSON: {e}"),
            });
        }
        case.keys = keys.join(" ");
        Ok(case)
    }

    pub fn load(path: &Path) -> Result<Case, Box<dyn std::error::Error>> {
        let src = std::fs::read_to_string(path)?;
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        Case::parse(name, &src).map_err(|e| format!("{}: {e}", path.display()).into())
    }

    /// 1-based character position of `<point>`, as Emacs counts.
    pub fn point_char(&self) -> Option<usize> {
        let text = &self.files.first()?.contents;
        self.point.map(|b| text[..b].chars().count() + 1)
    }

    pub fn mark_char(&self) -> Option<usize> {
        let text = &self.files.first()?.contents;
        self.mark.map(|b| text[..b].chars().count() + 1)
    }
}

/// Lists the case files (`*.case`) in `dir`, sorted by name.
pub fn case_paths(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "case"))
        .collect();
    paths.sort();
    Ok(paths)
}

/// What the batch oracle records after the last key (design §24.4).
///
/// Paths inside the case's temporary directory are written with the
/// directory replaced by `<dir>`, so results don't depend on where the case
/// ran.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expected {
    /// The buffer in the selected window. If the minibuffer is active, the
    /// buffer of the window that was selected before it was entered.
    pub buffer: String,
    pub text: String,
    /// 1-based character position, as Emacs counts.
    pub point: usize,
    pub mark: Option<usize>,
    pub mark_active: bool,
    pub modified: bool,
    /// Kill ring entries, newest first.
    pub kill_ring: Vec<String>,
    /// The echo area text after the last command, or `None` if it is empty.
    ///
    /// This is the last message the command showed, even one Emacs takes
    /// down after a timeout (`minibuffer-message`). A message shown while
    /// the minibuffer is active appears after the minibuffer contents in
    /// brackets, and is recorded that way: `[Sole completion]`. Errors are
    /// recorded as Emacs shows them, e.g. `End of buffer`.
    pub message: Option<String>,
    /// Buffer names in `buffer-list` order, leaving out internal buffers
    /// whose names start with a space.
    pub buffers: Vec<String>,
    /// Every file in the case directory after the run, by relative path.
    pub files: std::collections::BTreeMap<String, String>,
    /// Set if the keys ended inside the minibuffer.
    pub minibuffer: Option<MinibufferState>,
    /// Set if the keys made Emacs exit (`C-x C-c`). The other fields
    /// describe the state just before it exited.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exited: bool,
    /// With a `--- server`, the text the fake server holds for the first
    /// file, which must be its buffer's (design §27.12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinibufferState {
    pub prompt: String,
    pub contents: String,
    /// 1-based character position within the contents (after the prompt).
    pub point: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_server_scripts() {
        let c = Case::parse(
            "x",
            "--- file a.go\nx\n--- server\n{\"capabilities\":\n {}}\n--- keys\nM-. <wait>\n",
        )
        .unwrap();
        assert_eq!(c.server.as_deref(), Some("{\"capabilities\":\n {}}\n"));
        assert_eq!(c.keys, "M-. <wait>");
        assert!(Case::parse("x", "--- server\n{\n").is_err());
    }

    #[test]
    fn parses_case() {
        let src = "# kill-line twice appends;\n# yank twice\n--- file t.txt\nfn main() {\n<point>    foo(bar);\n}\n--- file b/other.txt\nhi<eof>\n--- keys\nC-k C-k\nC-y C-y\n";
        let c = Case::parse("k", src).unwrap();
        assert_eq!(c.description, "kill-line twice appends; yank twice");
        assert_eq!(c.files[0].contents, "fn main() {\n    foo(bar);\n}\n");
        assert_eq!(c.files[1].path, "b/other.txt");
        assert_eq!(c.files[1].contents, "hi");
        assert_eq!(c.point, Some(12));
        assert_eq!(c.point_char(), Some(13));
        assert_eq!(c.keys, "C-k C-k C-y C-y");
    }

    #[test]
    fn parses_settings() {
        let c = Case::parse(
            "x",
            "--- file a\nab\n--- set use-short-answers t\n--- set revert-without-query (\".\")\n--- keys\nC-f\n",
        )
        .unwrap();
        assert_eq!(
            c.settings,
            [
                ("use-short-answers".to_string(), "t".to_string()),
                ("revert-without-query".to_string(), "(\".\")".to_string())
            ]
        );
        assert_eq!(c.keys, "C-f");
        assert!(Case::parse("x", "--- set fill-column\n").is_err());
    }

    #[test]
    fn parses_size_and_mark() {
        let c = Case::parse(
            "s",
            "--- file a\n<mark>ab<point>c\n--- keys\nC-x C-x\n--- size 80x24\n",
        )
        .unwrap();
        assert_eq!(c.size, Some((80, 24)));
        assert_eq!(c.mark, Some(0));
        assert_eq!(c.point, Some(2));
        assert_eq!(c.files[0].contents, "abc\n");
    }

    #[test]
    fn rejects_bad_paths() {
        assert!(Case::parse("x", "--- file ../a\n").is_err());
        assert!(Case::parse("x", "--- file /a\n").is_err());
    }
}
