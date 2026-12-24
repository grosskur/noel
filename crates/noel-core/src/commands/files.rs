//! File commands (design §17).

use std::path::{Path, PathBuf};

use crate::buffer::{BufferId, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::buffers;
use crate::editor::Editor;
use crate::files;

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "find-file",
            find_file,
            n,
            "FILENAME &optional WILDCARDS",
            "Visit a file in a buffer, creating the buffer if needed.\nIf the file doesn't exist, the buffer starts empty and saving creates it."
        ),
        cmd!(
            "find-file-read-only",
            find_file_read_only,
            n,
            "FILENAME &optional WILDCARDS",
            "Visit a file like `find-file', but make the buffer read-only."
        ),
        cmd!(
            "find-alternate-file",
            find_alternate_file,
            n,
            "FILENAME &optional WILDCARDS",
            "Replace the current buffer with one visiting another file.\nThe prompt starts with the current file's name, for visiting a\ndifferent version of it."
        ),
        cmd!(
            "find-file-other-window",
            find_file_other_window,
            n,
            "FILENAME &optional WILDCARDS",
            "Visit a file in another window, splitting the frame if needed."
        ),
        cmd!(
            "find-file-read-only-other-window",
            find_file_read_only_other_window,
            n,
            "FILENAME &optional WILDCARDS",
            "Visit an existing file in another window and make its buffer read-only."
        ),
        cmd!(
            "make-directory",
            make_directory,
            n,
            "DIR &optional PARENTS",
            "Create DIR and any missing parent directories.\nThe default is the current buffer's default directory."
        ),
        cmd!(
            "save-buffer",
            save_buffer,
            n,
            "&optional ARG",
            "Save the current buffer to its file, if it was modified.\nA buffer that doesn't visit a file asks for a file name."
        ),
        cmd!(
            "write-file",
            write_file,
            n,
            "FILENAME &optional CONFIRM",
            "Write the current buffer to another file and visit that file.\nThe buffer is renamed after the new file."
        ),
        cmd!(
            "save-some-buffers",
            save_some_buffers,
            n,
            "&optional ARG PRED",
            "Offer to save each modified file buffer.\nWith a prefix argument, save them all without asking."
        ),
        cmd!(
            "insert-file",
            insert_file,
            CmdFlags::CHANGES,
            "FILENAME",
            "Insert a file's contents after point.\nThe mark is set after the inserted text."
        ),
        cmd!(
            "read-only-mode",
            read_only_mode,
            n,
            "&optional ARG",
            "Toggle whether the current buffer is read-only.\nWith a positive argument, make it read-only; with zero or negative,\nmake it writable."
        ),
        cmd!(
            "revert-buffer",
            revert_buffer,
            n,
            "&optional IGNORE-AUTO NOCONFIRM PRESERVE-MODES",
            "Reread the current buffer's file, discarding changes in the buffer.\nAsks for confirmation first."
        ),
        cmd!(
            "revert-buffer-quick",
            revert_buffer_quick,
            n,
            "&optional AUTO-SAVE",
            "Revert the current buffer, asking only if it has changes to lose."
        ),
        cmd!(
            "recover-this-file",
            recover_this_file,
            n,
            "",
            "Replace the current buffer with the text of its auto-save file."
        ),
        cmd!(
            "set-visited-file-name",
            set_visited_file_name,
            n,
            "FILENAME &optional NO-QUERY ALONG-WITH-FILE",
            "Make the current buffer visit a different file name.\nThe next save writes to that file."
        ),
    ]
}

/// Shows a visited buffer in the selected window, as `find-file` does.
fn show_in_selected(ed: &mut Editor, b: BufferId) {
    buffers::switch_to_buffer_in_selected(ed, b);
}

fn read_find_file(ed: &mut Editor, prompt: &str) -> Result<PathBuf, CmdError> {
    ed.read_file_name(prompt, None, None, false, None)
}

pub fn find_file(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let path = read_find_file(ed, "Find file: ")?;
    let b = files::find_file_noselect(ed, &path)?;
    show_in_selected(ed, b);
    Ok(())
}

pub fn find_file_read_only(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    visit_read_only(ed, false)
}

pub fn find_file_read_only_other_window(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    visit_read_only(ed, true)
}

fn visit_read_only(ed: &mut Editor, other_window: bool) -> CmdResult {
    let prompt = if other_window {
        "Find file read-only other window: "
    } else {
        "Find file read-only: "
    };
    let path = read_find_file(ed, prompt)?;
    if !path.exists() {
        return Err(CmdError::user(format!("{} does not exist", path.display())));
    }
    let b = files::find_file_noselect(ed, &path)?;
    ed.buf_mut(b).text.set_read_only(true);
    if other_window {
        let w = crate::commands::windows::pop_to_buffer_other_window(ed, b);
        ed.select_window(w);
    } else {
        show_in_selected(ed, b);
    }
    Ok(())
}

pub fn make_directory(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let path = read_find_file(ed, "Make directory: ")?;
    if let Err(err) = std::fs::create_dir_all(&path) {
        if let Some(file) = path.ancestors().find(|dir| dir.exists() && !dir.is_dir()) {
            return Err(CmdError::user(format!("File exists: {}", file.display())));
        }
        return Err(CmdError::user(format!(
            "Creating directory: {}, {}",
            files::io_error_text(&err),
            path.display()
        )));
    }
    Ok(())
}

pub fn find_file_other_window(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let path = read_find_file(ed, "Find file in other window: ")?;
    let b = files::find_file_noselect(ed, &path)?;
    let w = crate::commands::windows::pop_to_buffer_other_window(ed, b);
    ed.select_window(w);
    Ok(())
}

pub fn find_alternate_file(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let cur = ed.current;
    let (dir, initial) = match &ed.buf(cur).file {
        Some(f) => (
            f.path.parent().map(Path::to_path_buf),
            f.path.file_name().map(|n| n.to_string_lossy().into_owned()),
        ),
        None => (None, None),
    };
    let path = ed.read_file_name(
        "Find alternate file: ",
        dir,
        None,
        false,
        initial.as_deref(),
    )?;
    if !buffers::kill_buffer_query(ed, cur)? {
        return Err(CmdError::user("Aborted"));
    }
    if ed.buf(cur).is_modified() && ed.buf(cur).file.is_some() {
        let q = format!(
            "Kill and replace buffer ‘{}’ without saving it?",
            ed.buf(cur).name
        );
        if !ed.yes_or_no_p(&q)? {
            return Err(CmdError::user("Aborted"));
        }
    }
    // Emacs kills the old buffer, asking again if it's modified but not
    // running its query functions again, then visits the file.
    if !buffers::kill_buffer_asking_if_modified(ed, cur)? {
        return Ok(());
    }
    let b = files::find_file_noselect(ed, &path)?;
    show_in_selected(ed, b);
    Ok(())
}

/// `save-buffer`'s work for buffer `b`.
pub fn save_buffer_impl(ed: &mut Editor, b: BufferId) -> CmdResult {
    if ed.buf(b).mode == Mode::Dired {
        return Err(CmdError::user("Use x to delete flagged files"));
    }
    if !ed.buf(b).is_modified() {
        ed.message("(No changes need to be saved)");
        return Ok(());
    }
    if let Some(f) = &ed.buf(b).file {
        let path = f.path.clone();
        let visited = f.mtime.map(|time| (time, f.size));
        format_and_write(ed, b, &path, visited)
    } else {
        // basic-save-buffer adds the newline before asking for a file name.
        with_widened(ed, b, |ed| add_final_newline(ed, b));
        let path = ed.read_file_name("File to save in: ", None, None, false, None)?;
        ed.not_an_argument();
        save_as(ed, b, &path)
    }
}

/// Both ways of choosing a name confirm before changing the visited file.
fn save_as(ed: &mut Editor, b: BufferId, path: &Path) -> CmdResult {
    if path.is_dir() {
        return Err(CmdError::user(format!("{} is a directory", path.display())));
    }
    let stamp = files::file_stamp(path);
    if stamp.is_some() && !ed.y_or_n_p(&format!("File ‘{}’ exists; overwrite?", path.display()))?
    {
        return Err(CmdError::user("Canceled"));
    }
    confirm_visit(ed, b, path)?;
    let result = format_and_write(ed, b, path, stamp);
    // A failed write leaves the buffer visiting the new name.
    if result.is_err() {
        files::relocate_auto_save(ed, b);
    }
    result
}

/// `require-final-newline`: before the formatter runs, a buffer that
/// doesn't end in a newline gets one, as `basic-save-buffer` does.
fn add_final_newline(ed: &mut Editor, b: BufferId) {
    let t = &ed.buf(b).text;
    let len = t.len();
    if len == 0 || t.char_before(len) == Some('\n') || t.is_read_only() {
        return;
    }
    if ed.get_in::<crate::settings::s::RequireFinalNewline>(b) {
        let _ = ed.buf_mut(b).text.replace(len..len, "\n");
    }
}

/// Save hooks see the full text. Preserve the restriction through their
/// edits, including a cancelled or failed formatter. Ordinary save and
/// auto-save already serialize the entire rope.
fn with_widened<T>(ed: &mut Editor, b: BufferId, run: impl FnOnce(&mut Editor) -> T) -> T {
    let t = &mut ed.buf_mut(b).text;
    if !t.narrowed() {
        return run(ed);
    }
    let start = t.add_overlay_marker(t.point_min(), noel_text::Insertion::StayBefore);
    let end = t.add_overlay_marker(t.point_max(), noel_text::Insertion::Advance);
    t.widen();
    let result = run(ed);
    if let Some(buf) = ed.buffers.get_mut(b) {
        let t = &mut buf.text;
        if let (Some(a), Some(z)) = (t.marker(start), t.marker(end)) {
            t.narrow(a..z);
        }
        t.remove_marker(start);
        t.remove_marker(end);
    }
    result
}

/// Steps 3 and 4 of saving (design §17.3): runs the buffer's formatter,
/// whose quit or failure to finish cancels the save, then writes the
/// file. A formatter that couldn't be started is reported after `Wrote`.
fn format_and_write(
    ed: &mut Editor,
    b: BufferId,
    path: &Path,
    mut expected: Option<(std::time::SystemTime, u64)>,
) -> CmdResult {
    // A formatter or a language server can take seconds. Check again
    // after waiting, without asking twice about an already approved change.
    let mut check = |ed: &mut Editor| -> CmdResult {
        while let Some(stamp) = files::file_stamp(path) {
            if Some(stamp) == expected {
                break;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let q = format!("{name} has changed since visited or saved.  Save anyway?");
            if !ed.yes_or_no_p(&q)? {
                return Err(CmdError::user("Save not confirmed"));
            }
            expected = Some(stamp);
        }
        Ok(())
    };
    check(ed)?;
    let not_started = with_widened(ed, b, |ed| {
        add_final_newline(ed, b);
        crate::format::before_save(ed, b)
    })?;
    crate::lsp::will_save(ed, b);
    check(ed)?;
    files::write_buffer(ed, b, expected)?;
    crate::lsp::did_save(ed, b);
    if let Some(why) = not_started {
        ed.message(why);
    }
    Ok(())
}

pub fn save_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    save_buffer_impl(ed, b)
}

/// Overwriting a file and sharing its name with another live buffer
/// are separate decisions. Ask both questions before changing anything.
fn confirm_visit(ed: &mut Editor, b: BufferId, path: &Path) -> CmdResult {
    let shared = files::find_file_buffer(ed, path).is_some_and(|other| other != b);
    if shared
        && !ed.y_or_n_p(&format!(
            "A buffer is visiting {}; proceed?",
            path.display()
        ))?
    {
        return Err(CmdError::user("Aborted"));
    }
    set_visited(ed, b, path, shared)
}

/// Makes `b` visit `path` and renames it after the file.
fn set_visited(ed: &mut Editor, b: BufferId, path: &Path, shared: bool) -> CmdResult {
    if ed.buf(b).mode == Mode::Dired {
        return Err(CmdError::user("Cannot make a Dired buffer visit a file"));
    }
    let path = crate::completion::normalize(path);
    let truename = files::truename(&path);
    let old_base = ed
        .buf(b)
        .file
        .as_ref()
        .and_then(|f| f.path.file_name().map(|n| n.to_string_lossy().into_owned()));
    let format = ed
        .buf(b)
        .file
        .as_ref()
        .map(|f| f.format)
        .unwrap_or_default();
    let base = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    {
        let buf = ed.buf_mut(b);
        buf.file = Some(crate::buffer::FileInfo {
            path: path.clone(),
            truename,
            mtime: None,
            size: 0,
            format,
            ascii_only: false,
        });
        buf.kind = crate::buffer::BufferKind::File;
        // Directory suffixes cannot distinguish two visits to one path.
        buf.uniquify = !shared;
        buf.default_directory = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("/"));
        buf.text.set_modified(true);
    }
    // Rename after the file, unless another buffer has that name.
    let name = if ed.find_buffer(&base).is_some_and(|x| x != b) {
        ed.generate_new_buffer_name(&base)
    } else {
        base.clone()
    };
    ed.buf_mut(b).name = name;
    files::rename_uniquified(ed, &base);
    if let Some(old) = old_base {
        files::rename_uniquified(ed, &old);
    }
    crate::lsp::file_or_mode_changed(ed, b);
    Ok(())
}

/// Rename a visited file without losing edits, its disk stamp, or the
/// previous recovery copy if a fresh auto-save cannot be written.
pub(super) fn renamed(ed: &mut Editor, b: BufferId, path: &Path) -> CmdResult {
    let modified = ed.buf(b).is_modified();
    let old = ed.buf(b).file.clone().unwrap();
    set_visited(ed, b, path, false)?;
    let buf = ed.buf_mut(b);
    buf.text.set_modified(modified);
    let file = buf.file.as_mut().unwrap();
    file.mtime = old.mtime;
    file.size = old.size;
    file.ascii_only = old.ascii_only;
    files::relocate_auto_save(ed, b);
    Ok(())
}

pub fn set_visited_file_name(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let path = ed.read_file_name("Set visited file name: ", None, None, false, None)?;
    let b = ed.current;
    confirm_visit(ed, b, &path)?;
    // Undo can still restore the old contents, but the previous save
    // generation says nothing about the file we now have to write.
    let text = &mut ed.buf_mut(b).text;
    text.mark_saved();
    text.set_modified(true);
    files::relocate_auto_save(ed, b);
    Ok(())
}

pub fn write_file(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    let mut path = ed.read_file_name("Write file: ", None, None, false, None)?;
    if path.is_dir() {
        let name = ed
            .buf(b)
            .file
            .as_ref()
            .and_then(|f| f.path.file_name().map(|n| n.to_os_string()))
            .unwrap_or_else(|| ed.buf(b).name.clone().into());
        path = path.join(name);
    }
    save_as(ed, b, &path)
}

/// The modified file buffers `save-some-buffers` considers.
fn buffers_to_save(ed: &Editor) -> Vec<BufferId> {
    ed.buffer_list
        .iter()
        .copied()
        .filter(|&b| ed.buf(b).is_file_buffer() && ed.buf(b).is_modified())
        .collect()
}

/// What `C-h` shows while `save-some-buffers` asks (from `map-y-or-n-p`
/// and `save-some-buffers-action-alist`).
const SAVE_HELP: &str = "\
Type SPC or y to save the current buffer;
DEL or n to skip the current buffer;
RET or q to skip the current and all remaining buffers;
C-g to quit (cancel the whole command);
! to save all remaining buffers;
M-~ to skip this buffer and mark it unmodified;
C-r to view this buffer;
C-f to view this buffer and quit;
d to view changes in this buffer;
or . (period) to save the current buffer and exit.";

/// The keys `save-some-buffers`'s question runs as commands once it has
/// read them, as `map-y-or-n-p` does with those `query-replace-map`
/// binds to commands.
const SAVE_COMMAND_KEYS: &[(&[&str], crate::command::CommandFn)] = &[
    (&["C-l"], crate::commands::scroll::recenter_cmd),
    (
        &["C-v", "<next>"],
        crate::commands::scroll::scroll_up_command,
    ),
    (
        &["M-v", "<prior>"],
        crate::commands::scroll::scroll_down_command,
    ),
    (
        &["C-M-v", "M-<next>"],
        crate::commands::scroll::scroll_other_window,
    ),
    (
        &["C-M-S-v", "M-<prior>"],
        crate::commands::scroll::scroll_other_window_down,
    ),
    (&["u"], crate::commands::undo::undo),
];

/// `save-some-buffers`. With `all`, saves without asking. When `exiting`
/// (`C-x C-c`), the prompt is the same; returns how many were saved.
pub fn save_some_buffers_impl(
    ed: &mut Editor,
    all: bool,
    exiting: bool,
) -> Result<usize, CmdError> {
    // What the answers show goes away when the questions are over, and
    // `C-f`'s buffer is then shown in the selected window.
    crate::commands::windows::save_windows(ed);
    let mut switched = None;
    let result = ask_save_buffers(ed, all, exiting, &mut switched);
    crate::commands::windows::restore_windows(ed);
    if let Some(b) = switched
        && ed.buffers.contains_key(b)
    {
        buffers::switch_to_buffer_in_selected(ed, b);
    }
    result
}

/// Asks `question` as `map-y-or-n-p` does, in the minibuffer: the keys of
/// `map-y-or-n-p-map` answer it, other insertable characters say how to
/// get help, and the rest do what they do in the minibuffer. The prompt
/// and the answer are then shown. Returns the answer's keys.
fn read_save_answer(ed: &mut Editor, question: &str) -> Result<String, CmdError> {
    let mut prompt = question.to_string();
    let mut prompt_faces = Vec::new();
    prompt.push('(');
    let keys = ["y", "n", "!", ".", "q", "M-~", "C-r", "C-f", "d"];
    for k in keys {
        prompt_faces.push((prompt.len()..prompt.len() + k.len(), "help-key-binding"));
        prompt.push_str(k);
        prompt.push_str(", ");
    }
    prompt.truncate(prompt.len() - ", ".len());
    prompt.push_str(" or ");
    prompt_faces.push((prompt.len()..prompt.len() + "C-h".len(), "help-key-binding"));
    prompt.push_str("C-h) ");
    let km = ed.keymaps.by_name("map-y-or-n-p-map");
    let opts = crate::minibuffer::ReadOpts {
        keymap: km,
        prompt_faces,
        ..crate::minibuffer::ReadOpts::default()
    };
    let answer = ed.read_from_minibuffer(&prompt, opts)?;
    ed.message(format!("{prompt}{answer}"));
    Ok(answer)
}

fn ask_save_buffers(
    ed: &mut Editor,
    all: bool,
    exiting: bool,
    switched: &mut Option<BufferId>,
) -> Result<usize, CmdError> {
    let bufs = buffers_to_save(ed);
    let mut done = 0;
    let mut queried = false;
    let mut save_rest = all;
    for b in bufs {
        if save_rest {
            save_buffer_impl(ed, b)?;
            done += 1;
            continue;
        }
        queried = true;
        let buf = ed.buf(b);
        let path = buf.file.as_ref().unwrap().path.display().to_string();
        let base = buf
            .file
            .as_ref()
            .unwrap()
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let q = if buf.name == base || buf.name.starts_with(&format!("{base}<")) {
            format!("Save file {path}? ")
        } else {
            format!("Save file {path} (buffer {})? ", buf.name)
        };
        let answer = loop {
            let a = read_save_answer(ed, &q)?;
            // The hint's second ends with the next question.
            ed.echo.temp_message = None;
            let is = |keys: &[&str]| keys.contains(&a.as_str());
            // Keys `query-replace-map` binds to commands run, and the
            // question is asked again.
            let command = SAVE_COMMAND_KEYS
                .iter()
                .find(|(keys, _)| is(keys))
                .map(|&(_, c)| c);
            if let Some(c) = command {
                c(ed, PrefixArg::None)?;
                continue;
            }
            match a.as_str() {
                "y" | "Y" | "SPC" => break 'y',
                "n" | "N" | "DEL" | "<deletechar>" => break 'n',
                "!" => break '!',
                "." => break '.',
                "q" | "RET" => break 'q',
                "C-g" | "C-]" => {
                    ed.clear_message();
                    return Err(CmdError::Quit);
                }
                // Skip this buffer, marking it unmodified.
                "M-~" => break '~',
                // View this buffer, and ask again.
                "C-r" => {
                    crate::commands::windows::display_buffer(ed, b);
                }
                // View this buffer, and quit.
                "C-f" => {
                    *switched = Some(b);
                    ed.clear_message();
                    return Err(CmdError::Quit);
                }
                // View the changes, and ask again.
                "d" => {
                    let file = ed.buf(b).file.as_ref().unwrap().path.clone();
                    let dir = ed.cur().default_directory.clone();
                    let d = crate::commands::diff::diff_no_select(ed, &file, b, dir, None)?;
                    crate::commands::windows::display_buffer(ed, d);
                }
                "C-h" | "?" | "<f1>" => {
                    crate::commands::help::show_help(ed, SAVE_HELP);
                }
                _ => {
                    // query-replace-map's answers that mean nothing here:
                    // the hint shows for a second (`sit-for`), and then
                    // the question again.
                    let hint = "Type C-h for help";
                    ed.message(hint);
                    ed.ding();
                    let until = std::time::Instant::now() + std::time::Duration::from_secs(1);
                    ed.echo.temp_message = Some((hint.to_string(), until));
                }
            }
        };
        match answer {
            'y' => {
                save_buffer_impl(ed, b)?;
                done += 1;
            }
            'n' => {}
            '~' => {
                ed.buf_mut(b).text.set_modified(false);
                done += 1;
            }
            '!' => {
                save_buffer_impl(ed, b)?;
                done += 1;
                save_rest = true;
            }
            '.' => {
                save_buffer_impl(ed, b)?;
                done += 1;
                break;
            }
            _ => break,
        }
    }
    // Prefix saves skip the questions but still clear the last file's
    // write message once the whole batch succeeds.
    if queried || done != 0 {
        ed.clear_message();
    } else if !exiting {
        ed.message("(No files need saving)");
    }
    Ok(done)
}

pub fn save_some_buffers(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    save_some_buffers_impl(ed, !arg.is_none(), false)?;
    Ok(())
}

pub fn insert_file(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let path = ed.read_file_name("Insert file: ", None, None, true, None)?;
    if path.is_dir() {
        return Err(CmdError::user(format!(
            "{} is a directory",
            ed.abbreviate(&path)
        )));
    }
    let loaded = files::load_existing(ed, &path)?;
    let pt = ed.point();
    ed.insert_at(pt, &loaded.decoded.text)?;
    ed.set_point(pt);
    ed.push_mark(pt + loaded.decoded.text.len(), false, false);
    Ok(())
}

pub fn read_only_mode(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.cur().mode == Mode::Dired {
        return Err(CmdError::user("Dired buffers are read-only"));
    }
    let ro = if arg.is_none() {
        !ed.cur().is_read_only()
    } else {
        arg.count() > 0
    };
    if !ro {
        ed.cur_mut().view = None;
    }
    ed.cur_mut().text.set_read_only(ro);
    ed.message(format!(
        "Read-Only mode {} in current buffer",
        if ro { "enabled" } else { "disabled" }
    ));
    Ok(())
}

/// `revert-buffer`. With a prefix argument, a buffer auto-saved since it
/// was read or saved can be reverted from its auto-save file instead.
pub fn revert_buffer(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    revert(ed, arg.is_none(), false)
}

/// `revert-buffer` with IGNORE-AUTO and NOCONFIRM.
fn revert(ed: &mut Editor, ignore_auto: bool, noconfirm: bool) -> CmdResult {
    let b = ed.current;
    if ed.buf(b).mode == Mode::Dired {
        return super::dired::revert(ed);
    }
    // `*Diff*`'s `revert-buffer-function` runs the diff again, unasked,
    // and `*Help*`'s makes the help again.
    if let Some(r) = crate::commands::diff::revert_diff(ed, b) {
        return r;
    }
    if let Some(r) = crate::commands::help::revert_help(ed, b) {
        return r;
    }
    if let Some(r) = crate::commands::apropos::revert(ed, b, noconfirm) {
        return r;
    }
    // A compilation's (`compilation-revert-buffer`) runs it again.
    if ed.buf(b).file.is_none()
        && ed.buf(b).mode == Mode::Compilation
        && ed.buf(b).compilation.is_some()
    {
        if noconfirm || ed.yes_or_no_p("Restart compilation?")? {
            return crate::compile::mode::recompile(ed, PrefixArg::None);
        }
        return Ok(());
    }
    // `recent-auto-save-p`: saving and reverting delete the auto-save
    // file, and clear its tick.
    let auto = (!ignore_auto && ed.buf(b).auto_save.saved_tick != 0)
        .then(|| ed.buf(b).auto_save.file.clone())
        .flatten()
        .filter(|p| p.is_file());
    let auto = match auto {
        Some(p)
            if ed.y_or_n_p(
                "Buffer has been auto-saved recently.  Revert from auto-save file?",
            )? =>
        {
            Some(p)
        }
        _ => None,
    };
    let Some(path) = auto
        .clone()
        .or_else(|| ed.buf(b).file.as_ref().map(|f| f.path.clone()))
    else {
        return Err(CmdError::user(
            "Buffer does not seem to be associated with any file",
        ));
    };
    // An unmodified buffer whose file `revert-without-query` matches
    // (every one, as the author has it) reverts without asking.
    let quiet = !ed.buf(b).is_modified() && auto.is_none() && {
        let name = path.to_string_lossy().into_owned();
        let t = noel_text::Text::from_str(&name);
        ed.get::<crate::settings::s::RevertWithoutQuery>()
            .iter()
            .any(|re| {
                noel_text::Regex::new(re, false)
                    .is_ok_and(|r| t.search_forward(&r, 0, t.len()).is_some())
            })
    };
    if !noconfirm && !quiet {
        let q = if ed.buf(b).is_modified() {
            format!("Discard edits and reread from {}?", path.display())
        } else {
            format!("Revert buffer from file {}?", path.display())
        };
        if !ed.yes_or_no_p(&q)? {
            return Ok(());
        }
    }
    match auto {
        Some(p) => files::revert_buffer_from_auto_save(ed, b, &p),
        None if noconfirm => files::reread_file(ed, b, files::Revert::Quick),
        None => files::revert_buffer_from_file(ed, b),
    }
}

pub fn revert_buffer_quick(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    if ed.buf(b).file.is_some() && !ed.buf(b).is_modified() {
        return revert(ed, arg.is_none(), true);
    }
    revert(ed, arg.is_none(), false)
}

pub fn recover_this_file(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    files::recover(ed, ed.current)
}
