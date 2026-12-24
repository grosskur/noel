//! Window commands and where buffers are displayed (design §13.1, §13.2).

use noel_text::{Insertion, MarkerId};

use crate::buffer::BufferId;
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::settings::s;
use crate::window::{Dir, Node, QuitRestore, WindowError, WindowId};

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "split-window-below",
            split_window_below,
            n,
            "&optional SIZE WINDOW-TO-SPLIT",
            "Split the selected window into two, one above the other.\nBoth show the same buffer; the selected window stays on top."
        ),
        cmd!(
            "split-window-right",
            split_window_right,
            n,
            "&optional SIZE WINDOW-TO-SPLIT",
            "Split the selected window into two, side by side.\nBoth show the same buffer; the selected window stays on the left."
        ),
        cmd!(
            "other-window",
            other_window,
            n,
            "COUNT &optional ALL-FRAMES INTERACTIVE",
            "Select another window in cyclic order.\nWith a prefix argument, move that many windows (backward if negative)."
        ),
        cmd!(
            "delete-window",
            delete_window,
            n,
            "&optional WINDOW",
            "Delete the selected window, giving its space to a neighbor."
        ),
        cmd!(
            "delete-other-windows",
            delete_other_windows,
            n,
            "&optional WINDOW INTERACTIVE",
            "Make the selected window fill the frame."
        ),
        cmd!(
            "enlarge-window",
            enlarge_window,
            n,
            "DELTA &optional HORIZONTAL",
            "Make the selected window taller by a prefix argument's lines."
        ),
        cmd!(
            "shrink-window",
            shrink_window,
            n,
            "DELTA &optional HORIZONTAL",
            "Make the selected window shorter by a prefix argument's lines."
        ),
        cmd!(
            "enlarge-window-horizontally",
            enlarge_window_horizontally,
            n,
            "DELTA",
            "Make the selected window wider by a prefix argument's columns."
        ),
        cmd!(
            "shrink-window-horizontally",
            shrink_window_horizontally,
            n,
            "DELTA",
            "Make the selected window narrower by a prefix argument's columns."
        ),
        cmd!(
            "shrink-window-if-larger-than-buffer",
            shrink_window_if_larger_than_buffer,
            n,
            "&optional WINDOW",
            "Shrink the selected window to fit its buffer, if it is taller than needed."
        ),
        cmd!(
            "balance-windows",
            balance_windows,
            n,
            "&optional WINDOW-OR-FRAME",
            "Make all windows the same size, as far as possible."
        ),
        cmd!(
            "kill-buffer-and-window",
            kill_buffer_and_window,
            n,
            "",
            "Kill the current buffer and delete the selected window."
        ),
        cmd!(
            "quit-window",
            quit_window,
            n,
            "&optional KILL WINDOW",
            "Leave a window showing a help or other temporary buffer.\nDeletes the window if it was created for the buffer, else shows the\nbuffer it showed before."
        ),
    ]
}

fn window_error(e: WindowError, ed: &Editor, w: WindowId) -> CmdError {
    let name = ed.buf(ed.win(w).buffer).name.clone();
    CmdError::user(match e {
        WindowError::TooSmallToSplit => {
            format!(
                "Window #<window {} on {name}> too small for splitting",
                ed.win(w).number
            )
        }
        WindowError::OnlyWindow => {
            "Attempt to delete minibuffer or sole ordinary window".to_string()
        }
        WindowError::CannotResize => "Cannot resize window".to_string(),
    })
}

/// Splits `w`, the new window showing the same buffer at the same start
/// and point (`split-window-keep-point`).
pub fn split(
    ed: &mut Editor,
    w: WindowId,
    dir: Dir,
    new_size: Option<u16>,
) -> Result<WindowId, CmdError> {
    let b = ed.win(w).buffer;
    let pt = ed.window_point(w);
    let start = ed.window_start(w);
    let new = ed.make_window(b);
    let min = ed.min_size();
    match ed.tree.split(w, dir, new, new_size, min) {
        Err(e) => {
            ed.free_window(new);
            ed.last_window_number -= 1;
            return Err(window_error(e, ed, w));
        }
        Ok(true) => {
            // The new parent gets its number before its second child.
            ed.last_window_number += 1;
            ed.win_mut(new).number = ed.last_window_number;
        }
        Ok(false) => {}
    }
    ed.set_window_start(new, start);
    ed.set_window_point(new, pt);
    ed.win_mut(new).hscroll = ed.win(w).hscroll;
    ed.needs_redisplay = true;
    Ok(new)
}

fn size_arg(arg: PrefixArg, ed: &Editor, w: WindowId, dir: Dir) -> Result<Option<u16>, CmdError> {
    if !(arg.is_num() || arg == PrefixArg::Minus || arg.is_raw()) {
        return Ok(None);
    }
    let n = arg.count();
    let rect = ed.tree.rect(w).unwrap_or_default();
    let total = match dir {
        Dir::Vertical => rect.h as i64,
        Dir::Horizontal => rect.w as i64,
    };
    // Positive: the old window gets N; negative: the new window gets -N.
    let new = if n > 0 { total - n } else { -n };
    if new <= 0 || new >= total {
        return Err(window_error(WindowError::TooSmallToSplit, ed, w));
    }
    Ok(Some(new as u16))
}

pub fn split_window_below(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let w = ed.selected;
    let size = size_arg(arg, ed, w, Dir::Vertical)?;
    split(ed, w, Dir::Vertical, size)?;
    Ok(())
}

pub fn split_window_right(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let w = ed.selected;
    let size = size_arg(arg, ed, w, Dir::Horizontal)?;
    split(ed, w, Dir::Horizontal, size)?;
    Ok(())
}

/// Windows in cyclic order, with the active minibuffer window last.
pub fn window_cycle(ed: &Editor) -> Vec<WindowId> {
    let mut v = ed.tree.leaves();
    if ed.mini.is_some() {
        v.push(ed.mini_window);
    }
    v
}

pub fn other_window(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let cycle = window_cycle(ed);
    if cycle.len() <= 1 {
        ed.message("No other window to select");
        return Ok(());
    }
    let i = cycle.iter().position(|&w| w == ed.selected).unwrap_or(0) as i64;
    let n = cycle.len() as i64;
    let j = (i + arg.count()).rem_euclid(n) as usize;
    ed.select_window(cycle[j]);
    Ok(())
}

/// Removes window `w` from the tree and frees it.
pub fn delete_window_internal(ed: &mut Editor, w: WindowId) -> CmdResult {
    let min = ed.min_size();
    ed.tree.delete(w, min).map_err(|e| window_error(e, ed, w))?;
    if ed.selected == w || ed.mini.as_ref().is_some_and(|m| m.selected_window == w) {
        // The first in cyclic order wins a tie between windows
        // that have never been selected.
        let next = ed
            .tree
            .leaves()
            .into_iter()
            .min_by_key(|&w| std::cmp::Reverse(ed.win(w).use_time))
            .expect("deleting the only window would have failed");
        if ed.selected == w {
            ed.select_window(next);
        }
        if let Some(m) = &mut ed.mini
            && m.selected_window == w
        {
            m.selected_window = next;
        }
    }
    ed.free_window(w);
    ed.needs_redisplay = true;
    Ok(())
}

pub fn delete_window(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let w = ed.selected;
    if w == ed.mini_window || ed.tree.is_single() {
        return Err(CmdError::user(
            "Attempt to delete minibuffer or sole ordinary window",
        ));
    }
    delete_window_internal(ed, w)
}

pub fn delete_other_windows(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let w = if ed.selected == ed.mini_window {
        ed.mini
            .as_ref()
            .map(|m| m.selected_window)
            .unwrap_or(ed.tree.leaves()[0])
    } else {
        ed.selected
    };
    let others: Vec<WindowId> = ed.tree.leaves().into_iter().filter(|&x| x != w).collect();
    if others.is_empty() {
        ed.message("No other windows to delete");
        return Ok(());
    }
    ed.tree.delete_others(w);
    for o in others {
        ed.free_window(o);
    }
    ed.needs_redisplay = true;
    Ok(())
}

fn resize(ed: &mut Editor, delta: i64, dir: Dir, cmd: &str) -> CmdResult {
    if delta == 0 {
        return Ok(());
    }
    let w = ed.selected;
    let min = ed.min_size();
    match ed.tree.resize(w, dir, delta as i32, min) {
        Ok(()) => Ok(()),
        Err(_) => {
            let (grow, shrink) = ed.tree.max_delta(w, dir, min);
            let possible = if delta > 0 { grow } else { -shrink };
            if possible != 0
                && ed.this_command
                    != Some(if dir == Dir::Horizontal {
                        "enlarge-window-horizontally"
                    } else {
                        "enlarge-window"
                    })
            {
                let _ = ed.tree.resize(w, dir, possible, min);
                return Ok(());
            }
            if possible != 0 {
                let _ = ed.tree.resize(w, dir, possible, min);
                return Ok(());
            }
            let _ = cmd;
            Err(CmdError::user(if delta > 0 {
                "Cannot enlarge selected window"
            } else {
                "Cannot shrink selected window"
            }))
        }
    }
}

pub fn enlarge_window(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    resize(ed, arg.count(), Dir::Vertical, "enlarge-window")
}

pub fn shrink_window(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    resize(ed, -arg.count(), Dir::Vertical, "shrink-window")
}

pub fn enlarge_window_horizontally(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    resize(
        ed,
        arg.count(),
        Dir::Horizontal,
        "enlarge-window-horizontally",
    )
}

pub fn shrink_window_horizontally(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    resize(
        ed,
        -arg.count(),
        Dir::Horizontal,
        "shrink-window-horizontally",
    )
}

/// Screen rows window `w` needs to show its whole buffer, plus its mode
/// line.
fn rows_needed(ed: &Editor, w: WindowId) -> usize {
    let (width, _) = crate::display::text_area(ed, w);
    let p = crate::display::params(ed, w, width);
    let text = &ed.buf(ed.win(w).buffer).text;
    let rows = crate::display::layout::rows_from(text, text.point_min(), 100_000, &p);
    let mut n = rows.len();
    // A final empty line after a trailing newline isn't counted.
    if n > 1
        && rows
            .last()
            .is_some_and(|r| r.start == text.point_max() && r.glyphs.is_empty())
    {
        n -= 1;
    }
    n.max(1) + 1
}

pub fn shrink_window_if_larger_than_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let w = ed.selected;
    let Some(rect) = ed.tree.rect(w) else {
        return Ok(());
    };
    let need = rows_needed(ed, w).max(ed.min_size().height as usize) as i64;
    if need < rect.h as i64 && ed.window_start(w) == ed.buf(ed.win(w).buffer).text.point_min() {
        let min = ed.min_size();
        let _ = ed
            .tree
            .resize(w, Dir::Vertical, (need - rect.h as i64) as i32, min);
    }
    Ok(())
}

pub fn balance_windows(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let min = ed.min_size();
    ed.tree.balance(min);
    Ok(())
}

pub fn kill_buffer_and_window(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    let w = ed.selected;
    if !crate::commands::buffers::kill_buffer_confirmed(ed, b)? {
        return Ok(());
    }
    if ed.tree.is_single() {
        return Err(CmdError::user(
            "Attempt to delete minibuffer or sole ordinary window",
        ));
    }
    if ed.tree.contains(w) {
        delete_window_internal(ed, w)?;
    }
    Ok(())
}

/// What `q` does in a help or other special buffer's window.
pub fn quit_window_restore(ed: &mut Editor, w: WindowId) {
    let restore = ed.win_mut(w).quit_restore.take();
    let b = ed.win(w).buffer;
    match restore {
        Some(QuitRestore::Delete) if !ed.tree.is_single() => {
            let _ = delete_window_internal(ed, w);
        }
        _ => {
            let prev = ed
                .win(w)
                .prev_buffers
                .iter()
                .rev()
                .map(|p| p.buffer)
                .find(|&p| p != b && ed.buffers.contains_key(p));
            let target =
                prev.unwrap_or_else(|| crate::commands::buffers::other_buffer(ed, b, true));
            ed.set_window_buffer(w, target);
        }
    }
    ed.bury_buffer(b);
}

pub fn quit_window(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let w = ed.selected;
    quit_window_restore(ed, w);
    Ok(())
}

// ----------------------------------------------------------------
// display-buffer (design §13.2).

/// Splits `w` the way `split-window-sensibly` does, if it can.
fn split_sensibly(ed: &mut Editor, w: WindowId) -> Option<WindowId> {
    let rect = ed.tree.rect(w)?;
    let hthresh = ed.get::<s::SplitHeightThreshold>() as u16;
    let wthresh = ed.get::<s::SplitWidthThreshold>() as u16;
    let min = ed.min_size();
    let can_below = rect.h >= hthresh && rect.h >= 2 * min.height;
    if can_below && let Ok(n) = split(ed, w, Dir::Vertical, None) {
        return Some(n);
    }
    if rect.w >= wthresh
        && rect.w >= 2 * min.width
        && let Ok(n) = split(ed, w, Dir::Horizontal, None)
    {
        return Some(n);
    }
    // The only window: split below anyway.
    if ed.tree.is_single() && rect.h >= 2 * min.height {
        return split(ed, w, Dir::Vertical, None).ok();
    }
    None
}

/// Remove an entry from a window's history and release its two markers.
pub(super) fn unrecord_window_buffer(ed: &mut Editor, w: WindowId, b: BufferId) {
    let win = ed.win_mut(w);
    win.next_buffers.retain(|&id| id != b);
    if let Some(i) = win.prev_buffers.iter().position(|p| p.buffer == b) {
        let prev = win.prev_buffers.remove(i);
        let t = &mut ed.buf_mut(b).text;
        t.remove_marker(prev.start);
        t.remove_marker(prev.point);
    }
}

/// Shows `b` in some window other than the selected one, following the
/// design's rules, and returns that window.
pub fn pop_to_buffer_other_window(ed: &mut Editor, b: BufferId) -> WindowId {
    let sel = if ed.selected == ed.mini_window {
        ed.mini
            .as_ref()
            .map(|m| m.selected_window)
            .unwrap_or(ed.tree.leaves()[0])
    } else {
        ed.selected
    };
    // 1. A window already showing it.
    if let Some(w) = ed.windows_showing(b).into_iter().find(|&w| w != sel) {
        return w;
    }
    // 2. Split the selected window sensibly.
    if let Some(w) = split_sensibly(ed, sel) {
        // The split's temporary copy of the selected buffer was never
        // actually visited in this window.
        let old = ed.win(w).buffer;
        ed.set_window_buffer_fresh(w, b);
        unrecord_window_buffer(ed, w, old);
        ed.win_mut(w).quit_restore = Some(QuitRestore::Delete);
        return w;
    }
    // 3. Prefer a window that used to display this buffer. Otherwise
    // get-lru-window prefers a full-width window among the candidates.
    let others = ed.tree.leaves().into_iter().filter(|&w| w != sel);
    let w = others
        .clone()
        .find(|&w| ed.win(w).prev_buffers.iter().any(|p| p.buffer == b))
        .or_else(|| others.min_by_key(|&w| (!ed.tree.is_full_width(w), ed.win(w).use_time)))
        .unwrap_or(sel);
    ed.set_window_buffer_fresh(w, b);
    ed.win_mut(w).quit_restore = Some(QuitRestore::PreviousBuffer);
    w
}

/// The windows and what they show, so that what a command displays while
/// it asks questions can be taken down after (`save-window-excursion`).
/// The editor keeps it meanwhile, as its markers are the editor's.
pub struct WindowSnapshot {
    selected: WindowId,
    windows: Vec<SnapshotWindow>,
}

struct SnapshotWindow {
    window: WindowId,
    buffer: BufferId,
    /// Markers in `buffer` at the window's start and point.
    start: MarkerId,
    point: MarkerId,
    prev_buffers: Vec<crate::window::PrevBuffer>,
    next_buffers: Vec<BufferId>,
    quit_restore: Option<QuitRestore>,
}

impl WindowSnapshot {
    /// The markers the snapshot holds in buffer `b`.
    pub fn markers_in(&self, b: BufferId) -> Vec<MarkerId> {
        let mut out = Vec::new();
        for s in &self.windows {
            if s.buffer == b {
                out.extend([s.start, s.point]);
            }
            for p in s.prev_buffers.iter().filter(|p| p.buffer == b) {
                out.extend([p.start, p.point]);
            }
        }
        out
    }
}

/// Saves the windows, until `restore_windows`.
pub fn save_windows(ed: &mut Editor) {
    let snap = snapshot(ed);
    ed.window_snapshots.push(snap);
}

fn snapshot(ed: &mut Editor) -> WindowSnapshot {
    let windows = ed
        .tree
        .leaves()
        .into_iter()
        .map(|w| {
            let (start, point) = (ed.window_start(w), ed.window_point(w));
            let win = ed.win(w);
            let (buffer, prev_buffers, next_buffers, quit_restore) = (
                win.buffer,
                win.prev_buffers.clone(),
                win.next_buffers.clone(),
                win.quit_restore,
            );
            let text = &mut ed.buf_mut(buffer).text;
            SnapshotWindow {
                window: w,
                buffer,
                start: text.add_marker(start, Insertion::StayBefore),
                point: text.add_marker(point, Insertion::StayBefore),
                prev_buffers,
                next_buffers,
                quit_restore,
            }
        })
        .collect();
    WindowSnapshot {
        selected: ed.selected,
        windows,
    }
}

/// Puts the windows back as the last `save_windows` found them: windows
/// made since are deleted, and the others show their buffers again, with
/// their buffer histories as they were but for buffers killed since, at
/// their start and point, which markers have kept through any edits
/// meanwhile (a save's formatting). As in Emacs, the selected window
/// keeps its point.
pub fn restore_windows(ed: &mut Editor) {
    let Some(snap) = ed.window_snapshots.pop() else {
        return;
    };
    for w in ed.tree.leaves() {
        if !snap.windows.iter().any(|s| s.window == w) {
            let _ = delete_window_internal(ed, w);
        }
    }
    for s in snap.windows {
        if !ed.buffers.contains_key(s.buffer) {
            continue;
        }
        let start = ed.buf(s.buffer).text.marker_pos(s.start);
        let point = ed.buf(s.buffer).text.marker_pos(s.point);
        ed.buf_mut(s.buffer).text.remove_marker(s.start);
        ed.buf_mut(s.buffer).text.remove_marker(s.point);
        if !ed.windows.contains_key(s.window) {
            continue;
        }
        if ed.win(s.window).buffer != s.buffer {
            ed.set_window_buffer(s.window, s.buffer);
            // Free the markers of the history entries the window gained.
            let kept: Vec<_> = s
                .prev_buffers
                .iter()
                .map(|p| (p.buffer, p.start, p.point))
                .collect();
            let gained: Vec<_> = ed
                .win(s.window)
                .prev_buffers
                .iter()
                .filter(|p| !kept.contains(&(p.buffer, p.start, p.point)))
                .copied()
                .collect();
            for p in gained {
                if let Some(b) = ed.buffers.get_mut(p.buffer) {
                    b.text.remove_marker(p.start);
                    b.text.remove_marker(p.point);
                }
            }
            let live = |b: BufferId| ed.buffers.contains_key(b);
            let prev: Vec<_> = s
                .prev_buffers
                .into_iter()
                .filter(|p| live(p.buffer))
                .collect();
            let next: Vec<_> = s.next_buffers.into_iter().filter(|&b| live(b)).collect();
            let win = ed.win_mut(s.window);
            win.prev_buffers = prev;
            win.next_buffers = next;
            win.quit_restore = s.quit_restore;
        }
        ed.set_window_start(s.window, start);
        if s.window != snap.selected {
            ed.set_window_point(s.window, point);
        }
    }
    if ed.windows.contains_key(snap.selected) && ed.selected != snap.selected {
        ed.select_window(snap.selected);
    }
}

/// `display-buffer`: shows `b` without selecting it. Returns the window
/// and whether it was newly created.
pub fn display_buffer(ed: &mut Editor, b: BufferId) -> (WindowId, bool) {
    if let Some(w) = ed.windows_showing(b).into_iter().next() {
        return (w, false);
    }
    let before = ed.tree.leaves().len();
    let w = pop_to_buffer_other_window(ed, b);
    (w, ed.tree.leaves().len() > before)
}

/// Shows `b` in a new full-width window at the bottom of the frame, as
/// `display-buffer-at-bottom` does for `*Completions*`, sized to show
/// `lines` lines. Returns the window and whether it was created.
pub fn display_buffer_at_bottom(ed: &mut Editor, b: BufferId, lines: usize) -> (WindowId, bool) {
    if let Some(w) = ed.windows_showing(b).into_iter().next() {
        return (w, false);
    }
    if !matches!(
        ed.tree.root,
        Node::Split {
            dir: Dir::Vertical,
            ..
        }
    ) {
        ed.last_window_number += 1;
    }
    let new = ed.make_window(b);
    let min = ed.min_size();
    let total = ed.tree.height;
    let old_root = std::mem::replace(&mut ed.tree.root, Node::Leaf(new));
    let root_min = min_height(&old_root, min.height);
    let want = (lines as u16 + 1).max(min.height);
    let size = want.min(total.saturating_sub(root_min)).max(1);
    let mut children = match old_root {
        Node::Split {
            dir: Dir::Vertical,
            children,
        } => children,
        other => vec![(other, total)],
    };
    let mut root = Node::Split {
        dir: Dir::Vertical,
        children: Vec::new(),
    };
    // Take the space from the bottom windows first.
    let mut need = size;
    for (c, s) in children.iter_mut().rev() {
        if need == 0 {
            break;
        }
        let cmin = min_height(c, min.height);
        let take = need.min(s.saturating_sub(cmin));
        if take > 0 {
            let old = *s;
            *s -= take;
            resize_node(c, old, *s, min);
            need -= take;
        }
    }
    children.push((Node::Leaf(new), size - need));
    if let Node::Split { children: ch, .. } = &mut root {
        *ch = children;
    }
    ed.tree.root = root;
    ed.win_mut(new).dedicated = true;
    ed.win_mut(new).quit_restore = Some(QuitRestore::Delete);
    (new, true)
}

fn min_height(n: &Node, h: u16) -> u16 {
    match n {
        Node::Leaf(_) => h,
        Node::Split {
            dir: Dir::Vertical,
            children,
        } => children.iter().map(|(c, _)| min_height(c, h)).sum(),
        Node::Split { children, .. } => children
            .iter()
            .map(|(c, _)| min_height(c, h))
            .max()
            .unwrap_or(h),
    }
}

fn resize_node(n: &mut Node, old: u16, new: u16, min: crate::window::MinSize) {
    // Rebuild through a temporary tree so the window module's resizing
    // logic applies.
    let mut t = crate::window::WindowTree {
        root: std::mem::replace(
            n,
            Node::Split {
                dir: Dir::Vertical,
                children: Vec::new(),
            },
        ),
        width: 1,
        height: old,
        mini_saved: None,
    };
    t.set_size(1, new, min);
    *n = t.root;
}

/// Resizes window `w` to show `lines` lines plus its mode line, within
/// what the other windows can give (`fit-window-to-buffer`).
pub fn fit_window_to_lines(ed: &mut Editor, w: WindowId, lines: usize) {
    let Some(rect) = ed.tree.rect(w) else { return };
    let min = ed.min_size();
    let want = (lines as i64 + 1).max(min.height as i64);
    let delta = want - rect.h as i64;
    if delta == 0 {
        return;
    }
    let (grow, shrink) = ed.tree.max_delta(w, Dir::Vertical, min);
    let d = delta.clamp(-(shrink as i64), grow as i64);
    if d != 0 {
        let _ = ed.tree.resize(w, Dir::Vertical, d as i32, min);
    }
}
