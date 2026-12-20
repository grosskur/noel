//! The mark and region (design §9.5).

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::motion::{Paragraphs, forward_paragraph_in, forward_word_in};
use crate::editor::Editor;

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "set-mark-command",
            set_mark_command,
            CmdFlags::NONE,
            "ARG",
            "Set the mark at point and activate it.\nRepeated right away, deactivate it again.  With \\[universal-argument], jump to the mark\nand take a new mark from the mark ring."
        ),
        cmd!(
            "exchange-point-and-mark",
            exchange_point_and_mark,
            CmdFlags::NONE,
            "&optional ARG",
            "Swap point and mark, activating the region.\nWith a prefix argument, swap without activating it."
        ),
        cmd!(
            "mark-whole-buffer",
            mark_whole_buffer,
            CmdFlags::NONE,
            "",
            "Put point at the start of the buffer and the mark at the end."
        ),
        cmd!(
            "mark-word",
            mark_word,
            CmdFlags::NONE,
            "&optional ARG ALLOW-EXTEND",
            "Set the mark at the end of the next word; repeating extends the region\nby another word."
        ),
        cmd!(
            "mark-paragraph",
            mark_paragraph,
            CmdFlags::NONE,
            "&optional ARG ALLOW-EXTEND",
            "Put point at the start of the paragraph and the mark at its end.\nRepeating extends the region by another paragraph."
        ),
        cmd!(
            "pop-global-mark",
            pop_global_mark,
            CmdFlags::NONE,
            "",
            "Jump to the most recent global mark and rotate the global mark ring."
        ),
        cmd!(
            "pop-to-mark-command",
            pop_to_mark_command,
            CmdFlags::NONE,
            "",
            "Move point to the mark, and take a new mark from the mark ring."
        ),
        cmd!(
            "push-mark-command",
            push_mark_command_cmd,
            CmdFlags::NONE,
            "ARG &optional NOMSG",
            "Set the mark at point and activate it."
        ),
    ]
}

/// `push-mark-command`.
fn push_mark_command(ed: &mut Editor, force: bool, nomsg: bool) {
    let pt = ed.point();
    match ed.mark() {
        Some(m) if !force && m == pt => {
            ed.cur_mut().mark_active = true;
            if !nomsg {
                ed.message("Mark activated");
            }
        }
        _ => ed.push_mark(pt, nomsg, true),
    }
}

pub fn push_mark_command_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    push_mark_command(ed, !arg.is_none(), false);
    Ok(())
}

/// `pop-mark`: rotates the mark ring into the mark.
fn pop_mark(ed: &mut Editor) {
    let b = ed.cur_mut();
    if let Some(first) = b.mark_ring.pop_front() {
        if let Some(cur) = b.mark_pos() {
            let m = b.text.add_marker(cur, noel_text::Insertion::StayBefore);
            b.mark_ring.push_back(m);
        }
        let p = b.text.marker_pos(first);
        b.text.remove_marker(first);
        b.set_mark_pos(p);
    }
    ed.deactivate_mark_now();
}

pub fn pop_global_mark(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    while let Some((b, marker)) = ed.global_mark_ring.pop_front() {
        let Some(buf) = ed.buffers.get_mut(b) else {
            continue;
        };
        let Some(p) = buf.text.marker(marker) else {
            continue;
        };
        if buf.text.clip(p) != p {
            buf.text.widen();
        }
        // A window returning to a previously displayed buffer restores
        // its own point, as in switch-to-buffer.
        buf.text.set_point(p);
        ed.global_mark_ring.push_back((b, marker));
        super::buffers::switch_to_buffer_in_selected(ed, b);
        return Ok(());
    }
    Err(CmdError::user("No global mark set"))
}

pub fn pop_to_mark_command(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let Some(m) = ed.mark() else {
        return Err(CmdError::user("No mark set in this buffer"));
    };
    if ed.point() == m {
        ed.message("Mark popped");
    }
    ed.set_point(m);
    pop_mark(ed);
    Ok(())
}

pub fn set_mark_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.cur().shift_selection {
        ed.deactivate_mark_now();
    }
    if arg.is_raw() && arg.count() > 4 {
        push_mark_command(ed, false, false);
        return Ok(());
    }
    if !arg.is_none()
        || (ed.get::<crate::settings::s::SetMarkCommandRepeatPop>()
            && ed.last_command == Some("pop-to-mark-command"))
    {
        ed.this_command = Some("pop-to-mark-command");
        return pop_to_mark_command(ed, PrefixArg::None);
    }
    if ed.last_command == Some("set-mark-command") {
        if ed.region_active() {
            ed.deactivate_mark_now();
            ed.message("Mark deactivated");
        } else {
            ed.cur_mut().mark_active = true;
            ed.message("Mark activated");
        }
        return Ok(());
    }
    push_mark_command(ed, false, false);
    Ok(())
}

pub fn exchange_point_and_mark(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let Some(m) = ed.mark() else {
        return Err(CmdError::user("No mark set in this buffer"));
    };
    let temp = ed.cur().shift_selection;
    let pt = ed.point();
    // `set-mark` activates the mark; then C-u deactivates it.
    ed.set_mark(pt);
    ed.set_point(m);
    if !temp && !arg.is_none() {
        ed.deactivate_mark_now();
    }
    Ok(())
}

pub fn mark_whole_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let pt = ed.point();
    ed.push_mark(pt, false, false);
    let len = ed.text_len();
    ed.push_mark(len, false, true);
    ed.set_point(0);
    Ok(())
}

pub fn mark_word(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let extend = (ed.last_command == ed.this_command && ed.mark().is_some()) || ed.region_active();
    if extend {
        let m = ed.mark().unwrap_or(ed.point());
        let n = if arg.is_none() {
            if m < ed.point() { -1 } else { 1 }
        } else {
            arg.count()
        };
        let (p, _) = forward_word_in(&ed.cur().text, m, n, ed.word_punct());
        ed.set_mark(p);
    } else {
        let (p, _) = forward_word_in(&ed.cur().text, ed.point(), arg.count(), ed.word_punct());
        ed.push_mark(p, false, true);
    }
    Ok(())
}

pub fn mark_paragraph(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = arg.count();
    if n == 0 {
        return Err(CmdError::user("Cannot mark zero paragraphs"));
    }
    let extend = (ed.last_command == ed.this_command && ed.mark().is_some()) || ed.region_active();
    let style = Paragraphs::for_motion(ed);
    if extend {
        let m = ed.mark().unwrap();
        let p = forward_paragraph_in(&ed.cur().text, m, n, style);
        ed.set_mark(p);
    } else {
        let p = forward_paragraph_in(&ed.cur().text, ed.point(), n, style);
        ed.set_point(p);
        ed.push_mark(p, true, true);
        let b = forward_paragraph_in(&ed.cur().text, p, -n, style);
        ed.set_point(b);
    }
    Ok(())
}
