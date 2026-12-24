//! c++-ts-mode's own commands, which c-ts-mode.el gives its two modes
//! (`c-ts-base-mode-map`): `C-c C-q` reindents the function around
//! point, `C-c .` sets the indentation style, and `C-c C-k` changes
//! between line and block comments. (`C-c C-c` is `comment-region`.)

use noel_syntax::{CStyle, Lang};

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, Require};
use crate::settings::{SettingId, Value};

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "c-ts-mode-indent-defun",
            indent_defun,
            CmdFlags::CHANGES,
            "",
            "Indent the function, namespace or other top-level construct around point."
        ),
        cmd!(
            "c-ts-mode-set-style",
            set_style,
            CmdFlags::NONE,
            "STYLE",
            "Set the indentation style of the current buffer: gnu, k&r, linux or bsd."
        ),
        cmd!(
            "c-ts-mode-toggle-comment-style",
            toggle_comment_style,
            CmdFlags::NONE,
            "&optional ARG",
            "Change between line comments, `//', and block comments, `/* */'.\nWith a positive prefix argument use block comments, with a negative\none line comments."
        ),
    ]
}

/// `c-ts-mode-indent-defun`: `indent-region` over the defun around
/// point, which stays where it is; nothing outside one.
pub fn indent_defun(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.barf_if_read_only()?;
    let pt = ed.point();
    match ed.structure().defun_at_for_motion(pt) {
        Some(r) => crate::commands::indent::indent_region_lines(ed, r),
        None => Ok(()),
    }
}

/// `c-ts-mode-set-style`: asks for one of the styles, `gnu` if nothing
/// is typed, and makes it the buffer's `c-ts-mode-indent-style`.
pub fn set_style(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let names = CStyle::NAMES.iter().map(|s| s.to_string()).collect();
    let style = ed.completing_read(
        "Style: ",
        names,
        Require::Yes,
        "",
        HistKind::Minibuffer,
        vec!["gnu".to_string()],
    )?;
    if !matches!(ed.cur().mode.lang(), Some(Lang::C | Lang::Cpp)) {
        return Err(CmdError::user(
            "The current buffer is not in `c-ts-mode' nor `c++-ts-mode'",
        ));
    }
    ed.cur_mut()
        .local
        .runtime
        .insert(SettingId::CTsModeIndentStyle, Value::Sym(style));
    Ok(())
}

/// `c-ts-mode-toggle-comment-style`: the other style, or with a prefix
/// argument block comments if it is positive and line comments if it is
/// negative. The mode line's `C++//` or `C++/*` says which is on, and
/// `C/*` or `C//` in C, which starts with block comments.
pub fn toggle_comment_style(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let Some(lang @ (Lang::C | Lang::Cpp)) = ed.cur().mode.lang() else {
        return Ok(());
    };
    let line = !ed.cur().block_comments.unwrap_or(lang == Lang::C);
    let n = arg.count();
    if arg.is_none() || n == 0 || ((n < 0) != line) {
        ed.cur_mut().block_comments = Some(line);
    }
    Ok(())
}
