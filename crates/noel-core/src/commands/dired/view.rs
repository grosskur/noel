//! View mode keeps the file's major mode. Quitting discards a buffer
//! created just for viewing and restores an existing buffer's old state.
use super::{buffers, file, show, windows};
use crate::buffer::Mode;
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::scroll;
use crate::display::{self, layout};
use crate::editor::Editor;
use crate::settings::s;

pub(crate) struct View {
    pub(super) read_only: bool,
    temporary: bool,
}

pub(super) fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "dired-view-file",
            view,
            n,
            "",
            "Examine this file in View mode.  Type q to return to Dired."
        ),
        cmd!(
            "View-quit",
            quit,
            n,
            "",
            "Quit viewing and return to the previous buffer."
        ),
        cmd!("View-quit-all", quit, n, "", "Quit viewing this file."),
        cmd!(
            "View-exit",
            exit,
            n,
            "",
            "Leave View mode, keeping this buffer selected."
        ),
        cmd!(
            "View-exit-and-edit",
            edit,
            n,
            "",
            "Leave View mode and make the file writable."
        ),
        cmd!(
            "View-scroll-line-forward",
            line,
            n,
            "&optional LINES",
            "Scroll forward one line or LINES lines."
        ),
    ]
}
fn view(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let before = ed.buffer_list.clone();
    let b = file(ed)?;
    show(ed, b, false);
    if ed.buf(b).mode != Mode::Dired && ed.buf(b).view.is_none() {
        let buf = ed.buf_mut(b);
        buf.view = Some(View {
            read_only: buf.is_read_only(),
            temporary: !before.contains(&b),
        });
        buf.text.set_read_only(true);
    }
    Ok(())
}

fn leave(ed: &mut Editor) -> Result<View, CmdError> {
    let v = ed
        .cur_mut()
        .view
        .take()
        .ok_or_else(|| CmdError::user("Not in View mode"))?;
    ed.cur_mut().text.set_read_only(v.read_only);
    Ok(v)
}
fn quit(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    let b = ed.current;
    let v = leave(ed)?;
    windows::quit_window_restore(ed, ed.selected);
    if v.temporary && !ed.buf(b).is_modified() && ed.windows_showing(b).is_empty() {
        buffers::kill_buffer_internal(ed, b);
    }
    Ok(())
}
fn exit(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    leave(ed).map(|_| ())
}
fn edit(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    leave(ed)?;
    ed.cur_mut().text.set_read_only(false);
    Ok(())
}
fn line(ed: &mut Editor, a: PrefixArg) -> CmdResult {
    let w = ed.selected;
    let (width, height) = display::text_area(ed, w);
    let count = a.count();
    // In View, zero means a single line. A count larger than the
    // window falls back to a page, including the usual context lines.
    let amount = if count.unsigned_abs() > height as u64 {
        PrefixArg::None
    } else {
        PrefixArg::Num(count.abs().max(1))
    };
    if count < 0 {
        return scroll::scroll_down_command(ed, amount);
    }
    let result = scroll::scroll_up_command(ed, amount);
    let text = &ed.cur().text;
    let end = text.point_max();
    if ed.get::<s::ScrollErrorTopBottom>() && ed.point() != end {
        return result;
    }
    let params = display::params(ed, w, width);
    let rows = layout::rows_from(text, ed.window_start(w), height, &params);
    if display::point_row(&rows, end, end).is_none() {
        return result;
    }
    if result.is_err() {
        ed.ding();
    }
    ed.set_point(end);
    let prefix = "End of buffer.  Type ";
    let msg = format!("{prefix}q to quit viewing.");
    let key = prefix.len()..prefix.len() + 1;
    ed.echo.message_faces = Some((msg.clone(), vec![(key, "help-key-binding")]));
    ed.message(msg);
    Ok(())
}
