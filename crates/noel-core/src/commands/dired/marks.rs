//! Ordinary marks and deletion flags are independent selections.
use super::{Listing, Row, current, listing, move_lines};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::{kill, replace};
use crate::editor::Editor;
use std::os::unix::fs::MetadataExt;

pub(super) fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "dired-mark",
            mark,
            n,
            "&optional ARG",
            "Mark the file at point and move down a line.\nWith a numeric argument, mark that many files."
        ),
        cmd!(
            "dired-flag-file-deletion",
            flag,
            n,
            "&optional ARG",
            "Flag this file for deletion and move down a line."
        ),
        cmd!(
            "dired-unmark",
            unmark,
            n,
            "&optional ARG",
            "Remove the mark on this line and move down."
        ),
        cmd!(
            "dired-unmark-backward",
            back,
            n,
            "&optional ARG",
            "Move up a line and remove its mark."
        ),
        cmd!(
            "dired-unmark-all-files",
            unmark_files,
            n,
            "MARK &optional ARG",
            "Remove MARK from every file.  RET removes all marks."
        ),
        cmd!(
            "dired-unmark-all-marks",
            clear,
            n,
            "",
            "Remove all marks and deletion flags."
        ),
        cmd!(
            "dired-toggle-marks",
            toggle,
            n,
            "",
            "Exchange marked and unmarked files, leaving deletion flags alone."
        ),
        cmd!(
            "dired-mark-directories",
            directories,
            n,
            "&optional ARG",
            "Mark all directories except . and .., or unmark with a prefix."
        ),
        cmd!(
            "dired-mark-symlinks",
            symlinks,
            n,
            "&optional ARG",
            "Mark symbolic links, or unmark with a prefix."
        ),
        cmd!(
            "dired-mark-executables",
            executables,
            n,
            "&optional ARG",
            "Mark executable files, or unmark with a prefix."
        ),
        cmd!(
            "dired-mark-files-regexp",
            regexp,
            n,
            "REGEXP &optional ARG",
            "Mark files whose names match REGEXP, or unmark with a prefix."
        ),
        cmd!(
            "dired-flag-files-regexp",
            flag_regexp,
            n,
            "REGEXP",
            "Flag names matching REGEXP for deletion."
        ),
        cmd!(
            "dired-flag-backup-files",
            backup,
            n,
            "&optional ARG",
            "Flag backup files for deletion."
        ),
        cmd!(
            "dired-flag-auto-save-files",
            auto_save,
            n,
            "&optional ARG",
            "Flag auto-save files for deletion."
        ),
        cmd!(
            "dired-number-of-marked-files",
            count,
            n,
            "",
            "Show the number and total size of marked files."
        ),
        cmd!(
            "dired-next-marked-file",
            next,
            n,
            "ARG",
            "Move to the next marked file."
        ),
        cmd!(
            "dired-prev-marked-file",
            prev,
            n,
            "ARG",
            "Move to the previous marked file."
        ),
        cmd!(
            "dired-do-kill-lines",
            omit,
            n,
            "&optional ARG",
            "Remove marked lines from the listing.  Type g to show them again."
        ),
        cmd!(
            "dired-copy-filename-as-kill",
            copy_names,
            n,
            "&optional ARG",
            "Copy the marked file names to the kill ring.\nWith a zero argument, copy absolute names."
        ),
    ]
}

fn range(d: &Listing, pos: usize, n: i64) -> std::ops::Range<usize> {
    let len = d.rows.len();
    let line = d.line(pos);
    let end = line.saturating_add_signed(n as isize);
    let index = |l: usize| l.saturating_sub(1).min(len);
    index(line.min(end))..index(line.max(end))
}

fn change(ed: &mut Editor, n: i64, c: char) -> CmdResult {
    let d = listing(ed)?;
    let region = ed.region_active() && n == 1;
    let rows = if region {
        let r = ed.region_or_error()?;
        let start = d.line(r.start).saturating_sub(1);
        start..d.rows.partition_point(|row| row.start < r.end)
    } else {
        range(d, ed.point(), n)
    };
    let changes: Vec<_> = rows
        .filter(|&i| !d.rows[i].dot() || c == ' ')
        .map(|i| (i, c))
        .collect();
    Listing::mark(ed, &changes);
    if region { Ok(()) } else { move_lines(ed, n) }
}
fn mark(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    change(ed, a.count(), '*')
}
fn flag(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    change(ed, a.count(), 'D')
}
fn unmark(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    change(ed, a.count(), ' ')
}
fn back(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    change(ed, a.count().saturating_neg(), ' ')
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}
fn clear(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let changes: Vec<_> = listing(ed)?
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.mark != ' ')
        .map(|(i, _)| (i, ' '))
        .collect();
    Listing::mark(ed, &changes);
    let n = changes.len();
    ed.message(format!("{n} mark{} removed", plural(n)));
    Ok(())
}
fn toggle(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let changes: Vec<_> = listing(ed)?
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.dot() && r.mark != 'D')
        .map(|(i, r)| (i, if r.mark == '*' { ' ' } else { '*' }))
        .collect();
    Listing::mark(ed, &changes);
    Ok(())
}

fn matching(
    ed: &mut Editor,
    a: PrefixArg,
    c: char,
    desc: &str,
    test: impl Fn(&Row) -> bool,
) -> CmdResult {
    let c = if a.is_none() { c } else { ' ' };
    let changes: Vec<_> = listing(ed)?
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.dot() && test(r))
        .map(|(i, _)| (i, c))
        .collect();
    let n = changes.len();
    Listing::mark(ed, &changes);
    let action = match c {
        'D' => "flagged",
        ' ' => "unmarked",
        _ => "marked",
    };
    ed.message(format!("{n} {desc}file{} {action}", plural(n)));
    Ok(())
}

fn directories(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    matching(ed, a, '*', "directory ", |r| r.meta.is_dir())
}
fn symlinks(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    matching(ed, a, '*', "symlink ", |r| r.meta.is_symlink())
}
fn executables(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    matching(ed, a, '*', "executable ", |r| {
        r.meta.is_file() && r.meta.mode() & 0o111 != 0
    })
}
fn backup(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    matching(ed, a, 'D', "backup ", |r| {
        r.name.to_string_lossy().ends_with('~')
    })
}
fn auto_save(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    matching(ed, a, 'D', "auto-save ", |r| {
        let name = r.name.to_string_lossy();
        name.len() > 2 && name.starts_with('#') && name.ends_with('#')
    })
}

fn pattern(ed: &mut Editor, a: PrefixArg, c: char) -> CmdResult {
    listing(ed)?;
    let prompt = if c == 'D' {
        "Flag for deletion (regexp)"
    } else {
        "Mark files (regexp)"
    };
    let re = replace::read_regexp(ed, prompt)?;
    let re = replace::line_regex(ed, &re)?;
    matching(ed, a, c, "", |r| {
        let t = noel_text::Text::from_str(&r.name.to_string_lossy());
        t.search_forward(&re, 0, t.len()).is_some()
    })
}
fn regexp(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    pattern(ed, a, '*')
}
fn flag_regexp(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    pattern(ed, PrefixArg::None, 'D')
}

fn count(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let mut n = 0;
    let mut bytes = 0u64;
    for r in &listing(ed)?.rows {
        if r.mark == '*' {
            n += 1;
            bytes = bytes.saturating_add(r.meta.len());
        }
    }
    if n == 0 {
        ed.message("No marked files");
        return Ok(());
    }
    ed.message(format!(
        "{n} marked file{} ({} total size)",
        plural(n),
        super::listing::human(bytes, true)
    ));
    Ok(())
}

fn marked(ed: &mut Editor, n: i64) -> CmdResult {
    let d = listing(ed)?;
    let positions: Vec<_> = d
        .rows
        .iter()
        .filter(|r| r.mark != ' ')
        .map(|r| r.filename.start)
        .collect();
    if positions.is_empty() {
        return Err(CmdError::user("No next marked file"));
    }
    if n == 0 {
        return Ok(());
    }
    let line = d.line(ed.point());
    // On wraparound the search restarts with the full count. There
    // must be that many distinct marked files in the listing.
    let len = positions.len();
    let count = n.unsigned_abs() as usize;
    if count > len {
        return Err(CmdError::user("No next marked file"));
    }
    let (index, wrapped) = if n > 0 {
        let start = positions.partition_point(|&p| d.line(p) <= line);
        if count <= len - start {
            (start + count - 1, false)
        } else {
            (count - 1, true)
        }
    } else {
        let end = positions.partition_point(|&p| d.line(p) < line);
        if count <= end {
            (end - count, false)
        } else {
            (len - count, true)
        }
    };
    ed.set_point(positions[index]);
    if wrapped {
        ed.message("(Wraparound for next marked file)");
    }
    Ok(())
}
fn next(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    marked(ed, a.count())
}
fn prev(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    marked(ed, a.count().saturating_neg())
}

/// A numeric prefix selects consecutive files. A nonnumeric prefix
/// (C-u or bare M--) selects just this file. Otherwise use * marks,
/// falling back to point unless told not to.
pub(super) fn selected(ed: &Editor, arg: PrefixArg, point: bool) -> Result<Vec<usize>, CmdError> {
    let d = listing(ed)?;
    if arg.is_num() {
        return Ok(range(d, ed.point(), arg.count()).collect());
    }
    if arg.is_none() {
        let marked: Vec<_> = d
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| (r.mark == '*').then_some(i))
            .collect();
        if !point || !marked.is_empty() {
            return Ok(marked);
        }
    }
    current(ed)?;
    Ok(vec![d.line(ed.point()) - 1])
}

fn copy_names(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    let d = listing(ed)?;
    let names = selected(ed, PrefixArg::None, true)?
        .into_iter()
        .map(|i| {
            let name = &d.rows[i].name;
            if a.count() == 0 {
                d.dir.join(name).to_string_lossy().into_owned()
            } else {
                name.to_string_lossy().into_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    kill::kill_new(ed, names.clone(), false);
    ed.message(names);
    Ok(())
}

fn omit(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let arg = if arg.is_raw() {
        PrefixArg::Num(arg.count())
    } else {
        arg
    };
    let selected = selected(ed, arg, false)?;
    let mut d = listing(ed)?.clone();
    let mut i = 0;
    d.rows.retain(|_| {
        let keep = selected.binary_search(&i).is_err();
        i += 1;
        keep
    });
    d.replace(ed, ed.current);
    let n = selected.len();
    ed.message(format!("Killed {n} line{}.", plural(n)));
    Ok(())
}

fn unmark_files(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    listing(ed)?;
    let key = ed.read_key(Some("Remove marks (RET means all): "))?;
    if key == crate::key::Key::ctrl('g') {
        return Err(CmdError::Quit);
    }
    let mark = match key.code {
        crate::key::KeyCode::Ret => None,
        crate::key::KeyCode::Char(c) if key.mods.is_empty() => Some(c),
        _ => return Err(CmdError::user("Non-character input-event")),
    };
    let chosen: Vec<_> = listing(ed)?
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.mark != ' ' && mark.is_none_or(|c| c == r.mark))
        .map(|(i, r)| (i, super::listing::quoted(&r.name)))
        .collect();
    let mut changes = Vec::new();
    for (i, name) in chosen {
        if arg.is_none() || ed.y_or_n_p(&format!("Unmark {name}?"))? {
            changes.push((i, ' '));
        }
    }
    Listing::mark(ed, &changes);
    let n = changes.len();
    ed.message(format!("{n} mark{} removed", plural(n)));
    Ok(())
}
