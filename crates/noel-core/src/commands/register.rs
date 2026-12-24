//! Registers. Positions in live buffers are markers. When a file buffer
//! is killed, a register can offer to visit its file again.

use std::collections::BTreeMap;
use std::path::PathBuf;

use noel_text::{Insertion, MarkerId};

use super::{buffers, rectangle, windows};
use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::key::Key;
use crate::window::{Node, WindowId, WindowTree};

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "point-to-register",
            point_to_register,
            n,
            "REGISTER &optional ARG",
            "Save point in REGISTER. With a prefix, save the whole window configuration."
        ),
        cmd!(
            "jump-to-register",
            jump_to_register,
            n,
            "REGISTER &optional DELETE",
            "Visit the position, buffer, file or windows saved in REGISTER."
        ),
        cmd!(
            "copy-to-register",
            copy_to_register,
            n,
            "REGISTER START END &optional DELETE-FLAG REGION",
            "Copy the region into REGISTER. With a prefix, also delete the region."
        ),
        cmd!(
            "append-to-register",
            append_to_register,
            n,
            "REGISTER START END &optional DELETE-FLAG",
            "Append the region to REGISTER, deleting the text with a prefix."
        ),
        cmd!(
            "prepend-to-register",
            prepend_to_register,
            n,
            "REGISTER START END &optional DELETE-FLAG",
            "Prepend the region to REGISTER, deleting the text with a prefix."
        ),
        cmd!(
            "copy-rectangle-to-register",
            copy_rectangle_to_register,
            n,
            "REGISTER START END &optional DELETE-FLAG",
            "Save the rectangle between point and mark in REGISTER. With a prefix, remove it."
        ),
        cmd!(
            "insert-register",
            insert_register,
            CmdFlags::CHANGES,
            "REGISTER &optional ARG",
            "Insert REGISTER, leaving the mark at the start. With a prefix, leave point there."
        ),
        cmd!(
            "number-to-register",
            number_to_register,
            n,
            "NUMBER REGISTER",
            "Store the numeric prefix argument in REGISTER, or read a decimal number at point."
        ),
        cmd!(
            "increment-register",
            increment_register,
            n,
            "PREFIX REGISTER",
            "Add the prefix argument to a number in REGISTER, or append the region to text."
        ),
        cmd!(
            "buffer-to-register",
            buffer_to_register,
            n,
            "BUFFER REGISTER",
            "Save the current buffer in REGISTER. With a prefix, read a buffer name."
        ),
        cmd!(
            "file-to-register",
            file_to_register,
            n,
            "FILE-NAME REGISTER",
            "Save the visited file name in REGISTER. With a prefix, read a file name."
        ),
        cmd!(
            "window-configuration-to-register",
            window_configuration_to_register,
            n,
            "REGISTER",
            "Save the arrangement of windows and their positions in REGISTER."
        ),
        cmd!(
            "frameset-to-register",
            frameset_to_register,
            n,
            "REGISTER",
            "Save the terminal frame's windows in REGISTER."
        ),
        cmd!(
            "view-register",
            view_register,
            n,
            "REGISTER",
            "Display the contents of REGISTER."
        ),
        cmd!(
            "list-registers",
            list_registers,
            n,
            "",
            "Display the contents of all registers."
        ),
    ]
}

#[derive(Default)]
pub(crate) struct Registers {
    values: BTreeMap<Key, Register>,
}

#[derive(Clone)]
enum Register {
    Point(BufferId, MarkerId),
    Buffer(BufferId),
    File(PathBuf),
    // File and character offset. The last field distinguishes a
    // point register from a reference to the whole buffer.
    Closed(PathBuf, usize, bool),
    Text(String),
    Rectangle(Vec<String>),
    Number(i64),
    Windows(Box<Configuration>),
}

#[derive(Clone)]
struct Configuration {
    tree: WindowTree,
    selected: WindowId,
    windows: Vec<SavedWindow>,
    frame_saved: Option<String>,
}

#[derive(Clone)]
struct SavedWindow {
    id: WindowId,
    buffer: BufferId,
    start: MarkerId,
    point: MarkerId,
    hscroll: usize,
}

impl Register {
    fn markers(&self) -> Vec<(BufferId, MarkerId)> {
        match self {
            Register::Point(b, m) => vec![(*b, *m)],
            Register::Windows(c) => c
                .windows
                .iter()
                .flat_map(|w| [(w.buffer, w.start), (w.buffer, w.point)])
                .collect(),
            _ => Vec::new(),
        }
    }
}

pub(crate) fn markers(ed: &Editor, b: BufferId) -> impl Iterator<Item = MarkerId> + '_ {
    ed.registers
        .values
        .values()
        .flat_map(Register::markers)
        .filter_map(move |(id, m)| (id == b).then_some(m))
}

fn store(ed: &mut Editor, key: Key, value: Register) {
    if let Some(old) = ed.registers.values.insert(key, value) {
        for (b, m) in old.markers() {
            if let Some(buf) = ed.buffers.get_mut(b) {
                buf.text.remove_marker(m);
            }
        }
    }
}

pub(crate) fn killed(ed: &mut Editor, b: BufferId) {
    let buf = &ed.buffers[b];
    ed.registers.values.retain(|_, register| {
        let offset = match register {
            Register::Point(id, m) if *id == b => {
                buf.text.marker(*m).map(|p| buf.text.char_index(p))
            }
            Register::Buffer(id) if *id == b => None,
            _ => return true,
        };
        if let Some(f) = &buf.file {
            *register = Register::Closed(
                f.path.clone(),
                offset.unwrap_or_else(|| buf.text.char_index(buf.point())),
                offset.is_some(),
            );
            true
        } else {
            false
        }
    });
}

fn read(ed: &mut Editor, prompt: &str) -> Result<Key, CmdError> {
    let key = ed.read_key(Some(prompt))?;
    if key == Key::ctrl('g') {
        return Err(CmdError::Quit);
    }
    ed.record_command_history();
    Ok(key)
}

fn point_to_register(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if !arg.is_none() {
        return window_configuration_to_register(ed, arg);
    }
    let k = read(ed, "Point to register: ")?;
    let p = ed.point();
    let marker = ed.cur_mut().text.add_marker(p, Insertion::StayBefore);
    store(ed, k, Register::Point(ed.current, marker));
    Ok(())
}

fn buffer_to_register(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let b = if arg.is_none() {
        ed.current
    } else {
        let default = ed.cur().name.clone();
        let name = ed.read_buffer("Store reference to buffer", Some(&default), true)?;
        ed.find_buffer(&name)
            .ok_or_else(|| CmdError::user("No such buffer"))?
    };
    let k = read(ed, "Buffer to register: ")?;
    store(ed, k, Register::Buffer(b));
    Ok(())
}

fn file_to_register(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let path = if arg.is_none() {
        ed.cur()
            .file
            .as_ref()
            .map(|f| f.path.clone())
            .unwrap_or_else(|| ed.cur().default_directory.clone())
    } else {
        ed.read_file_name("File: ", None, None, false, None)?
    };
    let k = read(ed, "File to register: ")?;
    store(ed, k, Register::File(path));
    Ok(())
}

fn window_configuration_to_register(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    save_configuration(ed, false)
}

fn frameset_to_register(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    save_configuration(ed, true)
}

fn save_configuration(ed: &mut Editor, frame: bool) -> CmdResult {
    let prompt = if frame {
        "Frameset to register: "
    } else {
        "Window configuration to register: "
    };
    let k = read(ed, prompt)?;
    if !ed.tree.leaves().contains(&ed.selected) {
        return Err(CmdError::user("Cannot save windows in the minibuffer"));
    }
    let windows = ed
        .tree
        .leaves()
        .into_iter()
        .map(|id| {
            let buffer = ed.win(id).buffer;
            let hscroll = ed.win(id).hscroll;
            let start = ed.window_start(id);
            let point = ed.window_point(id);
            let text = &mut ed.buf_mut(buffer).text;
            SavedWindow {
                id,
                buffer,
                hscroll,
                start: text.add_marker(start, Insertion::StayBefore),
                point: text.add_marker(point, Insertion::StayBefore),
            }
        })
        .collect();
    let cfg = Configuration {
        tree: ed.tree.clone(),
        selected: ed.selected,
        windows,
        frame_saved: frame.then(crate::display::modeline::current_time_string),
    };
    store(ed, k, Register::Windows(Box::new(cfg)));
    Ok(())
}

fn restore(ed: &mut Editor, mut cfg: Configuration) -> CmdResult {
    // The old IDs name leaves in the saved tree only. Rebuild them at
    // the current frame size, even if those windows have since gone away.
    fn remap(node: &mut Node, from: WindowId, to: WindowId) {
        match node {
            Node::Leaf(w) if *w == from => *w = to,
            Node::Split { children, .. } => {
                for (child, _) in children {
                    remap(child, from, to);
                }
            }
            _ => {}
        }
    }
    if ed.in_minibuffer() {
        return Err(CmdError::user("Cannot restore windows in the minibuffer"));
    }
    if cfg
        .windows
        .iter()
        .any(|w| w.id == cfg.selected && !ed.buffers.contains_key(w.buffer))
    {
        return Err(CmdError::user("Marker does not point anywhere"));
    }
    let fallback = ed.current;
    let mut selected = ed.selected;
    for w in cfg.windows {
        let b = ed.buffers.get(w.buffer);
        let buffer = if b.is_some() { w.buffer } else { fallback };
        let start = b.and_then(|b| b.text.marker(w.start)).unwrap_or(0);
        let point = b.and_then(|b| b.text.marker(w.point)).unwrap_or(0);
        let new = ed.make_window(buffer);
        ed.set_window_start(new, start);
        ed.set_window_point(new, point);
        ed.win_mut(new).hscroll = w.hscroll;
        if w.id == cfg.selected {
            selected = new;
        }
        remap(&mut cfg.tree.root, w.id, new);
    }
    cfg.tree
        .set_size(ed.tree.width, ed.tree.height, ed.min_size());
    let old = std::mem::replace(&mut ed.tree, cfg.tree);
    ed.select_window(selected);
    for w in old.leaves() {
        ed.free_window(w);
    }
    ed.needs_redisplay = true;
    Ok(())
}

fn jump_to_register(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let k = read(ed, "Jump to register: ")?;
    let (b, point) = match ed.registers.values.get(&k).cloned() {
        Some(Register::Point(id, m)) => (id, ed.buf(id).text.marker(m)),
        Some(Register::Buffer(id)) => (id, None),
        Some(Register::File(path)) => (crate::files::find_file_noselect(ed, &path)?, None),
        Some(Register::Closed(path, offset, is_position)) => {
            if !ed.y_or_n_p(&format!("Visit file {} again?", path.display()))? {
                return Err(CmdError::user("Register access aborted"));
            }
            let b = crate::files::find_file_noselect(ed, &path)?;
            let t = &ed.buf(b).text;
            let p = t.pos_of_char_index(offset.min(t.char_count()));
            ed.buf_mut(b).text.set_point(p);
            let value = if is_position {
                Register::Point(b, ed.buf_mut(b).text.add_marker(p, Insertion::StayBefore))
            } else {
                Register::Buffer(b)
            };
            store(ed, k, value);
            (b, None)
        }
        Some(Register::Windows(cfg)) => return restore(ed, *cfg),
        _ => {
            return Err(CmdError::user(
                "Register doesn’t contain a buffer position or configuration",
            ));
        }
    };
    if b != ed.current {
        buffers::switch_to_buffer_in_selected(ed, b);
    }
    if let Some(p) = point
        && ed.point() != p
    {
        ed.push_mark(ed.point(), false, false);
        if ed.cur().text.clip(p) != p {
            ed.cur_mut().text.widen();
        }
        ed.set_point(p);
    }
    Ok(())
}

fn number_to_register(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let k = read(ed, "Number to register: ")?;
    let n = if arg.is_none() {
        let t = &ed.cur().text;
        let first = ed.point();
        let mut digits = first;
        while digits < t.point_max() && t.byte_at(digits).is_some_and(|c| c.is_ascii_whitespace()) {
            digits += 1;
        }
        let mut end = digits;
        if end < t.point_max() && t.byte_at(end) == Some(b'-') {
            end += 1;
        }
        let start = end;
        while end < t.point_max() && t.byte_at(end).is_some_and(|c| c.is_ascii_digit()) {
            end += 1;
        }
        // The match can cross a newline. The number conversion itself
        // skips only horizontal space at the original point.
        let n = if end == start {
            end = first;
            0
        } else if t.line_of(first) != t.line_of(digits) {
            0
        } else {
            t.slice_string(digits..end)
                .parse()
                .map_err(|_| CmdError::user("Number out of range"))?
        };
        ed.set_point(end);
        n
    } else {
        arg.count()
    };
    store(ed, k, Register::Number(n));
    Ok(())
}

fn increment_register(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let k = read(ed, "Increment register: ")?;
    match ed.registers.values.get_mut(&k) {
        Some(Register::Number(n)) => {
            *n = n
                .checked_add(arg.count())
                .ok_or_else(|| CmdError::user("Number out of range"))?;
            Ok(())
        }
        None | Some(Register::Text(_)) => append(ed, k, !arg.is_none(), false),
        _ => Err(CmdError::user("Register does not contain a number or text")),
    }
}

fn copy_to_register(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.cur().rectangle_mark && ed.region_active() {
        return copy_rectangle_to_register(ed, arg);
    }
    let k = read(ed, "Copy to register: ")?;
    let r = ed.region_or_error()?;
    let text = ed.slice(r.clone());
    if !arg.is_none() {
        ed.delete_region(r)?;
    }
    store(ed, k, Register::Text(text));
    ed.deactivate_mark = true;
    Ok(())
}

fn append(ed: &mut Editor, k: Key, delete: bool, before: bool) -> CmdResult {
    let r = ed.region_or_error()?;
    let text = ed.slice(r.clone());
    if !matches!(ed.registers.values.get(&k), None | Some(Register::Text(_))) {
        return Err(CmdError::user("Register does not contain text"));
    }
    if delete {
        ed.delete_region(r)?;
    }
    if let Some(Register::Text(value)) = ed.registers.values.get_mut(&k) {
        if before {
            value.insert_str(0, &text);
        } else {
            value.push_str(&text);
        }
    } else {
        store(ed, k, Register::Text(text));
    }
    ed.deactivate_mark = true;
    Ok(())
}

fn append_to_register(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let k = read(ed, "Append to register: ")?;
    append(ed, k, !arg.is_none(), false)
}

fn prepend_to_register(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let k = read(ed, "Prepend to register: ")?;
    append(ed, k, !arg.is_none(), true)
}

fn copy_rectangle_to_register(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let k = read(ed, "Copy rectangle to register: ")?;
    let rect = rectangle::copy_to_register(ed, !arg.is_none())?;
    store(ed, k, Register::Rectangle(rect));
    Ok(())
}

fn insert_register(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let k = read(ed, "Insert register: ")?;
    ed.push_mark(ed.point(), false, false);
    match ed.registers.values.get(&k).cloned() {
        Some(Register::Text(s)) => ed.insert(&s)?,
        Some(Register::Number(n)) => ed.insert(&n.to_string())?,
        Some(Register::Rectangle(lines)) => {
            rectangle::insert(ed, &lines)?;
        }
        Some(Register::Point(b, m)) => {
            let t = &ed.buf(b).text;
            ed.insert(&(t.char_index(t.marker_pos(m)) + 1).to_string())?;
        }
        Some(Register::File(_)) => {
            return Err(CmdError::user(
                "Wrong type argument: buffer-or-string-p, file",
            ));
        }
        Some(Register::Buffer(_)) => {
            return Err(CmdError::user(
                "Wrong type argument: buffer-or-string-p, buffer",
            ));
        }
        Some(Register::Windows(_)) => {
            return Err(CmdError::user(
                "Wrong type argument: buffer-or-string-p, #<window-configuration>",
            ));
        }
        _ => return Err(CmdError::user("Register does not contain text")),
    }
    if !arg.is_none() {
        let end = ed.point();
        ed.set_point(ed.mark().unwrap_or(end));
        ed.cur_mut().set_mark_pos(end);
    }
    Ok(())
}

fn display(ed: &mut Editor, key: Option<Key>) -> CmdResult {
    let mut text = String::new();
    let width = ed.tree.rect(ed.selected).map_or(80, |r| r.w as usize);
    for (k, value) in &ed.registers.values {
        if key.is_some_and(|key| key != *k) {
            continue;
        }
        let desc = match value {
            // list-registers gives a short preview. view-register
            // shows the complete text, including blank lines.
            Register::Text(s) if key.is_none() => {
                let first = s.trim_start_matches([' ', '\t', '\n']);
                if s.is_empty() {
                    "the empty string".into()
                } else if first.is_empty() {
                    "whitespace".into()
                } else {
                    let limit = 1 + width.saturating_sub(6).min(20);
                    let line: String = first
                        .chars()
                        .take_while(|&c| c != '\n')
                        .take(limit)
                        .collect();
                    format!("text starting with\n    {line}")
                }
            }
            Register::Text(s) => format!("the text:\n{s}"),
            Register::Number(n) => n.to_string(),
            Register::Rectangle(lines) if key.is_none() => {
                let first = lines.first().map_or("", String::as_str);
                format!("a rectangle starting with {first}")
            }
            Register::Rectangle(lines) => format!("the rectangle:\n    {}", lines.join("\n    ")),
            Register::Point(b, m) => {
                let buf = ed.buf(*b);
                let pos = buf.text.char_index(buf.text.marker_pos(*m)) + 1;
                format!(
                    "a buffer position:\n    buffer {}, position {pos}",
                    buf.name
                )
            }
            Register::File(path) | Register::Closed(path, ..) => format!("the file {path:?}."),
            Register::Buffer(b) => format!("the buffer #<buffer {}>.", ed.buf(*b).name),
            Register::Windows(cfg) => {
                if let Some(time) = &cfg.frame_saved {
                    format!("a frameset (1 frame, saved on {time}).")
                } else {
                    let names = cfg
                        .windows
                        .iter()
                        .filter_map(|w| ed.buffers.get(w.buffer))
                        .map(|b| b.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("a window configuration: {names}.")
                }
            }
        };
        text.push_str(&format!("Register {k} contains {desc}\n"));
    }
    if let Some(k) = key
        && text.is_empty()
    {
        return Err(CmdError::user(format!("Register {k} is empty")));
    }
    if text.is_empty() {
        text.push('\n');
    }
    let b = ed.get_buffer_create("*Output*", BufferKind::Special, Mode::Special);
    if ed.buf(b).file.is_some() {
        return Err(CmdError::user("Buffer *Output* is visiting a file"));
    }
    ed.buf_mut(b).set_contents(&text);
    ed.buf_mut(b).text.set_modified(false);
    windows::display_buffer(ed, b);
    Ok(())
}

fn list_registers(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    display(ed, None)
}

fn view_register(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let k = read(ed, "View register: ")?;
    display(ed, Some(k))
}
