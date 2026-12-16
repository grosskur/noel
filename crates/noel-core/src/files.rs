//! Files: visiting, saving, detecting outside changes, auto-save and crash
//! recovery (design §17, §22).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use noel_text::{Decoded, FileFormat, Rope, Text, decode, encode};
use sha2::{Digest, Sha256};

use crate::buffer::{BufferId, BufferKind, FileInfo, Mode};
use crate::command::{CmdError, CmdResult};
use crate::editor::Editor;
use crate::settings::s;

/// `abbreviate-file-name`: the home directory becomes `~`.
pub fn abbreviate_file_name(ed: &Editor, path: &Path) -> String {
    let s = path.to_string_lossy().into_owned();
    for home in ed.options.paths.home.iter().chain(&ed.home_truename) {
        let h = home.to_string_lossy();
        let h = h.trim_end_matches('/');
        if !h.is_empty() && h != "/" {
            if s == h {
                return "~".into();
            }
            if let Some(rest) = s.strip_prefix(h)
                && rest.starts_with('/')
            {
                return format!("~{rest}");
            }
        }
    }
    s
}

pub(crate) fn file_stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let m = fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn io_error_text(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => "Permission denied".into(),
        std::io::ErrorKind::NotFound => "No such file or directory".into(),
        _ => {
            let s = e.to_string();
            s.split(" (os error").next().unwrap_or(&s).to_string()
        }
    }
}

/// The name a buffer visiting `path` gets before uniquifying.
fn base_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// ASCII with no ESC, which Emacs's coding detection leaves undecided.
fn is_plain_ascii(s: &str) -> bool {
    s.is_ascii() && !s.contains('\x1b')
}

/// `path` with symbolic links resolved (`file-truename`), also for a file
/// that doesn't exist yet in a directory that does.
pub fn truename(path: &Path) -> PathBuf {
    if let Ok(t) = fs::canonicalize(path) {
        return t;
    }
    match (path.parent().map(fs::canonicalize), path.file_name()) {
        (Some(Ok(dir)), Some(name)) => dir.join(name),
        _ => path.to_path_buf(),
    }
}

/// The file buffer visiting `path`, comparing resolved names.
pub fn find_file_buffer(ed: &Editor, path: &Path) -> Option<BufferId> {
    let truename = truename(path);
    ed.buffer_list.iter().copied().find(|&b| {
        ed.buf(b)
            .file
            .as_ref()
            .is_some_and(|f| f.truename == truename || f.path == path)
    })
}

/// Result of reading a file for visiting.
pub struct Loaded {
    pub decoded: Decoded,
    pub exists: bool,
    pub writable: bool,
    pub stamp: Option<(SystemTime, u64)>,
}

pub fn load_file(path: &Path) -> Result<Loaded, CmdError> {
    match fs::read(path) {
        Ok(bytes) => {
            let writable = fs::OpenOptions::new().append(true).open(path).is_ok();
            Ok(Loaded {
                decoded: decode(&bytes),
                exists: true,
                writable,
                stamp: file_stamp(path),
            })
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Loaded {
            decoded: Decoded {
                text: String::new(),
                format: FileFormat::default(),
                valid_utf8: true,
            },
            exists: false,
            writable: true,
            stamp: None,
        }),
        Err(e) => Err(CmdError::user(format!(
            "Opening input file: {}, {}",
            io_error_text(&e),
            path.display()
        ))),
    }
}

/// Only visiting a new name may turn a missing file into empty text.
pub(crate) fn load_existing(path: &Path) -> Result<Loaded, CmdError> {
    let loaded = load_file(path)?;
    if !loaded.exists {
        return Err(CmdError::user(format!(
            "Opening input file: No such file or directory, {}",
            path.display()
        )));
    }
    Ok(loaded)
}

/// Visits `path` in a new buffer, or returns the buffer already visiting
/// it (`find-file-noselect`). Shows Emacs's messages about the file.
pub fn find_file_noselect(ed: &mut Editor, path: &Path) -> Result<BufferId, CmdError> {
    let path = crate::completion::normalize(path);
    if path.is_dir() {
        let mut p = path.to_string_lossy().into_owned();
        if !p.ends_with('/') {
            p.push('/');
        }
        return Err(CmdError::user(format!(
            "{} is a directory",
            ed.abbreviate(Path::new(&p))
        )));
    }
    if let Some(b) = find_file_buffer(ed, &path) {
        // Another name for a file a buffer visits.
        if let Some(f) = &ed.buf(b).file
            && f.path != path
        {
            let requested = ed.abbreviate(&path);
            let visited = ed.abbreviate(&f.path);
            // Both names of a symlinked home abbreviate to the same ~.
            if requested != visited {
                ed.message(format!("{requested} and {visited} are the same file"));
            }
        }
        verify_visited_on_reuse(ed, b)?;
        return Ok(b);
    }
    // Large files ask first.
    if let Ok(m) = fs::metadata(&path) {
        let limit = ed.get::<s::LargeFileWarningThreshold>() as u64;
        if limit > 0 && m.len() > limit {
            let q = format!(
                "File {} is large ({}), really open?",
                base_name(&path),
                human_size(m.len())
            );
            if !ed.y_or_n_p(&q)? {
                return Err(CmdError::user("Aborted"));
            }
        }
    }
    // With find-file-visit-truename, the buffer visits the file by its
    // true name, symbolic links resolved, but is named as it was asked for.
    let given = path.clone();
    let path = if ed.get::<s::FindFileVisitTruename>() {
        truename(&path)
    } else {
        path
    };
    let loaded = load_file(&path)?;
    let name = uniquified_name(ed, &given);
    let mode = match noel_syntax::detect(&path, &loaded.decoded.text) {
        noel_syntax::Detected::Lang(l) if !ed.options.text_mode_only => Mode::Lang(l),
        _ => Mode::Text,
    };
    let b = ed.create_buffer(&name, BufferKind::File, mode);
    let truename = truename(&path);
    let ascii_only =
        loaded.exists && is_plain_ascii(&loaded.decoded.text) && !loaded.decoded.format.bom;
    {
        let buf = ed.buf_mut(b);
        buf.text.reset(Rope::from_str(&loaded.decoded.text));
        buf.text.set_point(0);
        buf.text.mark_saved();
        buf.file = Some(FileInfo {
            path: path.clone(),
            truename,
            mtime: loaded.stamp.map(|s| s.0),
            size: loaded.stamp.map_or(0, |s| s.1),
            format: loaded.decoded.format,
            ascii_only,
        });
        buf.default_directory = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("/"));
        let read_only = !loaded.writable || !loaded.decoded.valid_utf8;
        buf.text.set_read_only(read_only);
    }
    rename_uniquified(ed, &base_name(&given));
    crate::project::visit(ed, b);
    crate::lsp::visited(ed, b);
    // Messages, as `after-find-file` shows them.
    if !loaded.decoded.valid_utf8 {
        ed.message(format!(
            "{} is not valid UTF-8; opened read-only",
            base_name(&path)
        ));
    } else if auto_save_newer(ed, b) {
        ed.message(format!(
            "{} has auto save data; consider M-x recover-this-file",
            base_name(&path)
        ));
    } else if !loaded.exists {
        if path.parent().is_some_and(|d| !d.is_dir()) {
            ed.message("Use M-x make-directory RET RET to create the directory and its parents");
        } else {
            ed.message("(New file)");
        }
    } else if !loaded.writable {
        ed.message("Note: file is write protected");
    }
    Ok(b)
}

/// Visiting a file that already has a buffer: offer to reread it if it
/// changed on disk.
fn verify_visited_on_reuse(ed: &mut Editor, b: BufferId) -> CmdResult {
    if !changed_on_disk(ed, b) {
        return Ok(());
    }
    let path = ed.buf(b).file.as_ref().unwrap().path.clone();
    let name = base_name(&path);
    let q = if ed.buf(b).is_modified() {
        format!("File {name} changed on disk.  Discard your edits?")
    } else {
        format!("File {name} changed on disk.  Reread from disk?")
    };
    if ed.yes_or_no_p(&q)? {
        revert_buffer_from_file(ed, b)?;
    }
    Ok(())
}

fn human_size(n: u64) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    let mut v = n as f64;
    let mut unit = "B";
    for u in UNITS {
        if v < 1024.0 {
            break;
        }
        v /= 1024.0;
        unit = u;
    }
    if unit == "B" {
        format!("{n}")
    } else {
        format!("{v:.1} {unit}")
    }
}

/// The buffer name for a new buffer visiting `path`, before uniquifying.
fn uniquified_name(ed: &Editor, path: &Path) -> String {
    let base = base_name(path);
    if ed.find_buffer(&base).is_none() {
        return base;
    }
    // Temporarily give it a unique name; `rename_uniquified` fixes all.
    ed.generate_new_buffer_name(&base)
}

/// Renames every file buffer whose file has base name `base` in the
/// `uniquify-buffer-name-style`, with the shortest directory suffixes
/// that differ: `main.go<a>` and `main.go<b>`, or `a/main.go` with
/// `forward`. With nil, names stay as `generate-new-buffer-name` made
/// them, `main.go<2>`.
pub fn rename_uniquified(ed: &mut Editor, base: &str) {
    let style = ed.get::<s::UniquifyBufferNameStyle>();
    if style == "nil" {
        return;
    }
    let group: Vec<BufferId> = ed
        .buffer_list
        .iter()
        .copied()
        .filter(|&b| {
            ed.buf(b)
                .file
                .as_ref()
                .is_some_and(|f| base_name(&f.path) == base)
                && ed.buf(b).uniquify
        })
        .collect();
    if group.len() == 1 {
        let b = group[0];
        if ed.find_buffer(base).is_none_or(|x| x == b) {
            if ed.buf(b).name != base {
                ed.buf_mut(b).name = base.to_string();
            }
            return;
        }
    }
    if group.is_empty() {
        return;
    }
    let dirs: Vec<Vec<String>> = group
        .iter()
        .map(|&b| {
            let p = &ed.buf(b).file.as_ref().unwrap().path;
            p.parent()
                .map(|d| {
                    d.components()
                        .filter_map(|c| c.as_os_str().to_str().map(String::from))
                        .filter(|c| c != "/")
                        .collect()
                })
                .unwrap_or_default()
        })
        .collect();
    // `uniquify-strip-common-suffix`: directories all the files share at
    // the end don't tell them apart.
    let mut dirs = dirs;
    while dirs.len() > 1
        && dirs.iter().all(|d| d.len() > 1)
        && dirs.windows(2).all(|w| w[0].last() == w[1].last())
    {
        for d in dirs.iter_mut() {
            d.pop();
        }
    }
    let mut depth = 1;
    let max = dirs.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let suffix = |d: &Vec<String>, n: usize| -> String {
        let k = d.len().saturating_sub(n);
        d[k..].join("/")
    };
    while depth < max {
        let sufs: Vec<String> = dirs.iter().map(|d| suffix(d, depth)).collect();
        let mut sorted = sufs.clone();
        sorted.sort();
        sorted.dedup();
        if sorted.len() == sufs.len() {
            break;
        }
        depth += 1;
    }
    for (i, &b) in group.iter().enumerate() {
        let s = suffix(&dirs[i], depth);
        ed.buf_mut(b).name = if s.is_empty() {
            base.to_string()
        } else {
            match style.as_str() {
                "forward" => format!("{s}/{base}"),
                "reverse" => {
                    let rev: Vec<&str> = s.split('/').rev().collect();
                    format!("{base}\\{}", rev.join("\\"))
                }
                "post-forward" => format!("{base}|{s}"),
                _ => format!("{base}<{s}>"),
            }
        };
    }
}

/// Whether the visited file's modification time or size changed since it
/// was read or saved.
pub fn changed_on_disk(ed: &Editor, b: BufferId) -> bool {
    let Some(f) = &ed.buf(b).file else {
        return false;
    };
    match (file_stamp(&f.path), f.mtime) {
        (Some((mtime, size)), Some(old)) => mtime != old || size != f.size,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => false,
    }
}

/// On focus-in and buffer switch: point out files changed outside noel
/// (design §17.4).
pub fn check_all_changed_on_disk(ed: &mut Editor) {
    let b = ed.win(ed.selected).buffer;
    check_changed_on_disk(ed, b);
}

pub fn check_changed_on_disk(ed: &mut Editor, b: BufferId) {
    // With auto-revert, rereading it instead.
    if ed.get::<s::GlobalAutoRevertMode>() {
        crate::commands::autorevert::auto_revert_buffer(ed, b);
        return;
    }
    if changed_on_disk(ed, b) && !ed.buf(b).is_modified() {
        let name = ed.buf(b).name.clone();
        ed.message(format!(
            "{name} changed on disk; M-x revert-buffer to reload"
        ));
    }
}

impl Editor {
    /// Before the first change to an unmodified buffer whose file changed
    /// on disk, ask as `ask-user-about-supersession-threat` does.
    pub fn check_supersession(&mut self, b: BufferId) -> CmdResult {
        let buf = self.buf(b);
        let Some(file) = &buf.file else {
            return Ok(());
        };
        if buf.is_modified() || buf.supersession_ok || buf.is_read_only() {
            return Ok(());
        }
        if !changed_on_disk(self, b) {
            return Ok(());
        }
        let path = file.path.clone();
        // A file touched but not changed only gets its new stamp, as
        // `userlock--check-content-unchanged` does.
        if let Ok(loaded) = load_existing(&path)
            && loaded.decoded.valid_utf8
            && loaded.decoded.format == file.format
            && loaded.decoded.text == buf.text.to_string_lossless()
        {
            if let Some(f) = &mut self.buf_mut(b).file {
                f.mtime = loaded.stamp.map(|s| s.0);
                f.size = loaded.stamp.map_or(0, |s| s.1);
            }
            return Ok(());
        }
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let prompt = format!("{name} changed on disk; really edit the buffer? (y, n, r or C-h) ");
        match self.read_char_choice(&prompt, &['y', 'n', 'r'])? {
            'y' => {
                self.buf_mut(b).supersession_ok = true;
                Ok(())
            }
            'r' => {
                revert_buffer_from_file(self, b)?;
                Err(CmdError::user(format!("File reverted: {}", path.display())))
            }
            _ => Err(CmdError::user(format!(
                "File changed on disk: {}",
                path.display()
            ))),
        }
    }
}

/// Rereads a buffer's file, keeping point where it can.
pub fn revert_buffer_from_file(ed: &mut Editor, b: BufferId) -> CmdResult {
    reread_file(ed, b, Revert::Normal)
}

pub(crate) enum Revert {
    Normal,
    Quick,
    Auto,
}

pub(crate) fn reread_file(ed: &mut Editor, b: BufferId, how: Revert) -> CmdResult {
    let Some(path) = ed.buf(b).file.as_ref().map(|f| f.path.clone()) else {
        return Err(CmdError::user(
            "Buffer does not seem to be associated with any file",
        ));
    };
    let loaded = load_file(&path)?;
    if !loaded.exists {
        return Err(CmdError::user(format!(
            "File {} no longer exists!",
            path.display()
        )));
    }
    let ascii_only = is_plain_ascii(&loaded.decoded.text) && !loaded.decoded.format.bom;
    let buf = ed.buf_mut(b);
    let ro = buf.text.is_read_only();
    // Undo's record of the first change is of the buffer as last saved,
    // and the reread is saved anew after it, as Emacs's visited file has a
    // new modification time: undone, the buffer is modified.
    replace_differing(&mut buf.text, &loaded.decoded.text);
    // Auto-revert preserves the buffer's own read-only setting, but a
    // lossy decode must never silently become writable.
    buf.text.set_read_only(
        ro || !loaded.decoded.valid_utf8 || (!matches!(how, Revert::Auto) && !loaded.writable),
    );
    buf.text.mark_saved();
    buf.supersession_ok = false;
    if let Some(f) = &mut buf.file {
        f.mtime = loaded.stamp.map(|s| s.0);
        f.size = loaded.stamp.map_or(0, |s| s.1);
        f.format = loaded.decoded.format;
        f.ascii_only = ascii_only;
    }
    delete_auto_save(ed, b);
    for w in ed.windows_showing(b) {
        let start = ed.window_start(w);
        ed.set_window_start(w, start);
    }
    // Reverting runs the mode again, which drops imenu's index, and
    // highlights the patterns again.
    crate::commands::imenu::forget(ed, b);
    crate::commands::hilock::rehighlight(ed, b);
    if !loaded.decoded.valid_utf8 {
        ed.message(format!(
            "{} is not valid UTF-8; opened read-only",
            base_name(&path)
        ));
    } else if matches!(how, Revert::Quick) {
        ed.message("Reverted buffer");
    } else if matches!(how, Revert::Auto) && ed.get::<s::AutoRevertVerbose>() {
        ed.message(format!("Reverting buffer ‘{}’", ed.buf(b).name));
    }
    Ok(())
}

/// Rereads a buffer from its auto-save file `auto`, keeping point where
/// it can. The buffer is then modified, as its file is still the other.
pub fn revert_buffer_from_auto_save(ed: &mut Editor, b: BufferId, auto: &Path) -> CmdResult {
    let loaded = load_existing(auto)?;
    if !loaded.decoded.valid_utf8 {
        return Err(CmdError::user("Auto-save file is not valid UTF-8"));
    }
    let text = &mut ed.buf_mut(b).text;
    let ro = text.is_read_only();
    replace_differing(text, &loaded.decoded.text);
    text.set_read_only(ro);
    text.set_modified(true);
    crate::commands::imenu::forget(ed, b);
    crate::commands::hilock::rehighlight(ed, b);
    Ok(())
}

/// Replaces only what differs from `new`, as `insert-file-contents` with
/// REPLACE does, so point and markers stay where the text is the same.
/// Undo records it, so that the text from before can be had back, and
/// the text is writable after.
fn replace_differing(text: &mut Text, new: &str) {
    text.set_read_only(false);
    let old = text.to_string_lossless();
    let prefix = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let mut prefix = prefix;
    while !old.is_char_boundary(prefix) || !new.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let max_suffix = (old.len() - prefix).min(new.len() - prefix);
    let mut suffix = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - suffix) || !new.is_char_boundary(new.len() - suffix) {
        suffix -= 1;
    }
    // Deleted and then inserted, as undo has them: undone, the new text
    // goes and then the old comes back with point at its start.
    let _ = text.replace(prefix..old.len() - suffix, "");
    let _ = text.replace(prefix..prefix, &new[prefix..new.len() - suffix]);
}

/// Writes a buffer to its file (design §17.3 step 4). Writes in place,
/// keeping the inode, unless `file-precious-flag` is set.
pub fn write_buffer(ed: &mut Editor, b: BufferId) -> CmdResult {
    let Some(f) = ed.buf(b).file.clone() else {
        return Err(CmdError::user("Buffer has no file"));
    };
    let mut bytes = Vec::with_capacity(ed.buf(b).len() + 16);
    encode(ed.buf(b).text.rope(), f.format, &mut bytes)?;
    let precious = ed.get_in::<s::FilePreciousFlag>(b);
    let result = if precious {
        write_atomic(&f.path, &bytes, false)
    } else {
        write_in_place(&f.path, &bytes)
    };
    if let Err(e) = result {
        return Err(CmdError::user(format!(
            "Opening output file: {}, {}",
            io_error_text(&e),
            f.path.display()
        )));
    }
    let stamp = file_stamp(&f.path);
    let ascii_only = f.ascii_only && ed.buf(b).text.rope().chunks().all(is_plain_ascii);
    let buf = ed.buf_mut(b);
    buf.text.mark_saved();
    buf.supersession_ok = false;
    if let Some(fi) = &mut buf.file {
        // The file may only now exist, or a precious save may have
        // replaced a symlink. Remember the name the next visit will see.
        fi.truename = truename(&fi.path);
        fi.mtime = stamp.map(|s| s.0);
        fi.size = stamp.map_or(0, |s| s.1);
        fi.ascii_only = ascii_only;
    }
    delete_auto_save(ed, b);
    ed.message(format!("Wrote {}", f.path.display()));
    Ok(())
}

fn write_in_place(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Create a fresh file beside the destination. Until the rename succeeds
/// the previous copy stays intact, even on a short write or a full disk.
fn write_atomic(path: &Path, bytes: &[u8], private: bool) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let dir = path.parent().unwrap_or(Path::new("."));
    let mut builder = tempfile::Builder::new();
    let permissions = if private {
        None
    } else {
        match fs::metadata(path) {
            Ok(m) => Some(m.permissions()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // New files use the normal creation mode, subject to umask.
                builder.permissions(fs::Permissions::from_mode(0o666));
                None
            }
            Err(e) => return Err(e),
        }
    };
    let mut tmp = builder.tempfile_in(dir)?;
    tmp.write_all(bytes)?;
    if let Some(mode) = permissions {
        tmp.as_file().set_permissions(mode)?;
    }
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

// ----------------------------------------------------------------
// Auto-save (design §17.5).

/// Keep the usual `!path!to!file` name unless it would exceed NAME_MAX
/// or lose information. In particular, both `!/` and `/!` give `!!!`.
pub fn mangle_path(path: &Path) -> String {
    if let Some(s) = path.to_str() {
        let name = s.replace('!', "!!").replace('/', "!");
        if name.len() <= 255 && !name.contains("!!!") {
            return name;
        }
    }
    // Ordinary names for absolute paths always start with '!'.
    format!(
        "sha256-{:x}",
        Sha256::digest(path.as_os_str().as_encoded_bytes())
    )
}

/// Creates `dir` and its parents, readable by the user only, for files
/// in the state directory.
pub fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// `$XDG_STATE_HOME/noel/auto-save/!path!to!file`.
pub fn auto_save_file_name(ed: &Editor, b: BufferId) -> Option<PathBuf> {
    let dir = ed.options.paths.state_dir.as_ref()?.join("auto-save");
    let f = ed.buf(b).file.as_ref()?;
    Some(dir.join(mangle_path(&f.path)))
}

fn auto_save_newer(ed: &Editor, b: BufferId) -> bool {
    let Some(a) = auto_save_file_name(ed, b) else {
        return false;
    };
    let Some(f) = &ed.buf(b).file else {
        return false;
    };
    match (file_stamp(&a), f.mtime) {
        (Some((am, _)), Some(fm)) => am > fm,
        (Some(_), None) => true,
        _ => false,
    }
}

pub fn needs_auto_save(ed: &Editor, b: BufferId) -> bool {
    let buf = ed.buf(b);
    buf.file.is_some() && buf.is_modified() && buf.text.tick() != buf.auto_save.saved_tick
}

pub fn any_needs_auto_save(ed: &Editor) -> bool {
    ed.get::<s::AutoSaveDefault>()
        && ed.options.paths.state_dir.is_some()
        && ed.buffer_list.iter().any(|&b| needs_auto_save(ed, b))
}

/// Auto-saves every buffer that needs it (`do-auto-save`).
pub fn do_auto_save(ed: &mut Editor, quiet: bool) {
    ed.clock.input_events_since_auto_save = 0;
    if !ed.get::<s::AutoSaveDefault>() {
        return;
    }
    let bufs: Vec<BufferId> = ed
        .buffer_list
        .iter()
        .copied()
        .filter(|&b| needs_auto_save(ed, b))
        .collect();
    if bufs.is_empty() {
        return;
    }
    if !quiet {
        ed.message_nolog("Auto-saving...");
    }
    let mut failed = false;
    for b in bufs {
        if let Err(e) = auto_save_buffer(ed, b) {
            failed = true;
            if !quiet {
                ed.message(format!("Auto-saving {} failed: {e}", ed.buf(b).name));
            }
        }
    }
    if !quiet && !failed {
        ed.message_nolog("Auto-saving...done");
    }
}

pub fn auto_save_buffer(ed: &mut Editor, b: BufferId) -> std::io::Result<()> {
    let Some(path) = auto_save_file_name(ed, b) else {
        return Ok(());
    };
    if let Some(dir) = path.parent() {
        create_private_dir(dir)?;
    }
    let format = ed
        .buf(b)
        .file
        .as_ref()
        .map(|f| f.format)
        .unwrap_or_default();
    let mut bytes = Vec::new();
    encode(ed.buf(b).text.rope(), format, &mut bytes)?;
    write_atomic(&path, &bytes, true)?;
    let tick = ed.buf(b).text.tick();
    let buf = ed.buf_mut(b);
    buf.auto_save.saved_tick = tick;
    buf.auto_save.file = Some(path);
    Ok(())
}

/// Deletes a buffer's auto-save file (after saving, or killing without
/// saving).
pub fn delete_auto_save(ed: &mut Editor, b: BufferId) {
    if !ed.get::<s::DeleteAutoSaveFiles>() {
        return;
    }
    // A copy from an earlier session belongs to that session until the
    // user recovers it. Merely opening and closing the file must keep it.
    if let Some(p) = ed.buf_mut(b).auto_save.file.take() {
        let _ = fs::remove_file(p);
    }
    ed.buf_mut(b).auto_save.saved_tick = 0;
}

pub fn delete_all_auto_saves(ed: &mut Editor) {
    let bufs: Vec<BufferId> = ed.buffer_list.clone();
    for b in bufs {
        if !ed.buf(b).is_modified() {
            delete_auto_save(ed, b);
        }
    }
}

/// Saves every modified buffer on a crash or a fatal signal.
pub fn emergency_auto_save(ed: &mut Editor) {
    let bufs: Vec<BufferId> = ed
        .buffer_list
        .iter()
        .copied()
        .filter(|&b| ed.buf(b).file.is_some() && ed.buf(b).is_modified())
        .collect();
    for b in bufs {
        let _ = auto_save_buffer(ed, b);
    }
}

/// Logs a caught panic to `*Messages*` and the crash log, and auto-saves
/// everything (design §22).
pub fn record_crash(ed: &mut Editor, what: &str, msg: &str) {
    let bt = std::backtrace::Backtrace::force_capture();
    ed.log_message(&format!("noel bug in {what}: {msg}"));
    if let Some(dir) = &ed.options.paths.state_dir {
        let _ = fs::create_dir_all(dir);
        if let Ok(mut f) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("crash.log"))
        {
            let when = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let _ = writeln!(f, "--- {when} noel bug in {what}: {msg}\n{bt}");
        }
    }
    emergency_auto_save(ed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{SettingId, Value};
    use crate::testing::Harness;
    use std::time::Duration;

    // Case files can't make symbolic links, so the oracle can't cover
    // these; they're what the oracle Emacs does when asked directly.
    #[test]
    fn visiting_a_symlink_visits_its_true_name() {
        let mut h = Harness::new()
            .set("find-file-visit-truename", "t")
            .file("t.txt", "x\n");
        let dir = h.dir.path().canonicalize().unwrap();
        fs::create_dir(dir.join("real")).unwrap();
        fs::write(dir.join("real/a.txt"), "hi\n").unwrap();
        std::os::unix::fs::symlink("real/a.txt", dir.join("link.txt")).unwrap();
        h.type_keys("C-x C-f link.txt RET");
        // Named as asked for, but visiting the true name, in its directory.
        assert_eq!(h.ed.cur().name, "link.txt");
        assert_eq!(
            h.ed.cur().file.as_ref().unwrap().path,
            dir.join("real/a.txt")
        );
        assert_eq!(h.ed.cur().default_directory, dir.join("real"));
        // Visiting it by its true name finds the buffer, saying nothing.
        h.type_keys("C-x b t.txt RET C-x C-f real/a.txt RET");
        assert_eq!(h.ed.cur().name, "link.txt");
        assert_eq!(h.message(), None);
    }

    #[test]
    fn another_name_for_a_visited_file_is_the_same_file() {
        let mut h = Harness::new().file("t.txt", "x\n");
        let dir = h.dir.path().canonicalize().unwrap();
        fs::create_dir(dir.join("real")).unwrap();
        fs::write(dir.join("real/a.txt"), "hi\n").unwrap();
        std::os::unix::fs::symlink("real/a.txt", dir.join("link.txt")).unwrap();
        h.ed.settings
            .user
            .insert(SettingId::FindFileVisitTruename, Value::Bool(false));
        h.type_keys("C-x C-f link.txt RET");
        assert_eq!(h.ed.cur().file.as_ref().unwrap().path, dir.join("link.txt"));
        h.type_keys("C-x b t.txt RET C-x C-f real/a.txt RET");
        assert_eq!(h.ed.cur().name, "link.txt");
        assert_eq!(
            h.message(),
            Some(format!(
                "{} and {} are the same file",
                h.ed.abbreviate(&dir.join("real/a.txt")),
                h.ed.abbreviate(&dir.join("link.txt"))
            ))
        );
    }

    #[test]
    fn abbreviates_both_names_of_a_symlinked_home() {
        let h = Harness::new();
        let home = h.dir.path().join("home");
        let link = h.dir.path().join("link");
        fs::create_dir(&home).unwrap();
        std::os::unix::fs::symlink(&home, &link).unwrap();
        let mut options = h.ed.options.clone();
        options.paths.home = Some(link.clone());
        let mut ed = Editor::new(Box::new(h.frontend.clone()), options);
        assert_eq!(ed.abbreviate(&home), "~");
        assert_eq!(ed.abbreviate(&link.join("src/")), "~/src/");
        assert_eq!(ed.abbreviate(&home.join("src/")), "~/src/");
        assert!(
            !ed.abbreviate(&home.with_file_name("home2"))
                .starts_with('~')
        );
        fs::write(home.join("a.txt"), "hi\n").unwrap();
        let b = find_file_noselect(&mut ed, &home.join("a.txt")).unwrap();
        assert_eq!(find_file_noselect(&mut ed, &link.join("a.txt")).unwrap(), b);
        assert!(ed.echo.message.is_none());
    }

    #[test]
    fn new_file_in_a_symlinked_directory_has_one_buffer() {
        // Like /tmp and /private/tmp on macOS, before and after saving.
        let mut h = Harness::new().file("t.txt", "x\n");
        let dir = h.dir.path();
        fs::create_dir(dir.join("real")).unwrap();
        std::os::unix::fs::symlink("real", dir.join("link")).unwrap();
        h.type_keys("C-x C-f link/new.txt RET x");
        let new = h.ed.current;
        h.type_keys("C-x C-f ../real/new.txt RET");
        assert_eq!(h.ed.current, new);
        assert_eq!(h.text(), "x");
        h.type_keys("C-x C-s C-x b t.txt RET C-x C-f real/new.txt RET");
        assert_eq!(h.ed.current, new);
        assert_eq!(h.ed.cur().name, "new.txt");
        assert_eq!(
            h.ed.cur().file.as_ref().unwrap().path,
            h.dir.path().join("link/new.txt")
        );
    }

    #[test]
    fn write_file_remembers_the_resolved_name() {
        let mut h = Harness::new().file("t.txt", "x\n");
        let dir = h.dir.path();
        fs::create_dir(dir.join("real")).unwrap();
        std::os::unix::fs::symlink("real", dir.join("link")).unwrap();
        let original = h.ed.current;
        h.type_keys("C-x C-w link/new.txt RET C-x C-f ../real/new.txt RET");
        assert_eq!(h.ed.current, original);
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(12_900_000), "12.3 MiB");
        assert_eq!(human_size(100), "100");
    }

    // Auto-saving, recovery and files changing on disk involve noel's own
    // state directory, waiting, and other programs writing files, which
    // the batch oracle can't do.

    #[test]
    fn saving_scratch_asks_before_replacing_a_file() {
        let mut h = Harness::new();
        let path = h.dir.path().join("notes");
        fs::write(&path, "keep\n").unwrap();
        h.type_keys("draft C-x C-s notes RET n");
        assert_eq!(fs::read_to_string(&path).unwrap(), "keep\n");
        assert!(h.ed.cur().file.is_none());
        assert!(h.ed.cur().is_modified());
        h.type_keys("C-x C-s notes RET y");
        assert_eq!(fs::read_to_string(&path).unwrap(), h.text());
        assert!(!h.ed.cur().is_modified());
    }

    #[test]
    fn write_file_to_the_visited_name_checks_for_outside_changes() {
        let mut h = Harness::new().file("a.txt", "one\n").keys("x");
        let path = h.dir.path().join("a.txt");
        fs::write(&path, "outside\n").unwrap();
        h.type_keys("C-x C-w a.txt RET n");
        assert_eq!(fs::read_to_string(&path).unwrap(), "outside\n");
        assert_eq!(h.text(), "xone\n");
        assert!(h.ed.cur().is_modified());
    }

    #[test]
    fn reverting_a_missing_file_keeps_the_buffer_and_recovery_copy() {
        let mut h = Harness::new().file("a.txt", "one\n").keys("x");
        emergency_auto_save(&mut h.ed);
        let auto = auto_save_file_name(&h.ed, h.ed.current).unwrap();
        fs::remove_file(h.dir.path().join("a.txt")).unwrap();
        h.type_keys("M-x revert-buffer RET yes RET");
        assert_eq!(h.text(), "xone\n");
        assert!(h.ed.cur().is_modified());
        assert_eq!(fs::read_to_string(auto).unwrap(), h.text());
    }

    #[test]
    fn rereading_invalid_utf8_protects_the_original_bytes() {
        for keys in ["C-x x g", "M-x global-auto-revert-mode RET"] {
            let mut h = Harness::new().file("a.txt", "one\n");
            let path = h.dir.path().join("a.txt");
            fs::write(&path, b"bad\xff\n").unwrap();
            h.type_keys(keys);
            assert!(h.ed.cur().is_read_only(), "{keys}");
            assert!(h.message().unwrap().contains("not valid UTF-8"));
            h.type_keys("x C-x C-s");
            assert_eq!(fs::read(path).unwrap(), b"bad\xff\n");
        }
    }

    #[test]
    fn a_change_of_encoding_is_more_than_a_timestamp_change() {
        let mut h = Harness::new().file("a.txt", "one\n");
        let path = h.dir.path().join("a.txt");
        fs::write(&path, b"\xef\xbb\xbfone\r\n").unwrap();
        h.type_keys("x r");
        assert_eq!(h.text(), "one\n");
        h.type_keys("x C-x C-s");
        assert_eq!(fs::read(path).unwrap(), b"\xef\xbb\xbfxone\r\n");
    }

    #[test]
    fn leaving_a_reopened_file_alone_keeps_the_crash_copy() {
        let mut h = Harness::new().file("a.txt", "one\n").keys("x");
        emergency_auto_save(&mut h.ed);
        let auto = auto_save_file_name(&h.ed, h.ed.current).unwrap();
        for keys in ["C-x k RET", "C-x C-c"] {
            h = h.restart();
            h.ed.visit_startup_file(Path::new("a.txt"), None).unwrap();
            h.type_keys(keys);
            assert_eq!(fs::read_to_string(&auto).unwrap(), "xone\n");
        }
    }

    #[test]
    fn a_never_saved_file_offers_recovery_too() {
        let mut h = Harness::new().keys("C-x C-f new.txt RET draft");
        emergency_auto_save(&mut h.ed);
        let mut h = h.restart();
        h.ed.visit_startup_file(Path::new("new.txt"), None).unwrap();
        assert!(h.message().unwrap().contains("recover-this-file"));
        h.type_keys("M-x recover-this-file RET yes RET C-x C-s");
        assert_eq!(
            fs::read_to_string(h.dir.path().join("new.txt")).unwrap(),
            "draft\n"
        );
    }

    #[test]
    fn precious_saves_leave_existing_temporary_names_alone() {
        use std::os::unix::fs::PermissionsExt;
        let mut h = Harness::new()
            .set("file-precious-flag", "t")
            .file("a", "old\n");
        let path = h.dir.path().join("a");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let tmp = h
            .dir
            .path()
            .join(format!(".#a.noel-tmp-{}", std::process::id()));
        fs::write(&tmp, "unrelated").unwrap();
        h.type_keys("x C-x C-s");
        assert_eq!(fs::read_to_string(&path).unwrap(), "xold\n");
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(fs::read_to_string(tmp).unwrap(), "unrelated");
    }

    #[test]
    fn auto_save_names_fit_and_distinguish_bangs_next_to_separators() {
        let long = format!("{}/{}/notes", "a".repeat(140), "b".repeat(140));
        let mut h = Harness::new().file(&long, "one\n").keys("x");
        emergency_auto_save(&mut h.ed);
        let auto = auto_save_file_name(&h.ed, h.ed.current).unwrap();
        assert_eq!(fs::read_to_string(auto).unwrap(), h.text());
        let mut h = h.restart();
        h.ed.visit_startup_file(Path::new(&long), None).unwrap();
        h.type_keys("M-x recover-this-file RET yes RET");
        assert_eq!(h.text(), "xone\n");
        assert_ne!(
            mangle_path(Path::new("/a!/b")),
            mangle_path(Path::new("/a/!b"))
        );
    }

    #[test]
    fn failed_auto_saves_are_reported_and_retried() {
        let mut h = Harness::new().file("a.txt", "one\n").keys("x");
        let path = auto_save_file_name(&h.ed, h.ed.current).unwrap();
        // A directory at the destination makes the final rename fail.
        fs::create_dir_all(&path).unwrap();
        do_auto_save(&mut h.ed, false);
        assert!(h.message().unwrap().starts_with("Auto-saving a.txt failed"));
        assert!(needs_auto_save(&h.ed, h.ed.current));
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir(&path).unwrap();
        do_auto_save(&mut h.ed, false);
        assert_eq!(fs::read_to_string(path).unwrap(), "xone\n");
    }

    #[test]
    fn auto_saves_after_an_interval_or_a_timeout() {
        let mut h = Harness::new().file("a.txt", "abc\n");
        // Auto-saving is on in Emacs's defaults, if not the author's.
        h.ed.settings
            .runtime
            .insert(SettingId::AutoSaveDefault, Value::Bool(true));
        h.ed.settings
            .runtime
            .insert(SettingId::AutoSaveInterval, Value::Int(5));
        let auto = auto_save_file_name(&h.ed, h.ed.current).unwrap();
        h.type_keys("1 2 3 4");
        assert!(!auto.exists());
        h.type_keys("5");
        assert_eq!(fs::read_to_string(&auto).unwrap(), "12345abc\n");
        // `auto-save-timeout` seconds of idleness save too.
        h.type_keys("6");
        h.ed.clock.last_input -= Duration::from_secs(31);
        h.ed.run_timers();
        assert_eq!(fs::read_to_string(&auto).unwrap(), "123456abc\n");
        // Saving deletes the auto-save file.
        h.type_keys("C-x C-s");
        assert!(!auto.exists());
    }

    #[test]
    fn revert_with_a_prefix_offers_the_auto_save_file() {
        // `C-u M-x revert-buffer` (IGNORE-AUTO nil).
        let mut h = Harness::new().file("a.txt", "abc\n");
        h.ed.settings
            .runtime
            .insert(SettingId::AutoSaveDefault, Value::Bool(true));
        h.type_keys("x y");
        do_auto_save(&mut h.ed, true);
        h.type_keys("z C-u M-x revert-buffer RET y yes RET");
        assert_eq!(h.text(), "xyabc\n");
        assert!(h.ed.cur().is_modified());
        let log = h.ed.buf(h.ed.messages).contents();
        assert!(
            log.contains(
                "Buffer has been auto-saved recently.  Revert from auto-save file? (y or n) y"
            ),
            "{log}"
        );
        // Without one, the file, which deletes the auto-save file.
        h.type_keys("M-x revert-buffer RET yes RET");
        assert_eq!(h.text(), "abc\n");
        // C-x x g passes it on.
        h.type_keys("w");
        do_auto_save(&mut h.ed, true);
        h.type_keys("C-u C-x x g y yes RET");
        assert_eq!(h.text(), "wabc\n");
    }

    #[cfg(debug_assertions)]
    #[test]
    fn recovers_after_a_crash() {
        let mut h = Harness::new().file("a.txt", "abc\n");
        h.type_keys("x y M-x debug-panic RET");
        let auto = auto_save_file_name(&h.ed, h.ed.current).unwrap();
        assert_eq!(fs::read_to_string(&auto).unwrap(), "xyabc\n");
        let mut h = h.restart();
        let path = h.dir.path().join("a.txt");
        h.ed.visit_startup_file(&path, None).unwrap();
        assert_eq!(
            h.message().as_deref(),
            Some("a.txt has auto save data; consider M-x recover-this-file")
        );
        h.type_keys("M-x recover-this-file RET yes RET");
        assert_eq!(h.text(), "xyabc\n");
        assert!(h.ed.cur().is_modified());
        h.type_keys("C-x C-s");
        assert_eq!(fs::read_to_string(&path).unwrap(), "xyabc\n");
        assert!(!auto.exists());
    }

    #[test]
    fn editing_a_file_changed_on_disk_asks_first() {
        let mut h = Harness::new().file("a.txt", "abc\n");
        let path = h.dir.path().join("a.txt");
        // Touched, with the same contents: no question.
        fs::write(&path, "abc\n").unwrap();
        let f = fs::File::options().write(true).open(&path).unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(5))
            .unwrap();
        h.type_keys("x C-/");
        assert_eq!(h.text(), "abc\n");
        h.type_keys("C-x C-s");
        // Changed: `n` refuses the edit, `r` rereads the file, `y` edits.
        fs::write(&path, "changed on disk\n").unwrap();
        h.type_keys("x n");
        assert_eq!(h.text(), "abc\n");
        let msg = format!("File changed on disk: {}", path.display());
        assert_eq!(h.message(), Some(msg));
        h.type_keys("x r");
        assert_eq!(h.text(), "changed on disk\n");
        assert!(!h.ed.cur().is_modified());
        fs::write(&path, "changed again\n").unwrap();
        h.type_keys("x y");
        assert_eq!(h.text(), "xchanged on disk\n");
    }
}
