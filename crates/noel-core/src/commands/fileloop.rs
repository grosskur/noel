//! Operations on a list of files in turn (fileloop.el): replacing a regexp
//! in each, as `C-x p r` does, and going on after quitting with `M-x
//! fileloop-continue`.

use std::collections::VecDeque;
use std::path::PathBuf;

use noel_text::{Regex, Text};

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::buffers;
use crate::editor::Editor;
use crate::files;
use crate::replace::Replace;
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    vec![cmd!(
        "fileloop-continue",
        fileloop_continue,
        CmdFlags::NONE,
        "",
        "Continue last multi-file operation."
    )]
}

/// A query-replace going through files (`fileloop-initialize-replace`).
pub struct FileLoop {
    /// The files not looked at yet.
    files: VecDeque<PathBuf>,
    from: String,
    to: String,
    /// No file has been looked at (`fileloop--freshly-initialized`).
    fresh: bool,
    /// Dired starts each file on the first location in the result list.
    results: bool,
}

/// Replaces the regexp `from` by `to` in each of `files` that has a match,
/// asking at each as `C-M-%` does.
pub fn replace(ed: &mut Editor, from: String, to: String, files: Vec<PathBuf>) -> CmdResult {
    ed.fileloop = Some(FileLoop {
        files: files.into(),
        from,
        to,
        fresh: true,
        results: false,
    });
    fileloop_continue(ed, PrefixArg::None)
}

pub(super) fn replace_matches(
    ed: &mut Editor,
    from: String,
    to: String,
    files: Vec<PathBuf>,
) -> CmdResult {
    ed.fileloop = Some(FileLoop {
        files: files.into(),
        from,
        to,
        fresh: true,
        results: true,
    });
    fileloop_continue(ed, PrefixArg::None)
}

/// `fileloop-continue`: after a quit, from point in the current buffer;
/// then each file with a match is visited in the selected window and
/// replaced in from there. Says "All files processed" at the end.
pub fn fileloop_continue(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let Some(mut l) = ed.fileloop.take() else {
        // fileloop's scan function before any operation.
        return Err(CmdError::user("No operation in progress"));
    };
    let result = run(ed, &mut l);
    ed.fileloop = Some(l);
    result
}

fn run(ed: &mut Editor, l: &mut FileLoop) -> CmdResult {
    let fold = ed.get::<s::CaseFoldSearch>() && noel_text::regex::no_upper_case(&l.from, true);
    let re = Regex::new(&l.from, fold).map_err(|e| CmdError::user(e.message))?;
    // The current buffer is done with, and needn't be looked at again.
    let mut finished = false;
    let mut messaged = false;
    // `Y` was answered: the rest is replaced unasked.
    let mut all = false;
    loop {
        let (b, start) = loop {
            if !l.fresh && !finished {
                let (t, pt) = (&ed.cur().text, ed.point());
                if let Some(m) = t.search_forward(&re, pt, t.len()) {
                    // The mark goes where the scan leaves point.
                    ed.push_mark(m.end(), true, false);
                    break (ed.current, m.start());
                }
            }
            finished = false;
            let Some(path) = l.files.pop_front() else {
                return Err(CmdError::user(if l.results {
                    "All results processed"
                } else {
                    "All files processed"
                }));
            };
            if messaged || !l.fresh {
                messaged = true;
                ed.message(format!("Scanning file {}...", path.display()));
            }
            l.fresh = false;
            match files::find_file_buffer(ed, &path) {
                Some(b) => {
                    let t = &ed.buf(b).text;
                    if let Some(m) = t.search_forward(&re, 0, t.len()) {
                        let pt = ed.buf(b).point();
                        let start = m.start();
                        buffers::switch_to_buffer_in_selected(ed, b);
                        ed.push_mark(pt, true, false);
                        break (b, start);
                    }
                }
                None => {
                    // Looked at unvisited, as Emacs reads it into a
                    // scratch buffer.
                    let loaded = match files::read_file(ed, &path) {
                        Ok(loaded) => loaded,
                        Err(CmdError::Quit) => {
                            l.files.push_front(path);
                            return Err(CmdError::Quit);
                        }
                        Err(_) => continue,
                    };
                    let text = Text::from_str(&loaded.decoded.text);
                    if let Some(m) = text.search_forward(&re, 0, text.len()) {
                        // From the start: Emacs keeps where the match
                        // starts by the scratch buffer it looked in, and
                        // doesn't find it for the file's.
                        let b = files::find_file_noselect(ed, &path)?;
                        break (b, if l.results { m.start() } else { 0 });
                    }
                }
            }
        };
        buffers::switch_to_buffer_in_selected(ed, b);
        if l.results {
            ed.set_point(start);
        }
        let end = ed.cur().len();
        let outcome = ed.perform_replace(Replace {
            from: l.from.clone(),
            to: l.to.clone(),
            query: !all,
            regexp: true,
            delimited: None,
            region: Some(start.min(end)..end),
            backward: false,
            case_fold: None,
            multi: true,
        })?;
        all |= outcome.all;
        if !outcome.go_on {
            return Ok(());
        }
        finished = true;
    }
}
