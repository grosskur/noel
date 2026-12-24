//! Dired. File names and metadata belong to the listing, independently of
//! the displayed columns, quoting, hidden details and the position of point.
pub(crate) mod listing;
mod marks;
mod ops;
mod view;
pub(crate) use view::View;

use super::{buffers, windows};
use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::files;
use crate::minibuffer::{HistKind, ReadOpts};
pub(crate) use listing::Listing;
use listing::{Options, Row};
use std::path::{Path, PathBuf};

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    let mut commands = vec![
        cmd!(
            "dired",
            dired,
            n,
            "DIRNAME &optional SWITCHES",
            "Edit directory DIRNAME.\nA prefix argument lets you edit the listing switches."
        ),
        cmd!(
            "dired-other-window",
            other,
            n,
            "DIRNAME &optional SWITCHES",
            "Edit directory DIRNAME in another window."
        ),
        cmd!(
            "dired-jump",
            jump,
            n,
            "&optional OTHER-WINDOW FILE-NAME",
            "Jump to Dired for the current file, in another window with a prefix.\nIn Dired, go up a directory and select this one."
        ),
        cmd!(
            "dired-jump-other-window",
            jump_other,
            n,
            "&optional FILE-NAME",
            "Jump to the current file in Dired in another window."
        ),
        cmd!(
            "dired-up-directory",
            up,
            n,
            "&optional OTHER-WINDOW",
            "Run Dired on the parent directory."
        ),
        cmd!(
            "dired-goto-file",
            goto,
            n,
            "FILE",
            "Move to FILE in this listing."
        ),
        cmd!(
            "dired-next-line",
            next,
            n,
            "ARG",
            "Move to the next file name, or ARG lines forward."
        ),
        cmd!(
            "dired-previous-line",
            previous,
            n,
            "ARG",
            "Move to the previous file name, or ARG lines backward."
        ),
        cmd!(
            "dired-find-file",
            visit,
            n,
            "",
            "Visit the file or directory on this line."
        ),
        cmd!(
            "dired-find-file-other-window",
            visit_other,
            n,
            "",
            "Visit this file or directory in another window."
        ),
        cmd!(
            "dired-display-file",
            display,
            n,
            "",
            "Display this file in another window without selecting it."
        ),
        cmd!(
            "dired-find-alternate-file",
            alternate,
            n,
            "",
            "Visit this file in place of the Dired buffer."
        ),
        cmd!(
            "dired-do-redisplay",
            redisplay,
            n,
            "&optional ARG",
            "Reread directory entries, keeping marks and point."
        ),
        cmd!(
            "dired-sort-toggle-or-edit",
            sort,
            n,
            "&optional ARG",
            "Toggle sorting by name and date.\nWith a prefix argument, edit the listing switches."
        ),
        cmd!(
            "dired-hide-details-mode",
            hide,
            n,
            "&optional ARG",
            "Toggle hiding details in this Dired buffer."
        ),
        cmd!(
            "list-directory",
            list_directory,
            n,
            "DIRNAME &optional VERBOSE",
            "Display the contents of a directory in another window."
        ),
        cmd!(
            "dired-do-find-regexp",
            search,
            n,
            "REGEXP",
            "Find matches for REGEXP in the marked files and directories."
        ),
        cmd!(
            "dired-do-find-regexp-and-replace",
            replace,
            n,
            "FROM TO",
            "Query replace FROM with TO in the marked files and directories."
        ),
        cmd!(
            "dired-summary",
            summary,
            n,
            "",
            "Display a brief summary of Dired commands."
        ),
    ];
    commands.extend(marks::commands());
    commands.extend(ops::commands());
    commands.extend(view::commands());
    commands
}

fn check_directory(ed: &Editor, dir: &Path) -> CmdResult {
    if let Some(root) = &ed.dired_root {
        let existing = dir.ancestors().find(|p| p.exists()).unwrap_or(dir);
        if !existing.canonicalize()?.starts_with(root) {
            return Err(CmdError::user("Directory outside the test fixture"));
        }
    }
    Ok(())
}

fn listing(ed: &Editor) -> Result<&Listing, CmdError> {
    let buf = ed.cur();
    if buf.mode == Mode::Dired
        && let Some(d) = &buf.dired
    {
        // A hidden mark must never join a file operation by accident.
        if buf.text.narrowed() {
            return Err(CmdError::user("Widen the Dired listing first"));
        }
        if d.tick != buf.text.tick() {
            return Err(CmdError::user("Listing has changed.  Type g to refresh"));
        }
        return Ok(d);
    }
    Err(CmdError::user("Not a Dired buffer"))
}

fn current(ed: &Editor) -> Result<&Row, CmdError> {
    let d = listing(ed)?;
    d.row(ed.point())
        .ok_or_else(|| CmdError::user("No file on this line"))
}

pub(crate) fn open(
    ed: &mut Editor,
    path: &Path,
    options: Option<Options>,
) -> Result<BufferId, CmdError> {
    let dir = crate::completion::normalize(path);
    check_directory(ed, &dir)?;
    let previous = ed.buffer_list.iter().copied().find(|&b| {
        let buf = ed.buf(b);
        buf.mode == Mode::Dired && buf.dired.as_ref().is_some_and(|d| d.dir == dir)
    });
    let opts = options
        .or_else(|| previous.map(|b| ed.buf(b).dired.as_ref().unwrap().options))
        .unwrap_or_default();
    let d = Listing::read(ed, &dir, opts)?;
    let b = previous.unwrap_or_else(|| {
        let name = dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy();
        ed.create_buffer(&name, BufferKind::Special, Mode::Dired)
    });
    d.install(ed, b);
    Ok(b)
}

fn show(ed: &mut Editor, b: BufferId, other: bool) {
    if other {
        let w = windows::pop_to_buffer_other_window(ed, b);
        ed.select_window(w);
    } else {
        buffers::switch_to_buffer_in_selected(ed, b);
    }
}

fn read_switches(ed: &mut Editor, options: Options) -> Result<Options, CmdError> {
    let opts = ReadOpts {
        initial: options.switches(),
        history: Some(HistKind::Minibuffer),
        ..Default::default()
    };
    Options::parse(&ed.read_from_minibuffer("Dired listing switches: ", opts)?)
}

fn prompt(ed: &mut Editor, arg: PrefixArg, other: bool) -> CmdResult {
    let prompt = if other {
        "Dired other window (directory): "
    } else {
        "Dired (directory): "
    };
    let opts = (!arg.is_none())
        .then(|| read_switches(ed, Options::default()))
        .transpose()?;
    let path = ed.read_file_name(prompt, None, None, true, None)?;
    let b = open(ed, &path, opts)?;
    show(ed, b, other);
    Ok(())
}

fn dired(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    prompt(ed, arg, false)
}
fn other(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    prompt(ed, arg, true)
}

fn select(ed: &mut Editor, path: &Path) -> CmdResult {
    let d = listing(ed)?;
    if let Some(r) = d.rows.iter().find(|r| d.dir.join(&r.name) == path) {
        ed.set_point(r.filename.start);
        Ok(())
    } else {
        Err(CmdError::user(format!(
            "File not found in this buffer: {}",
            path.display()
        )))
    }
}

fn go_parent(ed: &mut Editor, path: PathBuf, other: bool) -> CmdResult {
    let b = open(ed, path.parent().unwrap_or(&path), None)?;
    show(ed, b, other);
    if path.parent().is_some() {
        select(ed, &path)?;
    }
    Ok(())
}

fn jump(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let other = !arg.is_none();
    if ed.cur().mode == Mode::Dired {
        return up(ed, arg);
    }
    if let Some(file) = &ed.cur().file {
        return go_parent(ed, file.path.clone(), other);
    }
    let b = open(ed, &ed.cur().default_directory.clone(), None)?;
    show(ed, b, other);
    Ok(())
}
fn jump_other(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    jump(ed, PrefixArg::Raw(4))
}
fn up(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let dir = listing(ed)?.dir.clone();
    go_parent(ed, dir, !arg.is_none())
}
fn goto(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    listing(ed)?;
    let path = ed.read_file_name("Goto file: ", None, None, true, None)?;
    select(ed, &path)
}

fn move_lines(ed: &mut Editor, count: i64) -> CmdResult {
    let d = listing(ed)?;
    let line = d.line(ed.point()).saturating_add_signed(count as isize);
    ed.set_point(d.position(line));
    Ok(())
}

fn next(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_lines(ed, arg.count())
}
fn previous(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_lines(ed, arg.count().saturating_neg())
}

fn file(ed: &mut Editor) -> Result<BufferId, CmdError> {
    let path = listing(ed)?.dir.join(&current(ed)?.name);
    if !path.try_exists()? {
        return Err(CmdError::user(format!(
            "File no longer exists: {}",
            path.display()
        )));
    }
    files::find_file_noselect(ed, &path)
}
fn visit(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let b = file(ed)?;
    show(ed, b, false);
    Ok(())
}
fn visit_other(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let b = file(ed)?;
    show(ed, b, true);
    Ok(())
}
fn display(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let b = file(ed)?;
    windows::display_buffer(ed, b);
    Ok(())
}
fn alternate(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let old = ed.current;
    visit(ed, PrefixArg::None)?;
    if ed.current != old {
        buffers::kill_buffer_internal(ed, old);
    }
    Ok(())
}

fn refresh(ed: &mut Editor, b: BufferId) -> CmdResult {
    let d = ed
        .buf(b)
        .dired
        .as_ref()
        .ok_or_else(|| CmdError::user("Not a Dired buffer"))?;
    let dir = d.dir.clone();
    let opts = d.options;
    Listing::read(ed, &dir, opts)?.install(ed, b);
    Ok(())
}

pub(super) fn revert(ed: &mut Editor) -> CmdResult {
    refresh(ed, ed.current)
}
fn redisplay(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let d = listing(ed)?;
    if d.line(ed.point()) == 0 {
        let dir = d.dir.clone();
        let options = if arg.is_none() {
            d.options
        } else {
            read_switches(ed, d.options)?
        };
        Listing::read(ed, &dir, options)?.install(ed, ed.current);
    } else {
        let rows = marks::selected(ed, arg, true)?;
        d.clone().redisplay(ed, rows)?;
        if arg.is_num() {
            let d = listing(ed)?;
            let line = d
                .line(ed.point())
                .saturating_add_signed(arg.count() as isize);
            ed.set_point(d.position(line.min(d.rows.len())));
        }
    }
    ed.message("Redisplaying...done");
    Ok(())
}
fn sort(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let d = listing(ed)?;
    let dir = d.dir.clone();
    let mut opts = d.options;
    if arg.is_none() {
        opts.toggle();
    } else {
        opts = read_switches(ed, opts)?;
    }
    Listing::read(ed, &dir, opts)?.install(ed, ed.current);
    Ok(())
}
fn hide(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    listing(ed)?;
    let d = ed.cur_mut().dired.as_mut().unwrap();
    d.hidden = if arg.is_none() {
        !d.hidden
    } else {
        arg.count() > 0
    };
    let state = if d.hidden { "enabled" } else { "disabled" };
    ed.message(format!("Dired-Hide-Details mode {state} in current buffer"));
    Ok(())
}
fn summary(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    ed.message("RET visit, o other window, ^ up, m mark, u unmark, d flag, x delete flagged, C copy, R rename, g refresh, q quit");
    Ok(())
}

fn list_directory(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    use std::os::unix::fs::MetadataExt;
    let path = ed.read_file_name("List directory (brief): ", None, None, true, None)?;
    check_directory(ed, &path)?;
    let verbose = !arg.is_none();
    let mut d = Listing::read(
        ed,
        &path,
        if verbose {
            Options::default()
        } else {
            Options::parse("-l")?
        },
    )?;
    let mut text = format!(
        "Directory {}/\n",
        path.display().to_string().trim_end_matches('/')
    );
    if verbose {
        let long = d.render();
        text.push_str(long.split_once('\n').unwrap().1);
    } else {
        let names: Vec<_> = d
            .rows
            .iter()
            .map(|r| {
                let mut s = listing::quoted(&r.name);
                if r.meta.is_dir() {
                    s.push('/');
                } else if r.meta.is_symlink() {
                    s.push('@');
                } else if r.meta.mode() & 0o111 != 0 {
                    s.push('*');
                }
                s
            })
            .collect();
        use unicode_width::UnicodeWidthStr;
        let width = ed.tree.width as usize;
        let col = names.iter().map(|s| s.width()).max().unwrap_or(0) + 2;
        let rows = names.len().div_ceil((width / col).max(1));
        for i in 0..rows {
            for j in (i..names.len()).step_by(rows) {
                text.push_str(&names[j]);
                if j + rows < names.len() {
                    text.extend(std::iter::repeat_n(' ', col - names[j].width()));
                }
            }
            text.push('\n');
        }
    }
    let name = "*Directory*";
    let b = ed
        .find_buffer(name)
        .filter(|&b| ed.buf(b).mode == Mode::Help)
        .unwrap_or_else(|| ed.create_buffer(name, BufferKind::Help, Mode::Help));
    let buf = ed.buf_mut(b);
    buf.set_contents(&text);
    buf.text.set_read_only(true);
    buf.text.set_modified(false);
    windows::display_buffer(ed, b);
    Ok(())
}

fn search_paths(ed: &mut Editor) -> Result<Vec<PathBuf>, CmdError> {
    let d = listing(ed)?;
    let mut files = Vec::new();
    let indices = marks::selected(ed, PrefixArg::None, true)?;
    let paths: Vec<_> = indices
        .into_iter()
        .map(|i| crate::completion::normalize(&d.dir.join(&d.rows[i].name)))
        .collect();
    let mut seen = std::collections::HashSet::new();
    for path in paths {
        if path.is_dir() {
            check_directory(ed, &path)?;
            let ignores = vec![".git/", ".hg/", ".svn/", "*~", "#*#", "*.o", "*.a", "*.so"]
                .into_iter()
                .map(String::from)
                .collect();
            for child in super::project::files_in_directory(ed, &path, ignores)? {
                let child = path.join(child);
                if child.is_file() && seen.insert(child.clone()) {
                    files.push(child);
                }
            }
        } else if path.is_file() && seen.insert(path.clone()) {
            files.push(path);
        }
    }
    Ok(files)
}

fn search(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let paths = search_paths(ed)?;
    let pattern = super::replace::read_regexp(ed, "Search marked files (regexp)")?;
    if pattern.is_empty() {
        return Err(CmdError::user("Empty search pattern"));
    }
    let re = super::replace::line_regex(ed, &pattern)?;
    super::project::search_files(ed, paths, &pattern, re)
}

fn replace(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let paths = search_paths(ed)?;
    let (from, to, _) =
        super::replace::read_args_symbol_default(ed, "Query replace regexp in marked files")?;
    let re = super::replace::line_regex(ed, &from)?;
    super::project::search_files(ed, paths, &from, re.clone())?;
    super::fileloop::replace_matches(ed, from, to, &re)
}
