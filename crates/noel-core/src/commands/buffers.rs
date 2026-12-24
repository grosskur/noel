//! Buffer commands and the buffer menu (design §9.2).

use crate::buffer::{BufferId, BufferKind, BufferMenu, BufferMenuEntry, Mode};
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
            "Remove marks from the buffer on this line and move down.\nWith a prefix argument, move up instead."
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

/// When a window runs out of history, visit buffers it has never
/// displayed. Previous starts at the least recent end of the frame
/// list, next at the most recent. Once all have been seen, wrap.
fn unvisited_buffer(ed: &Editor, backwards: bool) -> Option<BufferId> {
    let win = ed.selected_window();
    let unseen = |&b: &BufferId| {
        b != win.buffer
            && !ed.buf(b).name.starts_with(' ')
            && !win.prev_buffers.iter().any(|p| p.buffer == b)
    };
    let mut candidates = ed.buffer_list.iter().copied();
    let b = if backwards {
        candidates.rfind(unseen)
    } else {
        candidates.find(unseen)
    };
    b.or_else(|| win.prev_buffers.first().map(|p| p.buffer))
}

pub fn bury_buffer_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    ed.bury_buffer(b);
    let w = ed.selected;
    if !ed.in_minibuffer() && ed.win(w).buffer == b {
        // Restoring this window's previous buffer need not make it the
        // most recently visited buffer in the whole frame.
        let target = ed
            .win(w)
            .prev_buffers
            .last()
            .map(|p| p.buffer)
            .unwrap_or_else(|| other_buffer(ed, b, true));
        ed.win_mut(w).next_buffers.clear();
        ed.set_window_buffer(w, target);
        super::windows::unrecord_window_buffer(ed, w, b);
    }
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
        let win = ed.win(w);
        let target = win
            .prev_buffers
            .iter()
            .rev()
            .map(|p| p.buffer)
            .find(|p| !win.next_buffers.contains(p))
            .or_else(|| unvisited_buffer(ed, true))
            .ok_or_else(|| CmdError::user("No previous buffer"))?;
        let next = &mut ed.win_mut(w).next_buffers;
        next.retain(|&b| b != cur);
        next.push(cur);
        ed.set_window_buffer(w, target);
    }
    Ok(())
}

pub fn next_buffer(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.selected == ed.mini_window {
        return Err(CmdError::user("Cannot switch buffers in minibuffer window"));
    }
    for _ in 0..arg.count().max(1) {
        let w = ed.selected;
        let target = ed
            .win_mut(w)
            .next_buffers
            .pop()
            .or_else(|| unvisited_buffer(ed, false))
            .ok_or_else(|| CmdError::user("No next buffer"))?;
        ed.set_window_buffer(w, target);
    }
    Ok(())
}

fn rename_current(ed: &mut Editor, name: String) {
    let buf = ed.cur_mut();
    buf.name = name;
    buf.uniquify = false;
    if buf.file.is_none() {
        crate::files::relocate_auto_save(ed, ed.current);
    }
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
    rename_current(ed, name);
    Ok(())
}

pub fn rename_uniquely(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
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
    rename_current(ed, new);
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
    // Only copy the source's accessible text. Take the snapshot before
    // insertion since the user may have chosen the current buffer.
    let source = &ed.buf(b).text;
    let text = source.slice_string(source.point_min()..source.point_max());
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

fn menu_flags(ed: &Editor, row: BufferMenuEntry) -> String {
    let buf = ed.buf(row.buffer);
    let c = if row.delete {
        'D'
    } else if row.current {
        '.'
    } else {
        ' '
    };
    let r = if buf.is_read_only() { '%' } else { ' ' };
    let m = if row.save {
        'S'
    } else if buf.is_modified() {
        '*'
    } else {
        ' '
    };
    format!("{c}{r}{m}")
}

/// Redrawing can change both row widths and order. Keep the character
/// offset on the chosen line, even across multibyte buffer names.
fn draw_menu(ed: &mut Editor, menu: BufferId, rows: BufferMenu, line: usize, modified: bool) {
    let longest = rows
        .entries
        .iter()
        .map(|row| unicode_width::UnicodeWidthStr::width(ed.buf(row.buffer).name.as_str()))
        .max()
        .unwrap_or(0);
    let name_width = longest.max(19).min((ed.tree.width as usize / 2).max(19));
    let header = format!(
        "CRM {:<name_width$} {:>7} {:<16} File",
        "Buffer", "Size", "Mode"
    );
    let mut text = String::new();
    let mut props = Vec::with_capacity(rows.entries.len());
    for row in &rows.entries {
        let buf = ed.buf(row.buffer);
        let file = buf
            .file
            .as_ref()
            .map(|f| ed.abbreviate(&f.path))
            .unwrap_or_default();
        let start = text.len() + 4;
        props.push((
            start..start + buf.name.len(),
            smallvec::smallvec!["buffer-menu-buffer"],
        ));
        let width = unicode_width::UnicodeWidthStr::width(buf.name.as_str());
        let pad = name_width.saturating_sub(width);
        let line = format!(
            "{} {}{:pad$} {:>7} {:<16} {}",
            menu_flags(ed, *row),
            buf.name,
            "",
            buf.text.char_count(),
            buf.mode_name(),
            file
        );
        text.push_str(&line);
        text.push('\n');
    }
    let mb = ed.buf_mut(menu);
    let t = &mb.text;
    let col = t.char_index(t.point()) - t.char_index(t.bol(t.point()));
    mb.set_contents(&text);
    mb.props = props;
    mb.header_line = Some(header);
    mb.menu = Some(rows);
    let t = &mut mb.text;
    t.set_read_only(true);
    t.set_undo_enabled(false);
    t.set_modified(modified);
    let pos = t.pos_of_char_index(t.char_index(t.line_start(line)) + col);
    t.set_point(pos.min(t.line_end(line)));
}

/// Only listing or reverting rebuilds the rows from the buffer list.
fn refresh_menu(ed: &mut Editor, menu: BufferId, files_only: bool, current: Option<BufferId>) {
    let entries = ed
        .buffer_list
        .iter()
        .copied()
        .filter(|&b| {
            b != menu
                && !ed.buf(b).name.starts_with(' ')
                && (!files_only || ed.buf(b).is_file_buffer())
        })
        .map(|buffer| BufferMenuEntry {
            buffer,
            current: Some(buffer) == current,
            delete: false,
            save: false,
        })
        .collect::<Vec<_>>();
    let line = menu_line_buffer(ed)
        .and_then(|(_, b)| entries.iter().position(|row| row.buffer == b))
        .unwrap_or(0);
    draw_menu(
        ed,
        menu,
        BufferMenu {
            entries,
            files_only,
        },
        line,
        false,
    );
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
        .map(|row| (line, row.buffer))
        .filter(|(_, x)| ed.buffers.contains_key(*x))
}

fn menu_buffer_or_error(ed: &Editor) -> Result<(usize, BufferId), CmdError> {
    menu_line_buffer(ed).ok_or_else(|| CmdError::user("No buffer on this line"))
}

/// Marking a row should leave every other row and window position intact.
fn menu_mark(ed: &mut Editor, change: impl FnOnce(&mut BufferMenuEntry)) -> CmdResult {
    let Some((line, _)) = menu_line_buffer(ed) else {
        return Ok(());
    };
    let mut row = ed.cur().menu.as_ref().unwrap().entries[line];
    change(&mut row);
    let flags = menu_flags(ed, row);
    let t = &ed.cur().text;
    let start = t.line_start(line);
    let end = t.pos_of_char_index(t.char_index(start) + 3);
    if end > t.line_end(line) {
        return Err(CmdError::user("Invalid buffer menu entry"));
    }
    ed.cur_mut()
        .with_writable(|t| t.replace_in_place(start..end, &flags))
        .map_err(|e| ed.text_error(ed.current, e))?;
    ed.cur_mut().menu.as_mut().unwrap().entries[line] = row;
    Ok(())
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
    ed.bury_buffer(ed.current);
    switch_to_buffer_in_selected(ed, b);
    crate::commands::windows::delete_other_windows(ed, PrefixArg::None)
}

fn move_lines(ed: &mut Editor, n: i64) {
    crate::commands::motion::forward_line(ed, n);
}

fn mark_deletions(ed: &mut Editor, n: i64) -> CmdResult {
    let step = if n < 0 { -1 } else { 1 };
    for _ in 0..n.unsigned_abs().max(1) {
        let pt = ed.point();
        menu_mark(ed, |row| row.delete = true)?;
        move_lines(ed, step);
        if ed.point() == pt {
            break;
        }
    }
    Ok(())
}

pub fn menu_delete(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    mark_deletions(ed, arg.count())
}

pub fn menu_delete_backwards(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    mark_deletions(ed, arg.count().saturating_neg())
}

pub fn menu_save(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    menu_mark(ed, |row| row.save = true)?;
    move_lines(ed, 1);
    Ok(())
}

fn unmark(row: &mut BufferMenuEntry) {
    row.current = false;
    row.delete = false;
    row.save = false;
}

pub fn menu_unmark(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    menu_mark(ed, unmark)?;
    move_lines(ed, if arg.is_none() { 1 } else { -1 });
    Ok(())
}

pub fn menu_backup_unmark(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    move_lines(ed, -1);
    menu_mark(ed, unmark)
}

pub fn menu_execute(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let menu = ed.current;
    let Some(mut rows) = ed.buf(menu).menu.clone() else {
        return Ok(());
    };
    let line = ed.cur().text.line_of(ed.point());
    // Save before killing, including buffers that carry both marks.
    for row in &mut rows.entries {
        let b = row.buffer;
        if row.save && ed.buffers.contains_key(b) {
            if ed.buf(b).is_modified() {
                ed.with_buffer(b, |ed| crate::commands::files::save_buffer_impl(ed, b))?;
            }
            row.save = false;
        }
    }
    for row in &rows.entries {
        if row.delete && ed.buffers.contains_key(row.buffer) {
            kill_buffer_confirmed(ed, row.buffer)?;
        }
    }
    // A refused kill keeps its D. Each removed row above point moves
    // the current row up by one.
    let line = rows
        .entries
        .iter()
        .take(line)
        .filter(|row| ed.buffers.contains_key(row.buffer))
        .count();
    rows.entries
        .retain(|row| ed.buffers.contains_key(row.buffer));
    draw_menu(ed, menu, rows, line, ed.buf(menu).is_modified());
    Ok(())
}

pub fn menu_not_modified(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let (_, b) = menu_buffer_or_error(ed)?;
    ed.buf_mut(b).text.set_modified(!arg.is_none());
    menu_mark(ed, |row| row.save = false)
}

pub fn menu_toggle_read_only(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (_, b) = menu_buffer_or_error(ed)?;
    if ed.buf(b).mode == Mode::Dired {
        return Err(CmdError::user("Dired buffers are read-only"));
    }
    let ro = ed.buf(b).is_read_only();
    ed.buf_mut(b).text.set_read_only(!ro);
    menu_mark(ed, |_| {})
}

pub fn menu_revert(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let menu = ed.current;
    let Some(m) = ed.buf(menu).menu.as_ref() else {
        return Err(CmdError::user("Not in Buffer Menu mode"));
    };
    refresh_menu(ed, menu, m.files_only, None);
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
