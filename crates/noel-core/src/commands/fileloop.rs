//! Operations on a list of files in turn (fileloop.el): replacing a regexp
//! in each, as `C-x p r` does, and going on after quitting with `M-x
//! fileloop-continue`.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use noel_text::{Regex, Text};

use crate::buffer::{BufferId, Mode};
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
    /// Dired prepares the matching buffers before asking its first question.
    results: Option<HashMap<BufferId, ResultSpan>>,
}

struct ResultSpan {
    tick: u64,
    first: usize,
    last: usize,
}

/// Replaces the regexp `from` by `to` in each of `files` that has a match,
/// asking at each as `C-M-%` does.
pub fn replace(ed: &mut Editor, from: String, to: String, files: Vec<PathBuf>) -> CmdResult {
    ed.fileloop = Some(FileLoop {
        files: files.into(),
        from,
        to,
        fresh: true,
        results: None,
    });
    fileloop_continue(ed, PrefixArg::None)
}

/// The xref listing's query does not take over an interrupted fileloop.
/// Use actual matches in the live buffers, never disk offsets as text
/// positions. Refuse a changed sequence before replacing unlisted hits.
pub(crate) fn replace_search_results(
    ed: &mut Editor,
    from: String,
    to: String,
    start: usize,
) -> CmdResult {
    let Some(crate::lsp::Listing::Xref(results)) = &ed.cur().lsp_listing else {
        return Err(CmdError::user("No xref results"));
    };
    if start >= results.items.len() {
        ed.set_point(ed.point_min());
        return Err(CmdError::user(
            "Cannot perform global renaming of symbols using find-definition results",
        ));
    }
    let groups: Vec<_> = results.items[start..]
        .chunk_by(|a, b| a.path == b.path)
        .map(|group| {
            (
                group[0].path.clone(),
                group
                    .iter()
                    .map(|it| (it.line - 1, it.matched.start))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let mut all = false;
    for (i, (path, expected)) in groups.iter().enumerate() {
        ed.check_quit()?;
        let b = files::find_file_noselect(ed, path)?;
        // Xref visits the first match in the next file while finding
        // the extent of this one, even if the user stops here.
        if let Some((next, hits)) = groups.get(i + 1) {
            let next = files::find_file_noselect(ed, next)?;
            let t = &ed.buf(next).text;
            let (line, col) = hits[0];
            if line < t.line_count() {
                let start = t.clip(t.line_start(line));
                let end = t.clip(t.line_end(line));
                let re = super::replace::line_regex_in(ed, next, &from)?;
                if let Some(hit) = t.search_forward(&re, start, end)
                    && hit.start() == t.line_start(line) + col
                {
                    ed.buf_mut(next).text.set_point(hit.start());
                }
            }
        }
        let re = super::replace::line_regex_in(ed, b, &from)?;
        let t = &ed.buf(b).text;
        let first = expected[0].0;
        let last = expected.last().unwrap().0;
        let changed = || CmdError::user(format!("Search results changed for {}", path.display()));
        if last >= t.line_count() {
            return Err(changed());
        }
        let start = t.clip(t.line_start(first));
        let end = t.clip(t.line_end(last));
        let hits = super::occur::live_matches(ed, b, &re, start..end)?;
        let position = |m: &noel_text::Match| {
            let line = t.line_of(m.start());
            (line, m.start() - t.line_start(line))
        };
        let hits = &hits[hits.partition_point(|m| position(m) < expected[0])..];
        if !hits.iter().map(position).eq(expected.iter().copied()) {
            return Err(changed());
        }
        let range = hits[0].start()..hits.last().unwrap().end();
        let mark = hits.last().unwrap().start();
        let outcome = replace_buffer(ed, b, &from, &to, range, Some(mark), all)?;
        all |= outcome.all;
        if !outcome.go_on {
            return Ok(());
        }
    }
    Err(CmdError::user("All results processed"))
}

pub(super) fn replace_matches(ed: &mut Editor, from: String, to: String, re: &Regex) -> CmdResult {
    // Dired Q visits all files with results before the first question.
    // Search each live buffer, not the byte offsets from the disk scan.
    let Some(crate::lsp::Listing::Xref(results)) = &ed.cur().lsp_listing else {
        return Err(CmdError::user("No xref results"));
    };
    let paths: Vec<_> = results
        .items
        .chunk_by(|a, b| a.path == b.path)
        .map(|group| group[0].path.clone())
        .collect();
    let mut files = VecDeque::new();
    let mut spans = HashMap::new();
    for path in paths {
        ed.check_quit()?;
        let b = files::find_file_noselect(ed, &path)?;
        if spans.contains_key(&b) {
            continue;
        }
        let t = &ed.buf(b).text;
        let hits = super::occur::live_matches(ed, b, re, t.point_min()..t.point_max())?;
        if let (Some(first), Some(last)) = (hits.first(), hits.last()) {
            spans.insert(
                b,
                ResultSpan {
                    tick: t.tick(),
                    first: first.start(),
                    last: last.start(),
                },
            );
            ed.buf_mut(b).text.set_point(first.start());
            files.push_back(path);
        }
    }
    ed.fileloop = Some(FileLoop {
        files,
        from,
        to,
        fresh: true,
        results: Some(spans),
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
    // Only resume at point on entry. Skipping a nonmatching path must
    // not restart the search in a file we have already processed.
    let mut resume = !l.fresh;
    let mut messaged = false;
    // `Y` was answered: the rest is replaced unasked.
    let mut all = false;
    loop {
        let mut mark = None;
        let (b, start) = loop {
            if std::mem::take(&mut resume) {
                let (t, pt) = (&ed.cur().text, ed.point());
                if let Some(m) = t.search_forward(&re, pt, t.len()) {
                    // The mark goes where the scan leaves point.
                    ed.push_mark(m.end(), true, false);
                    break (ed.current, m.start());
                }
            }
            let Some(path) = l.files.pop_front() else {
                return Err(CmdError::user(if l.results.is_some() {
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
            if let Some(results) = &l.results {
                let Some((b, span)) = files::find_file_buffer(ed, &path)
                    .and_then(|b| results.get(&b).map(|s| (b, s)))
                else {
                    return Err(CmdError::user("Buffer for this result was killed"));
                };
                if ed.buf(b).text.tick() != span.tick
                    || !path.is_file()
                    || files::changed_on_disk(ed, b)
                {
                    return Err(CmdError::user(format!(
                        "Search results changed for {}",
                        path.display()
                    )));
                }
                // A Dired query starts at the first result but marks the
                // last, so the mark follows replacements even on quit.
                mark = Some(span.last);
                break (b, span.first);
            }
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
                    if text.search_forward(&re, 0, text.len()).is_some() {
                        // From the start: Emacs keeps where the match
                        // starts by the scratch buffer it looked in, and
                        // doesn't find it for the file's.
                        let b = files::find_file_noselect(ed, &path)?;
                        break (b, 0);
                    }
                }
            }
        };
        let end = ed.buf(b).text.point_max();
        let outcome = replace_buffer(ed, b, &l.from, &l.to, start.min(end)..end, mark, all)?;
        all |= outcome.all;
        if !outcome.go_on {
            return Ok(());
        }
    }
}

fn replace_buffer(
    ed: &mut Editor,
    b: BufferId,
    from: &str,
    to: &str,
    region: std::ops::Range<usize>,
    mut mark: Option<usize>,
    all: bool,
) -> Result<crate::replace::ReplaceOutcome, CmdError> {
    if mark.is_some() && ed.cur().mode == Mode::Xref {
        let preview = !ed.windows_showing(b).is_empty();
        let w = super::windows::pop_to_buffer_other_window(ed, b);
        ed.select_window(w);
        if preview {
            mark = Some(ed.point());
        }
    } else {
        buffers::switch_to_buffer_in_selected(ed, b);
    }
    ed.perform_replace_with_mark(
        Replace {
            from: from.to_owned(),
            to: to.to_owned(),
            query: !all,
            regexp: true,
            delimited: None,
            region: Some(region),
            backward: false,
            case_fold: None,
            multi: true,
        },
        mark,
    )
}
