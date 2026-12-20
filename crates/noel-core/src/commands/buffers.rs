//! Buffer commands and the buffer menu (design §9.2).

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, Require, format_prompt};

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "switch-to-buffer",
            switch_to_buffer,
            n,
            "BUFFER-OR-NAME &optional NORECORD FORCE-SAME-WINDOW",
            "Show a buffer in the selected window.\nA name that doesn't exist creates a new buffer."
        ),
        cmd!(
            "switch-to-buffer-other-window",
            switch_to_buffer_other_window,
            n,
            "BUFFER-OR-NAME &optional NORECORD",
            "Show a buffer in another window and select it."
        ),
        cmd!(
            "kill-buffer",
            kill_buffer,
            n,
            "&optional BUFFER-OR-NAME",
            "Kill a buffer, asking first if it visits a file and has unsaved changes."
        ),
        cmd!(
            "kill-current-buffer",
            kill_current_buffer,
            n,
            "",
            "Kill the current buffer."
        ),
        cmd!(
            "list-buffers",
            list_buffers,
            n,
            "&optional ARG",
            "Show a menu of all buffers in another window.\nWith a prefix argument, show only buffers that visit files."
        ),
        cmd!(
            "previous-buffer",
            previous_buffer,
            n,
            "&optional ARG INTERACTIVE",
            "Show the buffer this window showed before."
        ),
        cmd!(
            "next-buffer",
            next_buffer,
            n,
            "&optional ARG INTERACTIVE",
            "Undo `previous-buffer': show the buffer it left."
        ),
        cmd!(
            "rename-buffer",
            rename_buffer,
            n,
            "NEWNAME &optional UNIQUE",
            "Give the current buffer another name.\nWith a prefix argument, make the name unique by adding <N>."
        ),
        cmd!(
            "rename-uniquely",
            rename_uniquely,
            n,
            "",
            "Give the current buffer a name no other buffer has, by adding <N>.\nA number already at the end of the name is replaced."
        ),
        cmd!(
            "insert-buffer",
            insert_buffer,
            CmdFlags::CHANGES,
            "BUFFER",
            "Insert the text of another buffer before point, and set the mark\nafter it."
        ),
        cmd!(
            "bury-buffer",
            bury_buffer_cmd,
            n,
            "&optional BUFFER-OR-NAME",
            "Move the current buffer to the end of the buffer list and show another."
        ),
        cmd!(
            "not-modified",
            not_modified,
            n,
            "&optional ARG",
            "Mark the current buffer as unmodified, or modified with a prefix argument."
        ),
        cmd!(
            "Buffer-menu-this-window",
            menu_this_window,
            n,
            "",
            "Show the buffer on this line in this window."
        ),
        cmd!(
            "Buffer-menu-other-window",
            menu_other_window,
            n,
            "",
            "Show the buffer on this line in another window and select it."
        ),
        cmd!(
            "Buffer-menu-switch-other-window",
            menu_switch_other_window,
            n,
            "",
            "Show the buffer on this line in another window, staying here."
        ),
        cmd!(
            "Buffer-menu-1-window",
            menu_1_window,
            n,
            "",
            "Show the buffer on this line alone in the frame."
        ),
        cmd!(
            "Buffer-menu-delete",
            menu_delete,
            n,
            "&optional ARG",
            "Mark the buffer on this line to be killed by \\[Buffer-menu-execute], and move down."
        ),
        cmd!(
            "Buffer-menu-delete-backwards",
            menu_delete_backwards,
            n,
            "&optional ARG",
            "Mark the buffer on this line to be killed, and move up."
        ),
        cmd!(
            "Buffer-menu-save",
            menu_save,
            n,
            "",
            "Mark the buffer on this line to be saved by \\[Buffer-menu-execute], and move down."
        ),
        cmd!(
            "Buffer-menu-unmark",
            menu_unmark,
            n,
            "&optional BACKUP",
            "Remove marks from the buffer on this line, and move down."
        ),
        cmd!(
            "Buffer-menu-backup-unmark",
            menu_backup_unmark,
            n,
            "",
            "Move up and remove marks from that line."
        ),
        cmd!(
            "Buffer-menu-execute",
            menu_execute,
            n,
            "",
            "Save and kill the buffers marked with S and D."
        ),
        cmd!(
            "Buffer-menu-not-modified",
            menu_not_modified,
            n,
            "&optional ARG",
            "Mark the buffer on this line as unmodified."
        ),
        cmd!(
            "Buffer-menu-toggle-read-only",
            menu_toggle_read_only,
            n,
            "",
            "Toggle read-only status of the buffer on this line."
        ),
        cmd!(
            "Buffer-menu-revert",
            menu_revert,
            n,
            "",
            "Refresh the buffer menu."
        ),
    ]
}

/// Emacs's `other-buffer`: the most recently selected buffer other than
/// `b`, preferring ones not shown in any window.
pub fn other_buffer(ed: &mut Editor, b: BufferId, visible_ok: bool) -> BufferId {
    let shown: Vec<BufferId> = ed.tree.leaves().iter().map(|&w| ed.win(w).buffer).collect();
    let candidates: Vec<BufferId> = ed
        .buffer_list
        .iter()
        .copied()
        .filter(|&x| x != b && x != ed.minibuffer && !ed.buf(x).name.starts_with(' '))
        .collect();
    if let Some(&x) = candidates.iter().find(|x| visible_ok || !shown.contains(x)) {
        return x;
    }
    if let Some(&x) = candidates.first() {
        return x;
    }
    ed.get_buffer_create("*scratch*", BufferKind::Scratch, Mode::Text)
}

/// Shows `b` in the selected window and records it as most recent.
pub fn switch_to_buffer_in_selected(ed: &mut Editor, b: BufferId) {
    let w = ed.selected;
    let w = if w == ed.mini_window {
        ed.mini
            .as_ref()
            .map(|m| m.selected_window)
            .unwrap_or(ed.tree.leaves()[0])
    } else {
        w
    };
    ed.set_window_buffer(w, b);
    if w == ed.selected {
        ed.current = b;
    }
    ed.record_buffer(b);
    crate::files::check_changed_on_disk(ed, b);
}

fn read_buffer_to_switch(ed: &mut Editor, prompt: &str) -> Result<BufferId, CmdError> {
    let cur = ed.current;
    let default = other_buffer(ed, cur, false);
    let default_name = ed.buf(default).name.clone();
    // The current buffer isn't offered (`read-buffer-to-switch`).
    let names: Vec<String> = ed
        .buffer_list
        .iter()
        .filter(|&&b| b != cur)
        .map(|&b| ed.buf(b).name.clone())
        .filter(|n| !n.starts_with(' '))
        .collect();
    let p = format_prompt(prompt, Some(&default_name));
    let completer = crate::minibuffer::Completer {
        table: ed.buffer_table(names),
        require: ed.confirm_nonexistent(),
        annotations: Default::default(),
    };
    let name = ed.completing_read_with(&p, completer, "", HistKind::Buffer, vec![default_name])?;
    Ok(match ed.find_buffer(&name) {
        Some(b) => b,
        None => {
            let b = ed.create_buffer(&name, BufferKind::Special, Mode::Text);
            let dir = ed.buf(cur).default_directory.clone();
            ed.buf_mut(b).default_directory = dir;
            b
        }
    })
}

pub fn switch_to_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = read_buffer_to_switch(ed, "Switch to buffer")?;
    switch_to_buffer_in_selected(ed, b);
    Ok(())
}

pub fn switch_to_buffer_other_window(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = read_buffer_to_switch(ed, "Switch to buffer in other window")?;
    let w = crate::commands::windows::pop_to_buffer_other_window(ed, b);
    ed.select_window(w);
    Ok(())
}

/// Kills buffer `b` after confirmation; returns false if the user said
/// no.
pub fn kill_buffer_confirmed(ed: &mut Editor, b: BufferId) -> Result<bool, CmdError> {
    if !kill_buffer_query(ed, b)? {
        return Ok(false);
    }
    kill_buffer_asking_if_modified(ed, b)
}

/// Whether `b` may be killed, as `kill-buffer-query-functions` say, which
/// Emacs runs first: only `process-kill-buffer-query-function`, which
/// asks about a running process.
pub fn kill_buffer_query(ed: &mut Editor, b: BufferId) -> Result<bool, CmdError> {
    if ed.procs.for_buffer(b).is_some() {
        let name = crate::compile::mode::prin1_string(&ed.buf(b).name);
        return ed.yes_or_no_p(&format!("Buffer {name} has a running process; kill it?"));
    }
    Ok(true)
}

/// Kills `b`, asking first if it is a modified file buffer, as
/// `kill-buffer` does after its query functions; returns false if the
/// user said no.
pub fn kill_buffer_asking_if_modified(ed: &mut Editor, b: BufferId) -> Result<bool, CmdError> {
    if ed.buf(b).is_file_buffer()
        && ed.buf(b).is_modified()
        && ed.get::<crate::settings::s::UseShortAnswers>()
    {
        let name = ed.buf(b).name.clone();
        let answer = ed.read_multiple_choice(
            &format!("Buffer {name} modified; kill anyway?"),
            &[
                ('y', "yes", "kill buffer without saving"),
                ('n', "no", "exit without doing anything"),
                (
                    's',
                    "save and then kill",
                    "save the buffer and then kill it",
                ),
            ],
        )?;
        // Anything but yes or no saves first, no answer (RET) too.
        match answer {
            Some('y') => {}
            Some('n') => return Ok(false),
            _ => crate::commands::files::save_buffer_impl(ed, b)?,
        }
    } else if ed.buf(b).is_file_buffer() && ed.buf(b).is_modified() {
        // `read-multiple-choice` in its long form, which the oracle Emacs uses
        // without `use-short-answers`.
        let name = ed.buf(b).name.clone();
        let prompt = format!("Buffer {name} modified; kill anyway? (yes/no/save and then kill) ");
        let choices = vec![
            "yes".to_string(),
            "no".to_string(),
            "save and then kill".to_string(),
        ];
        let answer = ed.completing_read(
            &prompt,
            choices,
            Require::Yes,
            "",
            HistKind::YesOrNo,
            Vec::new(),
        )?;
        // As in the short form, anything but yes or no (RET: nothing)
        // saves first.
        match answer.as_str() {
            "no" => return Ok(false),
            "yes" => {}
            _ => crate::commands::files::save_buffer_impl(ed, b)?,
        }
    }
    kill_buffer_internal(ed, b);
    Ok(true)
}

/// Kills `b` without asking: other windows switch away from it.
pub fn kill_buffer_internal(ed: &mut Editor, b: BufferId) {
    if b == ed.minibuffer || !ed.buffers.contains_key(b) {
        return;
    }
    // Its processes are hung up on, as Emacs's `kill_buffer_processes`
    // has it.
    let procs: Vec<_> = ed
        .procs
        .procs
        .values()
        .filter(|p| p.buffer == b)
        .map(|p| p.id)
        .collect();
    for id in procs {
        ed.hang_up_process(id);
    }
    crate::lsp::killed(ed, b);
    crate::lsp::xref::killed(ed, b);
    crate::commands::occur::clear(ed, b);
    ed.check_markers(b);
    super::register::killed(ed, b);
    crate::files::delete_auto_save(ed, b);
    let replacement = other_buffer(ed, b, true);
    for w in ed.windows_showing(b) {
        // Prefer the window's previous buffer.
        let prev = ed
            .win(w)
            .prev_buffers
            .iter()
            .rev()
            .map(|p| p.buffer)
            .find(|&p| p != b && ed.buffers.contains_key(p));
        ed.set_window_buffer(w, prev.unwrap_or(replacement));
    }
    // Forget it in every window's history.
    let ws: Vec<_> = ed.windows.keys().collect();
    for w in ws {
        ed.win_mut(w).prev_buffers.retain(|p| p.buffer != b);
        ed.win_mut(w).next_buffers.retain(|&x| x != b);
    }
    let base = ed
        .buf(b)
        .file
        .as_ref()
        .and_then(|f| f.path.file_name().map(|n| n.to_string_lossy().into_owned()));
    ed.buffer_list.retain(|&x| x != b);
    ed.buffers.remove(b);
    if ed.current == b {
        ed.current = ed.win(ed.selected).buffer;
    }
    if let Some(base) = base {
        crate::files::rename_uniquified(ed, &base);
    }
    if ed.buffer_list.is_empty() {
        let s = ed.get_buffer_create("*scratch*", BufferKind::Scratch, Mode::Text);
        let w = ed.selected;
        ed.set_window_buffer(w, s);
    }
}

pub fn kill_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let cur = ed.current;
    let name = ed.buf(cur).name.clone();
    let n = ed.read_buffer("Kill buffer", Some(&name), true)?;
    let Some(b) = ed.find_buffer(&n) else {
        return Err(CmdError::user(format!("No such buffer {n}")));
    };
    kill_buffer_confirmed(ed, b)?;
    Ok(())
}

pub fn kill_current_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    kill_buffer_confirmed(ed, b)?;
    Ok(())
}

pub fn bury_buffer_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    ed.bury_buffer(b);
    let o = other_buffer(ed, b, false);
    switch_to_buffer_in_selected(ed, o);
    Ok(())
}

/// `switch-to-prev-buffer` for the selected window.
pub fn previous_buffer(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.selected == ed.mini_window {
        return Err(CmdError::user("Cannot switch buffers in minibuffer window"));
    }
    for _ in 0..arg.count().max(1) {
        let w = ed.selected;
        let cur = ed.win(w).buffer;
        let prev = ed
            .win(w)
            .prev_buffers
            .iter()
            .rev()
            .map(|p| p.buffer)
            .find(|&p| p != cur && ed.buffers.contains_key(p));
        let target =
            match prev {
                Some(p) => p,
                None => {
                    // Fall back to the least recently used other buffer.
                    let shown: Vec<BufferId> =
                        ed.tree.leaves().iter().map(|&x| ed.win(x).buffer).collect();
                    match ed.buffer_list.iter().copied().find(|&b| {
                        b != cur && !shown.contains(&b) && !ed.buf(b).name.starts_with(' ')
                    }) {
                        Some(b) => b,
                        None => return Err(CmdError::user("No previous buffer")),
                    }
                }
            };
        ed.win_mut(w).next_buffers.push(cur);
        ed.set_window_buffer(w, target);
        // `set_window_buffer` pushed `cur` onto the history; going back
        // shouldn't make the target the most recent previous buffer.
        let win = ed.win_mut(w);
        if let Some(i) = win.prev_buffers.iter().position(|p| p.buffer == cur) {
            let p = win.prev_buffers.remove(i);
            win.prev_buffers.insert(0, p);
        }
    }
    Ok(())
}

pub fn next_buffer(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.selected == ed.mini_window {
        return Err(CmdError::user("Cannot switch buffers in minibuffer window"));
    }
    for _ in 0..arg.count().max(1) {
        let w = ed.selected;
        let cur = ed.win(w).buffer;
        let target =
            match ed.win_mut(w).next_buffers.pop() {
                Some(b) if ed.buffers.contains_key(b) => b,
                _ => {
                    let shown: Vec<BufferId> =
                        ed.tree.leaves().iter().map(|&x| ed.win(x).buffer).collect();
                    // The least recently shown buffer.
                    match ed.buffer_list.iter().rev().copied().find(|&b| {
                        b != cur && !shown.contains(&b) && !ed.buf(b).name.starts_with(' ')
                    }) {
                        Some(b) => b,
                        None => return Err(CmdError::user("No next buffer")),
                    }
                }
            };
        ed.set_window_buffer(w, target);
    }
    Ok(())
}

pub fn rename_buffer(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let cur_name = ed.cur().name.clone();
    let name = ed.read_string(
        "Rename buffer (to new name): ",
        Some(&cur_name),
        HistKind::Buffer,
    )?;
    if name.is_empty() {
        return Err(CmdError::user("Empty string is invalid as a buffer name"));
    }
    let name = if ed.find_buffer(&name).is_some_and(|b| b != ed.current) {
        if !arg.is_none() {
            ed.generate_new_buffer_name(&name)
        } else {
            return Err(CmdError::user(format!("Buffer name ‘{name}’ is in use")));
        }
    } else {
        name
    };
    let cur = ed.current;
    ed.buf_mut(cur).name = name;
    ed.buf_mut(cur).uniquify = false;
    Ok(())
}

pub fn rename_uniquely(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let cur = ed.current;
    let name = ed.cur().name.clone();
    // A `<N>` at the end goes, unless the file's name has it.
    let numbered = name.strip_suffix('>').and_then(|s| {
        let i = s.rfind('<')?;
        let digits = &s[i + 1..];
        (!digits.is_empty() && digits.bytes().all(|d| d.is_ascii_digit())).then_some(i)
    });
    let file_name = ed
        .cur()
        .file
        .as_ref()
        .and_then(|f| f.path.file_name())
        .map(|n| n.to_string_lossy().into_owned());
    let base = match numbered {
        Some(i) if file_name.as_deref() != Some(name.as_str()) => &name[..i],
        _ => &name,
    };
    if base.is_empty() {
        return Err(CmdError::user("Empty string is invalid as a buffer name"));
    }
    let new = ed.generate_new_buffer_name(base);
    ed.buf_mut(cur).name = new;
    ed.buf_mut(cur).uniquify = false;
    Ok(())
}

pub fn insert_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    // The other window's buffer is offered, or with one window, the
    // buffer `other-buffer` gives.
    let cycle = crate::commands::windows::window_cycle(ed);
    let next = cycle
        .iter()
        .position(|&w| w == ed.selected)
        .map(|i| cycle[(i + 1) % cycle.len()]);
    let default = match next {
        Some(w) if w != ed.selected => ed.win(w).buffer,
        _ => other_buffer(ed, ed.current, false),
    };
    let default_name = ed.buf(default).name.clone();
    let name = ed.read_buffer("Insert buffer", Some(&default_name), true)?;
    let b = ed
        .find_buffer(&name)
        .ok_or_else(|| CmdError::user(format!("No such buffer {name}")))?;
    let text = ed.buf(b).contents();
    let pt = ed.point();
    ed.insert_at(pt, &text)?;
    ed.set_point(pt);
    ed.push_mark(pt + text.len(), false, false);
    Ok(())
}

pub fn not_modified(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let modified = !arg.is_none();
    ed.cur_mut().text.set_modified(modified);
    ed.message(if modified {
        "Modification-flag set"
    } else {
        "Modification-flag cleared"
    });
    Ok(())
}

// ----------------------------------------------------------------
// The buffer menu (`C-x C-b`).

fn menu_text(
    ed: &Editor,
    entries: &[BufferId],
    marks: &[char],
    current: Option<BufferId>,
) -> (String, String) {
    let names: Vec<&str> = entries.iter().map(|&b| ed.buf(b).name.as_str()).collect();
    let longest = names
        .iter()
        .map(|n| unicode_width::UnicodeWidthStr::width(*n))
        .max()
        .unwrap_or(0);
    let name_width = longest.max(19).min((ed.tree.width as usize / 2).max(19));
    let header = format!(
        " CRM {:<name_width$} {:>7} {:<16} File",
        "Buffer", "Size", "Mode"
    );
    let mut text = String::new();
    for (i, &b) in entries.iter().enumerate() {
        let buf = ed.buf(b);
        let c = if marks[i] != ' ' {
            marks[i]
        } else if Some(b) == current {
            '.'
        } else {
            ' '
        };
        let r = if buf.is_read_only() { '%' } else { ' ' };
        let m = if buf.is_modified() { '*' } else { ' ' };
        let file = buf
            .file
            .as_ref()
            .map(|f| ed.abbreviate(&f.path))
            .unwrap_or_default();
        let line = format!(
            " {c}{r}{m} {:<name_width$} {:>7} {:<16} {}",
            buf.name,
            buf.text.char_count(),
            buf.mode_name(),
            file
        );
        text.push_str(line.trim_end());
        text.push('\n');
    }
    (header, text)
}

/// Fills the `*Buffer List*` buffer.
fn refresh_menu(ed: &mut Editor, menu: BufferId, files_only: bool, current: Option<BufferId>) {
    let entries: Vec<BufferId> = ed
        .buffer_list
        .iter()
        .copied()
        .filter(|&b| {
            b != menu
                && !ed.buf(b).name.starts_with(' ')
                && (!files_only || ed.buf(b).is_file_buffer())
        })
        .collect();
    let old_marks: std::collections::HashMap<BufferId, char> = ed
        .buf(menu)
        .menu
        .as_ref()
        .map(|m| {
            m.entries
                .iter()
                .copied()
                .zip(m.marks.iter().copied())
                .collect()
        })
        .unwrap_or_default();
    let marks: Vec<char> = entries
        .iter()
        .map(|b| old_marks.get(b).copied().unwrap_or(' '))
        .collect();
    let current = current.or_else(|| ed.buf(menu).menu.as_ref().and_then(|m| m.current));
    let (header, text) = menu_text(ed, &entries, &marks, current);
    let pt = ed.buf(menu).point();
    let mb = ed.buf_mut(menu);
    mb.set_contents(&text);
    mb.text.set_modified(false);
    mb.header_line = Some(header);
    mb.menu = Some(crate::buffer::BufferMenu {
        entries,
        marks,
        files_only,
        current,
    });
    let len = mb.len();
    mb.text.set_point(pt.min(len));
}

pub fn list_buffers(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let cur = ed.current;
    let menu = ed.get_buffer_create("*Buffer List*", BufferKind::BufferList, Mode::BufferMenu);
    refresh_menu(ed, menu, !arg.is_none(), Some(cur));
    // Point starts on the first line.
    ed.buf_mut(menu).text.set_point(0);
    crate::commands::windows::display_buffer(ed, menu);
    Ok(())
}

fn menu_line_buffer(ed: &Editor) -> Option<(usize, BufferId)> {
    let b = ed.cur();
    let menu = b.menu.as_ref()?;
    let line = b.text.line_of(b.point());
    menu.entries
        .get(line)
        .map(|&x| (line, x))
        .filter(|(_, x)| ed.buffers.contains_key(*x))
}

fn menu_buffer_or_error(ed: &Editor) -> Result<(usize, BufferId), CmdError> {
    menu_line_buffer(ed).ok_or_else(|| CmdError::user("No buffer on this line"))
}

fn menu_set_mark(ed: &mut Editor, line: usize, c: char) {
    let menu = ed.current;
    if let Some(m) = ed.buf_mut(menu).menu.as_mut()
        && line < m.marks.len()
    {
        m.marks[line] = c;
    }
    let pt = ed.buf(menu).point();
    refresh_menu(
        ed,
        menu,
        ed.buf(menu).menu.as_ref().is_some_and(|m| m.files_only),
        None,
    );
    ed.buf_mut(menu).text.set_point(pt);
}

pub fn menu_this_window(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (_, b) = menu_buffer_or_error(ed)?;
    switch_to_buffer_in_selected(ed, b);
    Ok(())
}

pub fn menu_other_window(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (_, b) = menu_buffer_or_error(ed)?;
    let w = crate::commands::windows::pop_to_buffer_other_window(ed, b);
    ed.select_window(w);
    Ok(())
}

pub fn menu_switch_other_window(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (_, b) = menu_buffer_or_error(ed)?;
    crate::commands::windows::pop_to_buffer_other_window(ed, b);
    Ok(())
}

pub fn menu_1_window(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (_, b) = menu_buffer_or_error(ed)?;
    switch_to_buffer_in_selected(ed, b);
    crate::commands::windows::delete_other_windows(ed, PrefixArg::None)
}

fn move_lines(ed: &mut Editor, n: i64) {
    crate::commands::motion::forward_line(ed, n);
}

pub fn menu_delete(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    for _ in 0..arg.count().max(1) {
        let Some((line, _)) = menu_line_buffer(ed) else {
            break;
        };
        menu_set_mark(ed, line, 'D');
        move_lines(ed, 1);
    }
    Ok(())
}

pub fn menu_delete_backwards(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    for _ in 0..arg.count().max(1) {
        let Some((line, _)) = menu_line_buffer(ed) else {
            break;
        };
        menu_set_mark(ed, line, 'D');
        move_lines(ed, -1);
    }
    Ok(())
}

pub fn menu_save(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (line, _) = menu_buffer_or_error(ed)?;
    menu_set_mark(ed, line, 'S');
    move_lines(ed, 1);
    Ok(())
}

pub fn menu_unmark(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (line, _) = menu_buffer_or_error(ed)?;
    menu_set_mark(ed, line, ' ');
    move_lines(ed, 1);
    Ok(())
}

pub fn menu_backup_unmark(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    move_lines(ed, -1);
    if let Some((line, _)) = menu_line_buffer(ed) {
        menu_set_mark(ed, line, ' ');
    }
    Ok(())
}

pub fn menu_execute(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let menu = ed.current;
    let Some(m) = ed.buf(menu).menu.clone() else {
        return Ok(());
    };
    // A buffer not killed after all keeps its mark, so that `x` asks
    // again.
    let mut kept = Vec::new();
    for (b, mark) in m.entries.iter().zip(m.marks.iter()) {
        if !ed.buffers.contains_key(*b) {
            continue;
        }
        match mark {
            'S' => {
                ed.with_buffer(*b, |ed| crate::commands::files::save_buffer_impl(ed, *b))?;
            }
            'D' if !kill_buffer_confirmed(ed, *b)? => kept.push(*b),
            _ => {}
        }
    }
    if let Some(mm) = ed.buf_mut(menu).menu.as_mut() {
        for (b, c) in mm.entries.iter().zip(mm.marks.iter_mut()) {
            if !kept.contains(b) {
                *c = ' ';
            }
        }
    }
    refresh_menu(ed, menu, m.files_only, None);
    Ok(())
}

pub fn menu_not_modified(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let (_, b) = menu_buffer_or_error(ed)?;
    ed.buf_mut(b).text.set_modified(!arg.is_none());
    let menu = ed.current;
    let pt = ed.point();
    refresh_menu(ed, menu, false, None);
    ed.set_point(pt);
    Ok(())
}

pub fn menu_toggle_read_only(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (_, b) = menu_buffer_or_error(ed)?;
    if ed.buf(b).mode == Mode::Dired {
        return Err(CmdError::user("Dired buffers are read-only"));
    }
    let ro = ed.buf(b).is_read_only();
    ed.buf_mut(b).text.set_read_only(!ro);
    let menu = ed.current;
    let pt = ed.point();
    refresh_menu(ed, menu, false, None);
    ed.set_point(pt);
    Ok(())
}

pub fn menu_revert(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let menu = ed.current;
    let files_only = ed.buf(menu).menu.as_ref().is_some_and(|m| m.files_only);
    refresh_menu(ed, menu, files_only, None);
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::Harness;
    use noel_text::Insertion;

    #[test]
    fn leaked_markers_are_detected() {
        let mut h = Harness::new()
            .file("a.txt", "abc\n")
            .keys("C-SPC C-f C-x 2");
        let b = h.ed.current;
        assert_eq!(h.ed.leaked_markers(b), 0);
        let m = h.ed.cur_mut().text.add_marker(1, Insertion::StayBefore);
        assert_eq!(h.ed.leaked_markers(b), 1);
        if cfg!(debug_assertions) {
            let killed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                super::kill_buffer_internal(&mut h.ed, b)
            }));
            assert!(killed.is_err());
        }
        h.ed.cur_mut().text.remove_marker(m);
        h.type_keys("C-x 0 C-x k RET");
        assert!(!h.ed.buffers.contains_key(b));
    }
}
