//! Scrolling and recentering (design §13.6).

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::display::{self, layout};
use crate::editor::Editor;
use crate::settings::s;
use crate::window::WindowId;

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "beginning-of-buffer-other-window",
            beginning_other,
            n,
            "ARG",
            "Go to the beginning of the other window's buffer, leaving the mark."
        ),
        cmd!(
            "end-of-buffer-other-window",
            end_other,
            n,
            "ARG",
            "Go to the end of the other window's buffer, leaving the mark."
        ),
        cmd!(
            "reposition-window",
            reposition_window,
            n,
            "&optional ARG INTERACTIVE",
            "Bring the current definition into view. Repeat to hide or show leading comments.\nWith a prefix argument, allow point to move to show the start."
        ),
        cmd!(
            "scroll-up-command",
            scroll_up_command,
            n,
            "&optional ARG",
            "Scroll the text up by nearly a screenful, showing later text.\nWith a prefix argument, scroll that many lines instead."
        ),
        cmd!(
            "scroll-down-command",
            scroll_down_command,
            n,
            "&optional ARG",
            "Scroll the text down by nearly a screenful, showing earlier text.\nWith a prefix argument, scroll that many lines instead."
        ),
        cmd!(
            "recenter-top-bottom",
            recenter_top_bottom,
            n,
            "&optional ARG",
            "Scroll so the line with point is in the middle of the window.\nRepeating it moves that line to the top, then the bottom, then back.\nAlso redraws the whole terminal."
        ),
        cmd!(
            "recenter",
            recenter_cmd,
            n,
            "&optional ARG REDISPLAY",
            "Scroll so the line with point is in the middle of the window, or on\nthe line given by the prefix argument (negative counts from the bottom)."
        ),
        cmd!(
            "move-to-window-line-top-bottom",
            move_to_window_line_top_bottom,
            n,
            "&optional ARG",
            "Move point to the middle line of the window.\nRepeating it moves to the top line, then the bottom line."
        ),
        cmd!(
            "move-to-window-line",
            move_to_window_line_cmd,
            n,
            "ARG",
            "Move point to the window line given by the prefix argument."
        ),
        cmd!(
            "scroll-other-window",
            scroll_other_window,
            n,
            "&optional LINES",
            "Scroll the next window up, as \\[scroll-up-command] does."
        ),
        cmd!(
            "scroll-other-window-down",
            scroll_other_window_down,
            n,
            "&optional LINES",
            "Scroll the next window down, as \\[scroll-down-command] does."
        ),
        cmd!(
            "toggle-truncate-lines",
            toggle_truncate_lines,
            n,
            "&optional ARG",
            "Toggle whether long lines are truncated or continued in this buffer."
        ),
        cmd!(
            "redraw-display",
            redraw_display,
            n,
            "",
            "Repaint the whole terminal."
        ),
    ]
}

/// The window's text height and layout parameters.
fn window_params(ed: &Editor, w: WindowId) -> (usize, layout::Params) {
    let (width, height) = display::text_area(ed, w);
    (height, display::params(ed, w, width))
}

/// Scrolls window `w` by `n` screen lines (positive shows later text),
/// keeping point on the same screen row as
/// `scroll-preserve-screen-position` does.
pub fn scroll_lines(ed: &mut Editor, w: WindowId, n: i64, preserve: bool) -> CmdResult {
    let (height, p) = window_params(ed, w);
    let b = ed.win(w).buffer;
    let len = ed.buf(b).text.point_max();
    let start = layout::row_start_of(&ed.buf(b).text, ed.window_start(w).min(len), &p);
    let pt = ed.window_point(w);
    let rows = layout::rows_from(&ed.buf(b).text, start, height, &p);
    let end_visible = display::end_visible(&rows, len);
    if n > 0 && end_visible {
        return Err(CmdError::user("End of buffer"));
    }
    if n < 0 && start == ed.buf(b).text.point_min() {
        return Err(CmdError::user("Beginning of buffer"));
    }
    // Screen row and column of point now.
    let prow = display::point_row(&rows, pt, len);
    let goal = usize::try_from(ed.get_in::<s::GoalColumn>(b)).ok();
    let pcol = goal
        .or_else(|| prow.map(|i| layout::col_in_row(&rows[i], pt)))
        .unwrap_or(0);
    let text = &ed.buf(b).text;
    let new_start = if n > 0 {
        let more = layout::rows_from(text, start, n as usize + 1, &p);
        more.get(n as usize)
            .map_or_else(|| more.last().map_or(start, |r| r.start), |r| r.start)
    } else {
        layout::rows_back(text, start, (-n) as usize, &p).0
    };
    ed.set_window_start(w, new_start);
    ed.win_mut(w).force_start = true;
    let new_rows = layout::rows_from(&ed.buf(b).text, new_start, height, &p);
    let visible = display::point_row(&new_rows, pt, len).is_some();
    if preserve {
        if let Some(r) = prow {
            let r = r.min(new_rows.len().saturating_sub(1));
            let target = new_rows
                .get(r)
                .map_or(len, |row| layout::pos_at_col(row, pcol));
            ed.set_window_point(w, target);
        }
    } else if !visible {
        let target = if n > 0 {
            new_rows.first().map_or(len, |r| r.start)
        } else {
            new_rows.last().map_or(0, |r| r.start)
        };
        let target = if let Some(col) = goal {
            layout::move_to_column(&ed.buf(b).text, target, col, p.tab_width).0
        } else {
            target
        };
        ed.set_window_point(w, target);
    }
    Ok(())
}

/// Lines a full-screen scroll moves: the height minus
/// `next-screen-context-lines`.
fn screenful(ed: &Editor, w: WindowId) -> i64 {
    let (height, _) = window_params(ed, w);
    let ctx = ed.get::<s::NextScreenContextLines>();
    (height as i64 - ctx).max(1)
}

fn scroll_amount(ed: &Editor, w: WindowId, arg: PrefixArg) -> i64 {
    match arg {
        PrefixArg::None => screenful(ed, w),
        PrefixArg::Minus => -screenful(ed, w),
        a => a.count(),
    }
}

pub fn scroll_up_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let w = ed.selected;
    let n = scroll_amount(ed, w, arg);
    let preserve = ed.get::<s::ScrollPreserveScreenPosition>();
    scroll_with_error_top_bottom(ed, w, n, preserve)
}

pub fn scroll_down_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let w = ed.selected;
    let n = scroll_amount(ed, w, arg);
    let preserve = ed.get::<s::ScrollPreserveScreenPosition>();
    scroll_with_error_top_bottom(ed, w, -n, preserve)
}

fn scroll_with_error_top_bottom(ed: &mut Editor, w: WindowId, n: i64, preserve: bool) -> CmdResult {
    match scroll_lines(ed, w, n, preserve) {
        Err(e) if ed.get::<s::ScrollErrorTopBottom>() => {
            let t = &ed.buf(ed.win(w).buffer).text;
            let target = if n > 0 { t.point_max() } else { t.point_min() };
            if ed.window_point(w) == target {
                return Err(e);
            }
            ed.set_window_point(w, target);
            Ok(())
        }
        r => r,
    }
}

/// Recenters the selected window so point is on screen row `row`
/// (`None`: the middle; negative: from the bottom).
pub fn recenter(ed: &mut Editor, row: Option<i64>) {
    let w = ed.selected;
    let (height, p) = window_params(ed, w);
    let margin = ed.get::<s::ScrollMargin>().max(0) as usize;
    let target = match row {
        None => height / 2,
        Some(r) if r >= 0 => (r as usize).max(margin).min(height.saturating_sub(1)),
        Some(r) => height.saturating_sub((-r) as usize + margin.min(height)),
    };
    let b = ed.win(w).buffer;
    let pt = ed.window_point(w);
    let text = &ed.buf(b).text;
    let prow = layout::row_start_of(text, pt, &p);
    let (start, _) = layout::rows_back(text, prow, target, &p);
    ed.set_window_start(w, start);
    ed.win_mut(w).force_start = true;
}

pub fn recenter_top_bottom(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.full_redraw = true;
    if !arg.is_none() {
        return recenter_cmd(ed, arg);
    }
    let repeat = ed.last_command == Some("recenter-top-bottom");
    let step = if repeat {
        (ed.recenter_cycle + 1) % 3
    } else {
        0
    };
    ed.recenter_cycle = step;
    let w = ed.selected;
    let (height, _) = window_params(ed, w);
    match step {
        0 => recenter(ed, None),
        1 => recenter(ed, Some(ed.get::<s::ScrollMargin>())),
        _ => recenter(
            ed,
            Some(-1 - ed.get::<s::ScrollMargin>().min(height as i64)),
        ),
    }
    Ok(())
}

pub fn recenter_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    match arg {
        PrefixArg::None | PrefixArg::Raw(_) => recenter(ed, None),
        PrefixArg::Minus => recenter(ed, Some(-1)),
        PrefixArg::Num(n) => recenter(ed, Some(n)),
    }
    Ok(())
}

/// Moves point to the start of screen row `row` of the selected window.
fn move_to_window_line(ed: &mut Editor, row: Option<i64>) {
    let w = ed.selected;
    let (height, p) = window_params(ed, w);
    let b = ed.win(w).buffer;
    let len = ed.buf(b).text.point_max();
    let start = ed.window_start(w).min(len);
    let rows = layout::rows_from(&ed.buf(b).text, start, height, &p);
    let r = match row {
        None => height / 2,
        Some(r) if r >= 0 => r as usize,
        Some(r) => height.saturating_sub((-r) as usize),
    };
    let target = rows.get(r).map_or(len, |row| row.start);
    ed.set_window_point(w, target);
}

pub fn move_to_window_line_top_bottom(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if !arg.is_none() {
        return move_to_window_line_cmd(ed, arg);
    }
    let repeat = ed.last_command == Some("move-to-window-line-top-bottom");
    let step = if repeat {
        (ed.recenter_cycle + 1) % 3
    } else {
        0
    };
    ed.recenter_cycle = step;
    let margin = ed.get::<s::ScrollMargin>();
    match step {
        0 => move_to_window_line(ed, None),
        1 => move_to_window_line(ed, Some(margin)),
        _ => move_to_window_line(ed, Some(-1 - margin)),
    }
    Ok(())
}

pub fn move_to_window_line_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    match arg {
        PrefixArg::None | PrefixArg::Raw(_) => move_to_window_line(ed, None),
        PrefixArg::Minus => move_to_window_line(ed, Some(-1)),
        PrefixArg::Num(n) => move_to_window_line(ed, Some(n)),
    }
    Ok(())
}

/// The window `C-M-v` scrolls: the completions window while completing,
/// else the next window in cyclic order.
fn other_window_for_scrolling(ed: &Editor) -> Result<WindowId, CmdError> {
    if let Some((w, _)) = ed.mini.as_ref().and_then(|m| m.completions_window) {
        return Ok(w);
    }
    let leaves = ed.tree.leaves();
    let sel = if ed.in_minibuffer() {
        ed.mini
            .as_ref()
            .map(|m| m.selected_window)
            .unwrap_or(leaves[0])
    } else {
        ed.selected
    };
    if leaves.len() < 2 {
        return Err(CmdError::user("There is no other window"));
    }
    let i = leaves.iter().position(|&w| w == sel).unwrap_or(0);
    Ok(leaves[(i + 1) % leaves.len()])
}

/// `C-M-v`: `scroll-up-command` in the other window, with the same
/// treatment of point and the buffer edges.
pub fn scroll_other_window(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let w = other_window_for_scrolling(ed)?;
    let n = scroll_amount(ed, w, arg);
    let preserve = ed.get::<s::ScrollPreserveScreenPosition>();
    scroll_with_error_top_bottom(ed, w, n, preserve)
}

/// `C-M-S-v`: `scroll-down-command` in the other window.
pub fn scroll_other_window_down(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let w = other_window_for_scrolling(ed)?;
    let n = scroll_amount(ed, w, arg);
    let preserve = ed.get::<s::ScrollPreserveScreenPosition>();
    scroll_with_error_top_bottom(ed, w, -n, preserve)
}

/// Scrolls the completions window a screenful, wrapping to the top at
/// the end (repeated `TAB`).
pub fn scroll_window_or_wrap(ed: &mut Editor, w: WindowId) {
    if scroll_lines(ed, w, screenful(ed, w), false).is_err() {
        ed.set_window_start(w, 0);
        ed.set_window_point(w, 0);
    }
}

pub fn toggle_truncate_lines(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let on = if arg.is_none() {
        !ed.get::<s::TruncateLines>()
    } else {
        arg.count() > 0
    };
    ed.set_setting(
        crate::settings::SettingId::TruncateLines,
        crate::settings::Value::Bool(on),
    );
    if !on {
        let b = ed.current;
        for w in ed.windows_showing(b) {
            ed.win_mut(w).hscroll = 0;
        }
    }
    ed.message(format!(
        "Truncate long lines {}",
        if on { "enabled" } else { "disabled" }
    ));
    Ok(())
}

pub fn redraw_display(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.full_redraw = true;
    Ok(())
}

fn other_buffer_edge(ed: &mut Editor, arg: PrefixArg, end: bool) -> CmdResult {
    let w = other_window_for_scrolling(ed)?;
    let selected = ed.selected;
    ed.select_window_norecord(w);
    let result = if end {
        super::motion::end_of_buffer(ed, arg)
    } else {
        super::motion::beginning_of_buffer(ed, arg)
    };
    ed.select_window_norecord(selected);
    result
}

fn beginning_other(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    other_buffer_edge(ed, arg, false)
}

fn end_other(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    other_buffer_edge(ed, arg, true)
}

fn reposition_window(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let w = ed.selected;
    let pt = ed.point();
    let (height, params) = window_params(ed, w);
    let bounds = ed.point_min()..ed.text_len();
    let st = ed.structure();
    if st.defun_range_back(pt).is_none() {
        recenter(ed, Some(0));
        return Ok(());
    };
    let head = st
        .beginning_of_defun_comments(pt, 1)
        .clamp(bounds.start, pt);
    let code = st.defun_line(pt, 1).clamp(head, pt);
    let t = &ed.cur().text;
    let mut start =
        if ed.last_command == Some("reposition-window") && ed.window_start(w) == head && pt >= code
        {
            code
        } else {
            head
        };
    // Use display rows so that a long wrapped line cannot push point
    // outside the viewport. With a prefix the definition takes priority.
    let earliest = layout::rows_back(
        t,
        layout::row_start_of(t, pt, &params),
        height.saturating_sub(1),
        &params,
    )
    .0;
    if start < earliest {
        if arg.is_none() {
            start = earliest;
        } else {
            let rows = layout::rows_from(t, start, height, &params);
            ed.set_point(rows.last().map_or(start, |r| r.start));
        }
    }
    ed.set_window_start(w, start);
    ed.win_mut(w).force_start = true;
    Ok(())
}
