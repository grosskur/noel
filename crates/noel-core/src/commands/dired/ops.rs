//! Dired file operations. Resolve marks to owned paths before entering
//! the minibuffer, then check the identities again after confirmation.
use std::fs::{self, Metadata, Permissions};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use super::listing::quoted;
use super::{listing, marks, refresh, select};
use crate::buffer::{BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::minibuffer::HistKind;

pub(super) fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "dired-create-directory",
            mkdir,
            n,
            "DIRECTORY",
            "Create a directory and show it in this listing."
        ),
        cmd!(
            "dired-do-copy",
            copy,
            n,
            "&optional ARG",
            "Copy marked files, or the current file if none are marked."
        ),
        cmd!(
            "dired-do-rename",
            rename,
            n,
            "&optional ARG",
            "Rename this file or move marked files into a directory."
        ),
        cmd!(
            "dired-do-hardlink",
            hardlink,
            n,
            "&optional ARG",
            "Make hard links to marked files."
        ),
        cmd!(
            "dired-do-symlink",
            link,
            n,
            "&optional ARG",
            "Make symbolic links to marked files."
        ),
        cmd!(
            "dired-do-relsymlink",
            relative,
            n,
            "&optional ARG",
            "Make relative symbolic links to marked files."
        ),
        cmd!(
            "dired-do-delete",
            delete,
            n,
            "&optional ARG",
            "Delete marked files, or this file if none are marked, after confirmation."
        ),
        cmd!(
            "dired-do-flagged-delete",
            flagged,
            n,
            "",
            "Delete files flagged with D after confirmation."
        ),
        cmd!(
            "dired-do-chmod",
            chmod,
            n,
            "&optional ARG",
            "Change the permissions of marked files using an octal mode."
        ),
    ]
}

struct Source {
    path: PathBuf,
    meta: Metadata,
}

impl Source {
    fn check(&self) -> CmdResult {
        verify(&self.path, Some(&self.meta))
    }
    fn name(&self) -> String {
        quoted(self.path.file_name().unwrap())
    }
}

/// A replaced file, a changed link target or a newly occupied destination
/// invalidates the operation the user just approved.
fn verify(path: &Path, expected: Option<&Metadata>) -> CmdResult {
    let found = metadata(path)?;
    let stamp = |m: &Metadata| {
        (
            m.dev(),
            m.ino(),
            m.ctime(),
            m.ctime_nsec(),
            m.len(),
            m.mtime(),
            m.mtime_nsec(),
        )
    };
    if found.as_ref().map(stamp) != expected.map(stamp) {
        return Err(CmdError::user(format!(
            "File changed on disk: {}.  Type g to refresh",
            quoted(path.as_os_str())
        )));
    }
    Ok(())
}
fn metadata(path: &Path) -> io::Result<Option<Metadata>> {
    match path.symlink_metadata() {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn sources(ed: &Editor, arg: PrefixArg, flags: bool) -> Result<Vec<Source>, CmdError> {
    let d = listing(ed)?;
    let indices = if flags {
        d.rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| (r.mark == 'D').then_some(i))
            .collect()
    } else {
        marks::selected(ed, arg, true)?
    };
    if indices.is_empty() {
        return Err(CmdError::user(if flags {
            "No deletions requested"
        } else {
            "No files specified"
        }));
    }
    indices
        .into_iter()
        .map(|i| {
            let row = &d.rows[i];
            if row.dot() {
                return Err(CmdError::user("Cannot operate on . or .."));
            }
            Ok(Source {
                path: d.dir.join(&row.name),
                meta: row.meta.clone(),
            })
        })
        .collect()
}

fn describe(sources: &[Source]) -> String {
    if sources.len() == 1 {
        return sources[0].name();
    }
    format!("{} files", sources.len())
}

/// Refresh all affected directories even after a partially completed command.
/// Each write finishes on the command thread. Only reads may outlive C-g.
fn finish(ed: &mut Editor, dirs: &[PathBuf], result: CmdResult) -> CmdResult {
    let mut status = result;
    for b in ed.buffer_list.clone() {
        let buf = ed.buf(b);
        if buf.mode == Mode::Dired
            && dirs.contains(&buf.default_directory)
            && let Err(err) = refresh(ed, b)
            && status.is_ok()
        {
            status = Err(err);
        }
    }
    status
}

fn mkdir(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let dir = listing(ed)?.dir.clone();
    let path = ed.read_file_name("Create directory: ", None, None, false, None)?;
    if path.try_exists()? {
        return Err(CmdError::user("File exists"));
    }
    super::check_directory(ed, &path)?;
    fs::create_dir_all(&path)?;
    finish(
        ed,
        &[dir, path.parent().unwrap_or(&path).to_path_buf()],
        Ok(()),
    )?;
    let _ = select(ed, &path);
    Ok(())
}

fn remove(ed: &mut Editor, arg: PrefixArg, flags: bool) -> CmdResult {
    let dir = listing(ed)?.dir.clone();
    let items = sources(ed, arg, flags)?;
    let names = items
        .iter()
        .map(Source::name)
        .collect::<Vec<_>>()
        .join(", ");
    if !ed.yes_or_no_p(&format!("Delete {names}?"))? {
        return Err(CmdError::user("No deletions performed"));
    }
    let mut recursive = Vec::new();
    for item in &items {
        item.check()?;
        let recurse = item.meta.is_dir() && fs::read_dir(&item.path)?.next().transpose()?.is_some();
        if recurse
            && !ed.yes_or_no_p(&format!(
                "Recursively delete {} and all its contents?",
                item.name()
            ))?
        {
            return Err(CmdError::user("No deletions performed"));
        }
        recursive.push(recurse);
    }
    let result = items
        .iter()
        .zip(recursive)
        .try_for_each(|(item, recurse)| -> CmdResult {
            ed.check_quit()?;
            item.check()?;
            if recurse {
                fs::remove_dir_all(&item.path)?;
            } else if item.meta.is_dir() {
                fs::remove_dir(&item.path)?;
            } else {
                fs::remove_file(&item.path)?;
            }
            Ok(())
        });
    finish(ed, &[dir], result)?;
    ed.message("Deleting...done");
    Ok(())
}
fn delete(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    remove(ed, a, false)
}
fn flagged(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    remove(ed, a, true)
}

fn chmod(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    let dir = listing(ed)?.dir.clone();
    let items = sources(ed, a, false)?;
    let arg = ed.read_string(
        &format!("Change mode on {} to: ", describe(&items)),
        None,
        HistKind::Minibuffer,
    )?;
    let mode = u32::from_str_radix(&arg, 8)
        .ok()
        .filter(|m| *m <= 0o7777)
        .ok_or_else(|| CmdError::user("Expected octal file mode"))?;
    let result = items.iter().try_for_each(|item| -> CmdResult {
        ed.check_quit()?;
        if item.meta.is_symlink() {
            return Err(CmdError::user("Cannot change mode on a symbolic link"));
        }
        item.check()?;
        fs::set_permissions(&item.path, Permissions::from_mode(mode))?;
        Ok(())
    });
    finish(ed, &[dir], result)
}

#[derive(Clone, Copy, PartialEq)]
enum Operation {
    Copy,
    Move,
    Hardlink,
    Symlink,
    Relative,
}

impl Operation {
    fn label(self) -> &'static str {
        match self {
            Self::Copy => "Copy",
            Self::Move => "Move",
            Self::Hardlink => "Hardlink",
            Self::Symlink => "Symlink",
            Self::Relative => "Relative symlink",
        }
    }
}

/// Declining an overwrite skips this file. Keep a record after the
/// minibuffer moves on to the next question.
fn log_skipped(ed: &mut Editor, action: &str, skipped: &[String], total: usize) {
    let name = "*Dired log*";
    let b = ed
        .find_buffer(name)
        .filter(|&b| ed.buf(b).mode == Mode::Special && !ed.buf(b).is_file_buffer())
        .unwrap_or_else(|| ed.create_buffer(name, BufferKind::Special, Mode::Special));
    let n = skipped.len();
    let text = format!(
        "{}\tBuffer ‘{}’\n{}\n{action}: {n} of {total} file{} failed\n\x0c\n",
        crate::display::modeline::current_time_string(),
        ed.cur().name,
        skipped.join("\n"),
        if total == 1 { "" } else { "s" },
    );
    ed.buf_mut(b).with_writable(|t| {
        t.widen();
        t.insert(t.len(), &text).expect("writable Dired log");
        t.set_point(t.len());
    });
    ed.message(if total == 1 {
        skipped[0].clone()
    } else {
        format!("{action}: {n} of {total} files failed")
    });
}

fn transfer(ed: &mut Editor, arg: PrefixArg, op: Operation) -> CmdResult {
    let dir = listing(ed)?.dir.clone();
    let items = sources(ed, arg, false)?;
    let action = op.label();
    let prompt = format!("{action} {} to: ", describe(&items));
    let path = ed.read_file_name(&prompt, None, None, false, None)?;
    let directory = path.is_dir();
    if items.len() > 1 && !directory {
        return Err(CmdError::user("Target must be a directory"));
    }
    let parent = if directory {
        &path
    } else {
        path.parent()
            .ok_or_else(|| CmdError::user("Invalid destination"))?
    };
    let parent = parent.canonicalize()?;
    super::check_directory(ed, &parent)?;
    let mut plan = Vec::new();
    let mut skipped = Vec::new();
    for item in &items {
        item.check()?;
        let name = if directory {
            item.path.file_name()
        } else {
            path.file_name()
        }
        .ok_or_else(|| CmdError::user("Missing file name"))?;
        let dest = parent.join(name);
        if item.meta.is_dir()
            && matches!(op, Operation::Copy | Operation::Move)
            && parent.starts_with(item.path.canonicalize()?)
        {
            return Err(CmdError::user("Destination is inside the source directory"));
        }
        let existing = metadata(&dest)?;
        if let Some(m) = &existing {
            if (m.dev(), m.ino()) == (item.meta.dev(), item.meta.ino()) {
                return Err(CmdError::user("Input and output files are the same"));
            }
            if !m.is_file()
                || item.meta.is_dir()
                || !matches!(op, Operation::Move | Operation::Copy)
            {
                return Err(CmdError::user("Destination already exists"));
            }
        }
        if crate::files::find_file_buffer(ed, &dest).is_some() {
            return Err(CmdError::user(format!(
                "A buffer already visits {}",
                dest.display()
            )));
        }
        if existing.is_some()
            && !ed.y_or_n_p(&format!("Overwrite ‘{}’?", quoted(dest.as_os_str())))?
        {
            let from = quoted(item.path.as_os_str());
            let to = quoted(dest.as_os_str());
            skipped.push(format!(
                "{action}: ‘{from}’ to ‘{to}’ failed:\n(file-already-exists File already exists {to})\n"
            ));
            continue;
        }
        plan.push((item, dest, existing));
    }
    let result = plan
        .iter()
        .try_for_each(|(item, dest, existing)| -> CmdResult {
            ed.check_quit()?;
            item.check()?;
            verify(dest, existing.as_ref())?;
            match op {
                Operation::Copy => copy_file(ed, item, dest, existing.as_ref())?,
                Operation::Move => {
                    move_file(&item.path, dest, existing.is_some())?;
                    moved(ed, &item.path, dest)?;
                }
                Operation::Hardlink => fs::hard_link(&item.path, dest)?,
                Operation::Symlink => symlink(&item.path, dest)?,
                Operation::Relative => symlink(relative_name(&item.path, &parent), dest)?,
            }
            Ok(())
        });
    finish(ed, &[dir, parent], result)?;
    if let [(_, dest, _)] = plan.as_slice() {
        let _ = select(ed, dest);
    }
    if !skipped.is_empty() {
        log_skipped(ed, action, &skipped, items.len());
        return Ok(());
    }
    let n = plan.len();
    ed.message(format!(
        "{action}: {n} file{} done",
        if n == 1 { "" } else { "s" }
    ));
    Ok(())
}

fn relative_name(path: &Path, dir: &Path) -> PathBuf {
    let common = path.ancestors().find(|p| dir.starts_with(p)).unwrap();
    let mut result = PathBuf::new();
    for _ in dir.strip_prefix(common).unwrap().components() {
        result.push("..");
    }
    let tail = path.strip_prefix(common).unwrap();
    if !tail.as_os_str().is_empty() {
        result.push(tail);
    } else if result.as_os_str().is_empty() {
        result.push(".");
    }
    result
}

/// A directory rename also moves all visited children. Keep buffers, their
/// undo lists and recovery data attached to the same files.
fn moved(ed: &mut Editor, old: &Path, new: &Path) -> CmdResult {
    for b in ed.buffer_list.clone() {
        if let Some(file) = &ed.buf(b).file
            && let Ok(rel) = file.path.strip_prefix(old)
        {
            let path = if rel.as_os_str().is_empty() {
                new.to_owned()
            } else {
                new.join(rel)
            };
            crate::commands::files::renamed(ed, b, &path)?;
        } else if ed.buf(b).mode == Mode::Dired
            && let Ok(rel) = ed.buf(b).default_directory.strip_prefix(old)
        {
            let dir = if rel.as_os_str().is_empty() {
                new.to_owned()
            } else {
                new.join(rel)
            };
            if rel.as_os_str().is_empty()
                && let Some(base) = new.file_name()
                && ed.buf(b).name != base.to_string_lossy()
            {
                ed.buf_mut(b).name = ed.generate_new_buffer_name(&base.to_string_lossy());
            }
            let buf = ed.buf_mut(b);
            buf.default_directory = dir.clone();
            buf.dired.as_mut().unwrap().dir = dir;
            refresh(ed, b)?;
        }
    }
    Ok(())
}

fn move_file(from: &Path, to: &Path, overwrite: bool) -> io::Result<()> {
    if overwrite {
        return fs::rename(from, to);
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let a = CString::new(from.as_os_str().as_bytes())?;
        let b = CString::new(to.as_os_str().as_bytes())?;
        // SAFETY: both paths are valid NUL-terminated strings. Require the
        // kernel to refuse a destination created after the existence check.
        let result = unsafe {
            #[cfg(target_os = "linux")]
            {
                libc::renameat2(
                    libc::AT_FDCWD,
                    a.as_ptr(),
                    libc::AT_FDCWD,
                    b.as_ptr(),
                    libc::RENAME_NOREPLACE,
                )
            }
            #[cfg(target_os = "macos")]
            {
                libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL)
            }
        };
        if result == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        Err(io::Error::other("Exclusive rename unavailable"))
    }
}

/// Stage a copy beside its destination. Cancellation removes only the staged
/// tree. Copy links themselves, including dangling and cyclic links.
fn copy_file(
    ed: &mut Editor,
    item: &Source,
    dest: &Path,
    existing: Option<&Metadata>,
) -> CmdResult {
    let tmp = tempfile::tempdir_in(dest.parent().unwrap())?;
    let staged = tmp.path().join("copy");
    let mut todo = vec![(item.path.clone(), staged.clone())];
    let mut permissions = Vec::new();
    while let Some((src, target)) = todo.pop() {
        ed.check_quit()?;
        let meta = src.symlink_metadata()?;
        if meta.is_symlink() {
            symlink(fs::read_link(&src)?, &target)?;
        } else if meta.is_dir() {
            fs::create_dir(&target)?;
            for entry in fs::read_dir(&src)? {
                ed.check_quit()?;
                let entry = entry?;
                todo.push((entry.path(), target.join(entry.file_name())));
            }
            permissions.push((target, meta.permissions()));
        } else if meta.is_file() {
            // Don't follow a link or block on a FIFO that replaced the
            // source. Check for quit between chunks even for one file.
            let mut input = fs::File::options()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&src)?;
            let opened = input.metadata()?;
            if !opened.is_file() || (opened.dev(), opened.ino()) != (meta.dev(), meta.ino()) {
                return Err(CmdError::user("Copy source changed on disk"));
            }
            let mut output = fs::File::create_new(&target)?;
            const CHUNK: u64 = 1024 * 1024;
            while io::copy(&mut input.by_ref().take(CHUNK), &mut output)? == CHUNK {
                ed.check_quit()?;
            }
            output.set_permissions(Permissions::from_mode(meta.mode() & 0o777))?;
            verify(&src, Some(&meta))?;
        } else {
            return Err(CmdError::user("Cannot copy special file"));
        }
    }
    for (path, perms) in permissions.into_iter().rev() {
        fs::set_permissions(path, perms)?;
    }
    ed.check_quit()?;
    item.check()?;
    verify(dest, existing)?;
    move_file(&staged, dest, existing.is_some())?;
    Ok(())
}

fn copy(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    transfer(ed, a, Operation::Copy)
}
fn rename(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    transfer(ed, a, Operation::Move)
}
fn hardlink(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    transfer(ed, a, Operation::Hardlink)
}
fn link(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    transfer(ed, a, Operation::Symlink)
}
fn relative(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    transfer(ed, a, Operation::Relative)
}
