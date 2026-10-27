//! Setting commands: `M-x set-variable`, `C-x f`, and global minor modes
//! that are settings (`display-time-mode`).

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, Require};
use crate::settings::{SettingId, Value, s};

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "set-variable",
            set_variable,
            n,
            "VARIABLE VALUE &optional MAKE-LOCAL",
            "Set a setting to a value read from the minibuffer.\nPer-buffer settings change in the current buffer only."
        ),
        cmd!(
            "set-fill-column",
            set_fill_column,
            n,
            "ARG",
            "Set `fill-column' to the prefix argument, or to the current column."
        ),
        cmd!(
            "display-time-mode",
            display_time_mode,
            n,
            "&optional ARG",
            "Toggle the time in the mode line.\nWith a prefix argument, show it if the argument is positive, else\nhide it."
        ),
    ]
}

pub fn display_time_mode(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let on = if arg.is_none() {
        !ed.get::<s::DisplayTimeMode>()
    } else {
        arg.count() > 0
    };
    ed.set_setting(SettingId::DisplayTimeMode, Value::Bool(on));
    if on {
        ed.update_clock();
    }
    ed.message(format!(
        "Display-Time mode {}",
        if on { "enabled" } else { "disabled" }
    ));
    Ok(())
}

pub fn set_variable(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let names: Vec<String> = SettingId::ALL
        .iter()
        .map(|id| id.name().to_string())
        .collect();
    let name = ed.completing_read(
        "Set variable: ",
        names,
        Require::Yes,
        "",
        HistKind::Variable,
        Vec::new(),
    )?;
    let id = SettingId::from_name(&name)
        .ok_or_else(|| CmdError::user(format!("No such variable: {name}")))?;
    let cur = ed.setting_value(id, Some(ed.current)).to_string();
    let prompt = format!("Set {name} to value: ");
    let opts = crate::minibuffer::ReadOpts {
        history: Some(HistKind::Minibuffer),
        defaults: vec![cur],
        ..Default::default()
    };
    let input = ed.read_from_minibuffer(&prompt, opts)?;
    let v = id.spec().kind.parse(&input).map_err(CmdError::user)?;
    ed.set_setting(id, v);
    Ok(())
}

pub fn set_fill_column(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let old = ed.get::<s::FillColumn>();
    let new = if arg.is_num() || arg == PrefixArg::Minus {
        arg.count()
    } else if arg.is_raw() {
        let s = ed.read_string(
            &format!("Set fill-column to (default {old}): "),
            None,
            HistKind::Minibuffer,
        )?;
        if s.trim().is_empty() {
            old
        } else {
            s.trim()
                .parse()
                .map_err(|_| CmdError::user("Please enter a number."))?
        }
    } else {
        let pt = ed.point();
        let tw = ed.get::<s::TabWidth>().max(1) as usize;
        crate::display::layout::current_column(&ed.cur().text, pt, tw) as i64
    };
    if new < 0 {
        return Err(CmdError::user(
            "set-fill-column requires an explicit argument",
        ));
    }
    ed.cur_mut()
        .local
        .runtime
        .insert(SettingId::FillColumn, Value::Int(new));
    ed.message(format!("Fill column set to {new} (was {old})"));
    Ok(())
}
