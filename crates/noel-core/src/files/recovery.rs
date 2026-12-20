//! A private auto-save directory for each editor, retained after a crash.
//! Other sessions can read its copies, but only the owner can remove them.
//! A user can explicitly reclaim an abandoned copy with recover-this-file.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::buffer::{Buffer, BufferId, BufferKind};
use crate::completion::Table;
use crate::minibuffer::{Completer, HistKind, Require};
use crate::{CmdError, CmdResult, Editor};

use super::{create_private_dir, mangle_path, write_atomic};

pub(crate) struct Session {
    dir: PathBuf,
    // This advisory lock is on our private directory, never a user's file.
    // If the filesystem cannot lock it, retain copies even after recovery.
    _lease: fs::File,
}

impl Drop for Session {
    fn drop(&mut self) {
        // A nonempty session survives the editor, including abnormal exits.
        remove_empty_session(&self.dir);
    }
}

fn remove_empty_session(dir: &Path) {
    let _ = fs::remove_dir(dir.join("info"));
    let _ = fs::remove_dir(dir);
}

fn root(ed: &Editor) -> Option<PathBuf> {
    Some(ed.options.paths.state_dir.as_ref()?.join("auto-save"))
}

fn session<'a>(ed: &'a Editor, root: &Path) -> io::Result<&'a Session> {
    if let Some(session) = ed.recovery.get() {
        return Ok(session);
    }
    create_private_dir(root)?;
    let dir = tempfile::Builder::new()
        .prefix("session-")
        .tempdir_in(root)?;
    create_private_dir(dir.path())?;
    let lease = fs::File::open(dir.path())?;
    let _ = lease.try_lock();
    Ok(ed.recovery.get_or_init(|| Session {
        dir: dir.keep(),
        _lease: lease,
    }))
}

/// Scratch and user-created text buffers have no file name. Only include
/// them on a crash. Never persist the minibuffer, logs or process output.
pub(super) fn eligible(buf: &Buffer) -> bool {
    buf.file.is_some()
        || buf.kind == BufferKind::Scratch
        || (buf.kind == BufferKind::Special
            && buf.mode == crate::Mode::Text
            && !buf.name.starts_with([' ', '*']))
}

fn key(buf: &Buffer) -> String {
    if let Some(f) = &buf.file {
        return mangle_path(&f.truename);
    }
    use sha2::{Digest, Sha256};
    format!("buffer-{:x}", Sha256::digest(buf.name.as_bytes()))
}

pub(super) fn destination(ed: &Editor, b: BufferId) -> io::Result<Option<PathBuf>> {
    let Some(root) = root(ed) else {
        return Ok(None);
    };
    let buf = ed.buf(b);
    if !eligible(buf) {
        return Ok(None);
    }
    Ok(Some(session(ed, &root)?.dir.join(key(buf))))
}

fn info_path(path: &Path) -> PathBuf {
    path.parent()
        .unwrap()
        .join("info")
        .join(path.file_name().unwrap())
}

fn nanos(time: SystemTime) -> String {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    }
    .to_string()
}

pub(super) fn write_info(buf: &Buffer, path: &Path) -> io::Result<()> {
    let file = buf.file.as_ref();
    let source = file.map(|f| f.path.as_path());
    let info = serde_json::json!({
        "session": path.parent().unwrap().file_name().unwrap().to_string_lossy(),
        "buffer": buf.name,
        "path": source.map(Path::to_string_lossy),
        "path_bytes": source.filter(|p| p.to_str().is_none()).map(|p| p.as_os_str().as_encoded_bytes()),
        "original_mtime_ns": file.and_then(|f| f.mtime).map(nanos),
        "original_size": file.map(|f| f.size),
        "saved_at_ns": nanos(SystemTime::now()),
    });
    let info_file = info_path(path);
    create_private_dir(info_file.parent().unwrap())?;
    write_atomic(
        &info_file,
        &serde_json::to_vec(&info)?,
        super::Atomic::Private,
    )
}

pub(super) fn remove(path: &Path) {
    if fs::remove_file(path).is_ok() {
        let _ = fs::remove_file(info_path(path));
    }
}

struct Copy {
    path: PathBuf,
    saved: SystemTime,
    size: u64,
    legacy: bool,
}

impl Copy {
    fn description(&self) -> String {
        let session = if self.legacy {
            "legacy".into()
        } else {
            self.path
                .parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
        };
        let age = self.saved.elapsed().unwrap_or_default().as_secs();
        format!("{session}, {} bytes, {age}s ago", self.size)
    }

    // The original is redundant after this editor has made its own durable
    // copy. A live session can still replace its file at any moment.
    fn reclaim(&self) {
        let dir = self.path.parent().unwrap();
        let Ok(lease) = fs::File::open(dir) else {
            return;
        };
        if lease.try_lock().is_err()
            || super::file_stamp(&self.path) != Some((self.saved, self.size))
        {
            return;
        }
        if self.legacy {
            let _ = fs::remove_file(&self.path);
        } else {
            remove(&self.path);
            remove_empty_session(dir);
        }
    }
}

/// The data file is authoritative. A crash before the optional metadata
/// reaches disk must not conceal the text. Ignore symlinks in the store.
fn copies(ed: &Editor, b: BufferId) -> Vec<Copy> {
    let mut found = Vec::new();
    let Some(root) = root(ed) else { return found };
    let Ok(entries) = fs::read_dir(&root) else {
        return found;
    };
    let buf = ed.buf(b);
    let mut names = vec![key(buf)];
    if let Some(file) = &buf.file
        && file.path != file.truename
    {
        names.push(mangle_path(&file.path));
    }
    let mut collect = |dir: &Path, legacy: bool| {
        for name in &names {
            let path = dir.join(name);
            if let Ok(meta) = fs::symlink_metadata(&path)
                && meta.is_file()
                && let Ok(saved) = meta.modified()
            {
                found.push(Copy {
                    path,
                    saved,
                    size: meta.len(),
                    legacy,
                });
            }
        }
    };
    if buf.file.is_some() {
        collect(&root, true);
    }
    for entry in entries.flatten() {
        if entry
            .file_name()
            .as_encoded_bytes()
            .starts_with(b"session-")
            && entry.file_type().is_ok_and(|t| t.is_dir())
        {
            collect(&entry.path(), false);
        }
    }
    found.sort_by(|a, b| b.saved.cmp(&a.saved).then(a.path.cmp(&b.path)));
    found
}

pub(super) fn newer(ed: &Editor, b: BufferId) -> bool {
    let modified = ed.buf(b).file.as_ref().and_then(|f| f.mtime);
    copies(ed, b)
        .first()
        .is_some_and(|c| modified.is_none_or(|m| c.saved > m))
}

pub(crate) fn recover(ed: &mut Editor, b: BufferId) -> CmdResult {
    if !eligible(ed.buf(b)) {
        return Err(CmdError::user("This buffer is not visiting a file"));
    }
    let versions = copies(ed, b);
    if versions.is_empty() {
        return Err(CmdError::user(if ed.buf(b).file.is_some() {
            "Auto-save file not current"
        } else {
            "This buffer is not visiting a file"
        }));
    }
    let index = if versions.len() == 1 {
        0
    } else {
        let names: Vec<_> = (1..=versions.len()).map(|i| i.to_string()).collect();
        let annotations = names
            .iter()
            .cloned()
            .zip(versions.iter().map(|v| format!("  {}", v.description())))
            .collect();
        let choice = ed.completing_read_with(
            &format!(
                "Recover version (1-{}, newest first, TAB lists copies): ",
                versions.len()
            ),
            Completer {
                table: Table::List(names),
                annotations,
                require: Require::Yes,
            },
            "",
            HistKind::Minibuffer,
            vec!["1".into()],
        )?;
        choice
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .filter(|&n| n < versions.len())
            .ok_or_else(|| CmdError::user("Invalid version"))?
    };
    let chosen = &versions[index];
    let q = format!("Recover auto save file {}?", chosen.path.display());
    if !ed.yes_or_no_p(&q)? {
        return Err(CmdError::user("Recover-file canceled"));
    }
    if super::file_stamp(&chosen.path) != Some((chosen.saved, chosen.size)) {
        return Err(CmdError::user("Auto-save file changed during recovery"));
    }
    super::revert_buffer_from_auto_save(ed, b, &chosen.path)?;
    ed.buf_mut(b).text.set_point(0);
    // Record only our own path in the buffer. Ordinary save, undo or kill
    // can then never remove another editor's copy.
    if ed.buf(b).auto_save.file.as_ref() != Some(&chosen.path) {
        super::auto_save_buffer(ed, b)?;
        if ed.get::<crate::settings::s::DeleteAutoSaveFiles>() {
            chosen.reclaim();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{auto_save_buffer, emergency_auto_save};
    use crate::testing::Harness;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::time::Duration;

    // The Emacs harness has neither multiple processes sharing a state
    // directory nor Noel's recovery files.
    fn another(original: &Harness, file: &str) -> Harness {
        let mut h = Harness::new();
        h.ed.options.paths.state_dir = original.ed.options.paths.state_dir.clone();
        h.ed.visit_startup_file(&original.dir.path().join(file), None)
            .unwrap();
        h
    }

    #[test]
    fn saving_after_another_editor_crashes_preserves_its_version() {
        let mut a = Harness::new().file("a.txt", "base\n").keys("AAA");
        symlink("a.txt", a.dir.path().join("alias")).unwrap();
        let mut b = another(&a, "alias").keys("BBB");
        let id = a.ed.current;
        auto_save_buffer(&mut a.ed, id).unwrap();
        emergency_auto_save(&mut b.ed);
        let first = a.ed.cur().auto_save.file.clone().unwrap();
        let second = b.ed.cur().auto_save.file.clone().unwrap();
        assert_ne!(first.parent(), second.parent());
        assert_eq!(first.file_name(), second.file_name());
        assert_eq!(
            fs::metadata(second.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&second).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let info: serde_json::Value =
            serde_json::from_slice(&fs::read(info_path(&second)).unwrap()).unwrap();
        assert_eq!(info["path"], a.dir.path().join("alias").to_str().unwrap());
        assert_eq!(
            info["session"],
            second
                .parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
        );
        assert_eq!(info["original_size"], 5);
        assert!(info["saved_at_ns"].is_string() && info["original_mtime_ns"].is_string());
        drop(b);
        // A later save makes B's copy older than the visited file.
        a.type_keys("C-x C-s");
        assert!(!first.exists());
        assert_eq!(fs::read_to_string(&second).unwrap(), "BBBbase\n");
        let h = another(&a, "a.txt").keys("M-x recover-this-file RET yes RET");
        assert_eq!(h.text(), "BBBbase\n");
        assert_eq!(a.text(), "AAAbase\n");
    }

    #[test]
    fn choose_an_older_copy_without_taking_it_from_a_live_session() {
        let mut a = Harness::new().file("a.txt", "base\n").keys("AAA");
        let mut b = another(&a, "a.txt").keys("BBB");
        emergency_auto_save(&mut a.ed);
        emergency_auto_save(&mut b.ed);
        let older = a.ed.cur().auto_save.file.clone().unwrap();
        let newer = b.ed.cur().auto_save.file.clone().unwrap();
        fs::File::options()
            .write(true)
            .open(&older)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(120))
            .unwrap();
        let c = another(&a, "a.txt").keys("M-x recover-this-file RET 2 RET yes RET C-x C-s");
        assert_eq!(c.text(), "AAAbase\n");
        assert_eq!(fs::read_to_string(&older).unwrap(), "AAAbase\n");
        assert_eq!(fs::read_to_string(&newer).unwrap(), "BBBbase\n");
        assert!(copies(&c.ed, c.ed.current).len() == 2);
    }

    #[test]
    fn legacy_copy_is_discoverable() {
        let mut h = Harness::new().file("a.txt", "base\n");
        let dir = root(&h.ed).unwrap();
        fs::create_dir_all(&dir).unwrap();
        let old = dir.join(mangle_path(&h.dir.path().join("a.txt")));
        fs::write(&old, "legacy\n").unwrap();
        h.type_keys("M-x recover-this-file RET yes RET");
        assert_eq!(h.text(), "legacy\n");
        assert_ne!(h.ed.cur().auto_save.file.as_ref(), Some(&old));
    }

    #[test]
    fn emergency_text_recovery_never_copies_the_minibuffer() {
        let mut h = Harness::new().keys("scratch C-x b notes RET draft");
        let mini = h.ed.minibuffer;
        assert!(!eligible(h.ed.buf(mini)));
        assert!(!eligible(h.ed.buf(h.ed.messages)));
        emergency_auto_save(&mut h.ed);
        let mut h = h.restart().keys("M-x recover-this-file RET yes RET");
        assert_eq!(h.text(), "scratch");
        h.type_keys("C-x b notes RET M-x recover-this-file RET yes RET");
        assert_eq!(h.text(), "draft");
    }
}
