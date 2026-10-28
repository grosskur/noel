//! Prefix arguments, quitting, `M-x`, repeating, keyboard macros,
//! suspending and exiting.

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::{Editor, Input, LoopExit};
use crate::key::{KeyCode, describe_keys};
use crate::minibuffer::{Completer, HistKind, Require};

const PREFIX: CmdFlags = CmdFlags::PREFIX;

pub fn commands() -> Vec<CommandSpec> {
    #[allow(unused_mut)]
    let mut v = vec![
        cmd!(
            "universal-argument",
            universal_argument,
            PREFIX,
            "",
            "Start a prefix argument for the next command.\nAlone it means 4, and each repetition multiplies by 4; digits and a minus\nsign typed after it give a number."
        ),
        cmd!(
            "universal-argument-more",
            universal_argument_more,
            PREFIX,
            "ARG",
            "Multiply the prefix argument by 4."
        ),
        cmd!(
            "digit-argument",
            digit_argument,
            PREFIX,
            "ARG",
            "Add the digit typed to the prefix argument."
        ),
        cmd!(
            "negative-argument",
            negative_argument,
            PREFIX,
            "ARG",
            "Start a negative prefix argument, or negate the current one."
        ),
        cmd!(
            "universal-argument-minus",
            universal_argument_minus,
            PREFIX,
            "ARG",
            "Make the prefix argument negative, if it has no digits yet."
        ),
        cmd!(
            "keyboard-quit",
            keyboard_quit,
            CmdFlags::NONE,
            "",
            "Cancel the current command or prefix, deactivating the region."
        ),
        cmd!(
            "keyboard-escape-quit",
            keyboard_escape_quit,
            CmdFlags::NONE,
            "",
            "Get out of whatever is going on: deactivate the region, leave the\nminibuffer, drop a prefix argument, or delete the other windows."
        ),
        cmd!(
            "abort-recursive-edit",
            abort_recursive_edit,
            CmdFlags::NONE,
            "",
            "Cancel the minibuffer input or the recursive edit."
        ),
        cmd!(
            "abort-minibuffers",
            abort_recursive_edit_alias,
            CmdFlags::NONE,
            "",
            "Cancel the minibuffer input."
        ),
        cmd!(
            "exit-recursive-edit",
            exit_recursive_edit,
            CmdFlags::NONE,
            "",
            "Finish the recursive edit."
        ),
        cmd!(
            "execute-extended-command",
            execute_extended_command,
            CmdFlags::NONE,
            "PREFIXARG &optional COMMAND-NAME TYPED",
            "Read a command name with completion and run it.\nA prefix argument is passed on to the command."
        ),
        cmd!(
            "repeat",
            repeat,
            CmdFlags::NONE,
            "REPEAT-ARG",
            "Run the previous command again, with the same prefix argument unless a\nnew one is given.  Typing the last key again repeats once more."
        ),
        cmd!(
            "suspend-frame",
            suspend_frame,
            CmdFlags::NONE,
            "",
            "Suspend gmacs and return to the shell; `fg' resumes it."
        ),
        cmd!(
            "save-buffers-kill-terminal",
            save_buffers_kill_terminal,
            CmdFlags::NONE,
            "&optional ARG",
            "Offer to save modified file buffers, then exit gmacs."
        ),
        cmd!(
            "save-buffers-kill-emacs",
            save_buffers_kill_emacs,
            CmdFlags::NONE,
            "&optional ARG RESTART",
            "Offer to save modified file buffers, then exit gmacs."
        ),
        cmd!(
            "kill-emacs",
            kill_emacs,
            CmdFlags::NONE,
            "&optional ARG RESTART",
            "Exit gmacs right away, without saving anything."
        ),
        cmd!(
            "kmacro-start-macro",
            kmacro_start_macro,
            CmdFlags::NONE,
            "ARG",
            "Start recording the keys typed as a keyboard macro.\nThey take effect as usual while recorded."
        ),
        cmd!(
            "kmacro-start-macro-or-insert-counter",
            kmacro_start_macro_or_insert_counter,
            CmdFlags::NONE,
            "ARG",
            "Start recording a keyboard macro, or while recording, insert the macro\ncounter."
        ),
        cmd!(
            "kmacro-end-macro",
            kmacro_end_macro,
            CmdFlags::NONE,
            "ARG",
            "Stop recording the keyboard macro.\nWith a numeric argument N, also run it N - 1 more times; 0 means until\nan error."
        ),
        cmd!(
            "kmacro-end-or-call-macro",
            kmacro_end_or_call_macro,
            CmdFlags::NONE,
            "ARG &optional NO-REPEAT",
            "Stop recording the keyboard macro, or run the last one."
        ),
        cmd!(
            "kmacro-end-and-call-macro",
            kmacro_end_and_call_macro,
            CmdFlags::NONE,
            "ARG &optional NO-REPEAT",
            "Run the last keyboard macro, ending its recording first if needed.\nWith a numeric argument, run it that many times; 0 means until an error.\nAfterwards, the last key typed runs it again."
        ),
        cmd!(
            "kmacro-call-macro",
            kmacro_call_macro_cmd,
            CmdFlags::NONE,
            "ARG &optional NO-REPEAT END-MACRO MACRO",
            "Run the last keyboard macro."
        ),
        cmd!(
            "kmacro-insert-counter",
            kmacro_insert_counter,
            CmdFlags::CHANGES,
            "ARG",
            "Insert the keyboard macro counter, then increment it."
        ),
        cmd!(
            "ignore",
            ignore,
            CmdFlags::NONE,
            "&rest ARGUMENTS",
            "Do nothing."
        ),
        cmd!(
            "undefined",
            undefined,
            CmdFlags::NONE,
            "",
            "Say that the key typed isn't bound to anything."
        ),
    ];
    #[cfg(debug_assertions)]
    v.push(cmd!(
        "debug-panic",
        debug_panic,
        CmdFlags::NONE,
        "&optional ARG",
        "Panic on purpose, to test crash handling (debug builds only).\nWith a prefix argument, the next two redisplays panic instead, which\nauto-saves every modified buffer and exits."
    ));
    v
}

fn universal_argument_mode(ed: &mut Editor) {
    ed.transient_map = ed.keymaps.by_name("universal-argument-map");
}

pub fn universal_argument(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.prefix_arg = Some(PrefixArg::Raw(4));
    universal_argument_mode(ed);
    Ok(())
}

pub fn universal_argument_more(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.prefix_arg = Some(match arg {
        PrefixArg::Raw(n) => PrefixArg::Raw(n * 4),
        PrefixArg::Minus => PrefixArg::Raw(-4),
        other => other,
    });
    if matches!(ed.prefix_arg, Some(PrefixArg::Raw(_))) {
        universal_argument_mode(ed);
    }
    Ok(())
}

pub fn negative_argument(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.prefix_arg = Some(match arg {
        PrefixArg::Num(n) => PrefixArg::Num(-n),
        PrefixArg::Minus => PrefixArg::None,
        _ => PrefixArg::Minus,
    });
    universal_argument_mode(ed);
    Ok(())
}

pub fn universal_argument_minus(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if let PrefixArg::Num(_) = arg {
        // A minus after digits isn't part of the argument: run what `-`
        // normally does.
        ed.prefix_arg = Some(arg);
        if let Some(Input::Key(k)) = ed.last_input.clone() {
            ed.unread.push_front(Input::Key(k));
        }
        return Ok(());
    }
    negative_argument(ed, arg)
}

pub fn digit_argument(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let digit = match &ed.last_input {
        Some(Input::Key(k)) => match k.code {
            KeyCode::Char(c) if c.is_ascii_digit() => c as i64 - '0' as i64,
            _ => 0,
        },
        _ => 0,
    };
    ed.prefix_arg = Some(match arg {
        PrefixArg::Num(n) => PrefixArg::Num(n * 10 + if n < 0 { -digit } else { digit }),
        PrefixArg::Minus => {
            if digit == 0 {
                PrefixArg::Minus
            } else {
                PrefixArg::Num(-digit)
            }
        }
        _ => PrefixArg::Num(digit),
    });
    universal_argument_mode(ed);
    Ok(())
}

pub fn keyboard_quit(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if ed.region_active() {
        ed.deactivate_mark_now();
    }
    if ed.kmacro.recording.is_some() {
        ed.kmacro.recording = None;
    }
    ed.needs_redisplay = true;
    Err(CmdError::Quit)
}

pub fn keyboard_escape_quit(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if ed.region_active() {
        ed.deactivate_mark_now();
    } else if ed.mini.is_some() {
        ed.loop_exit = Some(LoopExit::Abort);
    } else if !ed.current_prefix_arg.is_none() {
    } else if ed.depth > 0 {
        ed.loop_exit = Some(LoopExit::Exit);
    } else if !ed.tree.is_single() {
        crate::commands::windows::delete_other_windows(ed, PrefixArg::None)?;
    }
    Ok(())
}

pub fn abort_recursive_edit(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if ed.depth == 0 {
        return Err(CmdError::user("No recursive edit is in progress"));
    }
    ed.loop_exit = Some(LoopExit::Abort);
    Ok(())
}

fn abort_recursive_edit_alias(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    abort_recursive_edit(ed, arg)
}

pub fn exit_recursive_edit(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if ed.depth == 0 {
        return Err(CmdError::user("No recursive edit is in progress"));
    }
    ed.loop_exit = Some(LoopExit::Exit);
    Ok(())
}

/// The prompt `M-x` shows for its prefix argument.
fn mx_prompt(arg: PrefixArg) -> String {
    match arg {
        PrefixArg::None => "M-x ".into(),
        PrefixArg::Minus => "- M-x ".into(),
        PrefixArg::Raw(4) => "C-u M-x ".into(),
        PrefixArg::Raw(n) => format!("{n} M-x "),
        PrefixArg::Num(n) => format!("{n} M-x "),
    }
}

/// The first key bound to a command, as `where-is-internal` with
/// `firstonly` finds it.
pub fn first_binding(ed: &Editor, name: &str) -> Option<String> {
    let id = ed.commands.lookup(name)?;
    let keys = ed.keymaps.where_is(ed.global_map, id);
    // Emacs prefers keys without a menu or remap; for us, shortest first,
    // then those without Meta via ESC.
    keys.into_iter().next().map(|k| describe_keys(&k))
}

pub fn execute_extended_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let names = ed.commands.names();
    let mut annotations = std::collections::HashMap::new();
    for n in &names {
        if let Some(target) = ed.commands.aliases.get(n) {
            annotations.insert(n.clone(), format!(" ({})", ed.commands.get(*target).name));
        } else if let Some(k) = first_binding(ed, n) {
            annotations.insert(n.clone(), format!(" ({k})"));
        }
    }
    let completer = Completer {
        table: crate::completion::Table::List(names),
        require: Require::Yes,
        annotations,
    };
    let name = ed.completing_read_with(
        &mx_prompt(arg),
        completer,
        "",
        HistKind::Command,
        Vec::new(),
    )?;
    let Some(id) = ed.commands.lookup(&name) else {
        return Err(CmdError::user(format!("[No match]: {name}")));
    };
    let spec = ed.commands.get(id);
    let (cname, run, flags) = (spec.name, spec.run, spec.flags);
    ed.this_command = Some(cname);
    ed.push_command_history(cname);
    let before = ed.echo.message.clone();
    ed.echo.message = None;
    let r = ed.call_command(cname, run, flags, arg);
    if flags.contains(CmdFlags::PREFIX) {
        return r;
    }
    r?;
    // `suggest-key-bindings`: show the key for 2 seconds, as
    // `with-temp-message` does, unless the command left a message.
    if ed.echo.message.is_none() && ed.mini.is_none() {
        if let Some(k) = first_binding(ed, cname) {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
            ed.echo.temp_message =
                Some((format!("You can run the command ‘{cname}’ with {k}"), until));
            ed.needs_redisplay = true;
        }
    } else if ed.echo.message.is_none() {
        ed.echo.message = before;
    }
    Ok(())
}

/// A prefix argument printed as Emacs prints it: `3`, `(4)`, `-`.
fn lisp_arg(a: PrefixArg) -> String {
    match a {
        PrefixArg::None => "nil".into(),
        PrefixArg::Raw(n) => format!("({n})"),
        PrefixArg::Minus => "-".into(),
        PrefixArg::Num(n) => n.to_string(),
    }
}

pub fn repeat(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let Some((id, old_arg, input)) = ed.last_repeatable.clone() else {
        return Err(CmdError::user("There is nothing to repeat"));
    };
    let spec = ed.commands.get(id);
    let (name, run, flags) = (spec.name, spec.run, spec.flags);
    let use_arg = if arg.is_none() { old_arg } else { arg };
    if use_arg.is_none() {
        ed.message(format!("Repeating command {name}"));
    } else {
        ed.message(format!("Repeating command {} {name}", lisp_arg(use_arg)));
    }
    if name == "self-insert-command" {
        // Repeats the character before point.
        let pt = ed.point();
        if let Some(c) = ed.char_before(pt) {
            ed.last_input = Some(Input::Key(crate::key::Key::char(c)));
        }
    } else if input.is_some() {
        ed.last_input = input;
    }
    ed.this_command = Some(name);
    // `z` repeats again.
    ed.transient_map = ed.keymaps.by_name("repeat-map");
    ed.call_command(name, run, flags, use_arg)?;
    ed.transient_map = ed.keymaps.by_name("repeat-map");
    Ok(())
}

pub fn suspend_frame(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.frontend.suspend();
    ed.full_redraw = true;
    Ok(())
}

pub fn save_buffers_kill_terminal(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    save_buffers_kill_emacs(ed, arg)
}

/// `save-buffers-kill-emacs`: offer to save each modified file buffer,
/// then confirm if modified buffers remain, then exit.
pub fn save_buffers_kill_emacs(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    crate::commands::files::save_some_buffers_impl(ed, !arg.is_none(), true)?;
    let modified_left = ed
        .buffer_list
        .iter()
        .any(|&b| ed.buf(b).is_file_buffer() && ed.buf(b).is_modified());
    if modified_left && !ed.y_or_n_p("Modified buffers exist; exit anyway?")? {
        return Ok(());
    }
    if ed.procs.any_running() && !confirm_kill_processes(ed)? {
        return Ok(());
    }
    ed.kill_all_processes();
    crate::files::delete_all_auto_saves(ed);
    ed.kill_emacs(0);
    Ok(())
}

/// Asks whether to kill the running processes and exit, showing them in
/// `*Process List*` at the bottom of the frame meanwhile, as
/// `save-buffers-kill-emacs` does with `list-processes`.
fn confirm_kill_processes(ed: &mut Editor) -> Result<bool, CmdError> {
    use crate::buffer::{BufferKind, Mode};
    let mut rows: Vec<(String, String)> = ed
        .procs
        .procs
        .values()
        .filter(|p| p.running())
        .map(|p| {
            let buffer = ed.buffers.get(p.buffer).map_or("--", |b| b.name.as_str());
            let command = match &p.program {
                crate::process::Program::Shell(c) => format!("sh -c {c}"),
                crate::process::Program::Argv(a) => a.join(" "),
            };
            let row = format!(
                "{:<15} {:<7} {:<7} {:<25} {:<12} {:<12} {command}",
                p.name, p.pgid, "run", buffer, "--", "Main"
            );
            (p.name.clone(), row)
        })
        .collect();
    rows.sort();
    let text: String = rows.iter().map(|(_, r)| format!("{r}\n")).collect();
    let b = ed.get_buffer_create("*Process List*", BufferKind::Special, Mode::ProcessMenu);
    {
        let buf = ed.buf_mut(b);
        buf.header_line = Some(format!(
            " {:<15} {:<7} {:<7} {:<25} {:<12} {:<12} Command",
            "Process", "PID", "Status", "Buffer", "TTY", "Thread"
        ));
        buf.with_writable(|t| {
            let len = t.len();
            t.replace(0..len, &text)
        })
        .map_err(|e| CmdError::Internal(e.into()))?;
        buf.text.set_point(0);
        buf.text.set_modified(false);
    }
    let (w, created) = crate::commands::windows::display_buffer_at_bottom(ed, b, rows.len() + 1);
    let answer = ed.y_or_n_p("Active processes exist; kill them and exit anyway?");
    if created {
        let _ = crate::commands::windows::delete_window_internal(ed, w);
    }
    crate::commands::buffers::kill_buffer_internal(ed, b);
    answer
}

pub fn kill_emacs(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.kill_emacs(if arg.is_num() { arg.count() as i32 } else { 0 });
    Ok(())
}

// ----------------------------------------------------------------
// Keyboard macros (design §11.8).

pub fn kmacro_start_macro(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.kmacro.recording.is_some() || ed.kmacro.depth > 0 {
        ed.message("Already defining keyboard macro.");
        return Ok(());
    }
    let append = arg.is_raw();
    if !append {
        ed.kmacro.counter = if arg.is_none() { 0 } else { arg.count() };
    }
    let start = if append {
        ed.kmacro.last.clone().unwrap_or_default()
    } else {
        Vec::new()
    };
    ed.kmacro.recording = Some(start);
    ed.message("Defining kbd macro...");
    Ok(())
}

pub fn kmacro_start_macro_or_insert_counter(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.kmacro.recording.is_some() || ed.kmacro.depth > 0 {
        kmacro_insert_counter(ed, arg)
    } else {
        kmacro_start_macro(ed, arg)
    }
}

pub fn kmacro_insert_counter(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = ed.kmacro.counter;
    ed.insert(&n.to_string())?;
    ed.kmacro.counter += if arg.is_none() { 1 } else { arg.count() };
    Ok(())
}

/// `end-kbd-macro`: stops recording, dropping the keys of the command
/// that ended it.
fn end_kbd_macro(ed: &mut Editor) -> CmdResult {
    let Some(mut keys) = ed.kmacro.recording.take() else {
        return Err(CmdError::user("Not defining kbd macro"));
    };
    let n = ed.this_command_keys.len().max(1);
    keys.truncate(keys.len().saturating_sub(n));
    if keys.is_empty() {
        ed.message("Ignore empty macro");
        return Ok(());
    }
    ed.kmacro.last = Some(keys);
    ed.message("Keyboard macro defined");
    Ok(())
}

pub fn kmacro_end_macro(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.kmacro.depth > 0 {
        return Ok(());
    }
    end_kbd_macro(ed)?;
    let n = arg.count();
    if n == 0 {
        execute_kbd_macro(ed, 0)?;
    } else if n > 1 {
        execute_kbd_macro(ed, n - 1)?;
    }
    Ok(())
}

/// Runs the last macro `count` times (0: until an error).
pub fn execute_kbd_macro(ed: &mut Editor, count: i64) -> CmdResult {
    let Some(keys) = ed.kmacro.last.clone() else {
        return Err(CmdError::user("No kbd macro has been defined"));
    };
    let mut i = 0;
    let saved_keys = ed.this_command_keys.clone();
    ed.kmacro.iterations = 0;
    while count == 0 || i < count {
        ed.kmacro.executing = keys.iter().cloned().collect();
        ed.kmacro.depth += 1;
        ed.kmacro.failed = false;
        let saved_last = ed.last_command;
        let saved_this = ed.this_command;
        ed.last_command = None;
        while !ed.kmacro.executing.is_empty() && !ed.kmacro.failed && ed.exiting.is_none() {
            if ed.command_loop_iteration().is_err() {
                break;
            }
        }
        ed.kmacro.depth -= 1;
        ed.last_command = saved_last;
        ed.this_command = saved_this;
        let failed = ed.kmacro.failed || !ed.kmacro.executing.is_empty();
        ed.kmacro.executing.clear();
        i += 1;
        ed.kmacro.iterations = i;
        if failed {
            ed.kmacro.failed = false;
            ed.this_command_keys = saved_keys;
            return Ok(());
        }
    }
    ed.this_command_keys = saved_keys;
    Ok(())
}

fn kmacro_call_macro(ed: &mut Editor, arg: PrefixArg, end_first: bool) -> CmdResult {
    let n = if arg.is_none() { 1 } else { arg.count() };
    // Decide now: running the macro reads other keys.
    let repeat_map = ed.keymaps.by_name("kmacro-repeat-map").unwrap();
    let repeating = ed.used_transient_map == Some(repeat_map);
    if end_first {
        end_kbd_macro(ed)?;
        if n > 1 {
            execute_kbd_macro(ed, n - 1)?;
        }
    } else {
        execute_kbd_macro(ed, n)?;
    }
    // `e` (the key that invoked the call) repeats the macro, and keeps
    // repeating it.
    let map = repeat_map;
    if n > 0
        && (ed.this_command_keys.len() > 1 || repeating)
        && let Some(&k) = ed.this_command_keys.last()
    {
        let id = ed.commands.id("kmacro-call-macro");
        ed.keymaps.get_mut(map).map.clear();
        ed.keymaps
            .get_mut(map)
            .map
            .insert(k, crate::keymap::Binding::Command(id));
        ed.transient_map = Some(map);
        if ed.echo.message.is_none() {
            ed.message(format!("(Type {} to repeat macro)", k));
        }
    }
    Ok(())
}

pub fn kmacro_call_macro_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    kmacro_call_macro(ed, arg, false)
}

pub fn kmacro_end_or_call_macro(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.kmacro.recording.is_some() {
        kmacro_call_macro(ed, arg, true)
    } else {
        kmacro_call_macro(ed, arg, false)
    }
}

pub fn kmacro_end_and_call_macro(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.kmacro.recording.is_some() {
        end_kbd_macro(ed)?;
    }
    kmacro_call_macro(ed, arg, false)
}

pub fn ignore(_ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    Ok(())
}

pub fn undefined(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.ding();
    let keys = describe_keys(&ed.this_command_keys);
    ed.message(format!("{keys} is undefined"));
    Ok(())
}

/// Panics on purpose (design §22). The command loop catches the panic; a
/// prefix argument makes redisplay panic instead.
#[cfg(debug_assertions)]
pub fn debug_panic(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if arg.is_none() {
        panic!("deliberate panic");
    }
    ed.debug_redisplay_panics = 2;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::Harness;

    // Suspending stops Emacs, so the oracle can't record what follows.
    #[test]
    fn suspend_frame_suspends_the_terminal() {
        let mut h = Harness::new().file("a.txt", "abc\n");
        h.type_keys("C-z C-x C-z x");
        assert_eq!(h.frontend.state.borrow().suspends, 2);
        assert_eq!(h.text(), "xabc\n");
    }

    // The oracle can't cover `debug-panic`, which Emacs doesn't have.

    #[cfg(debug_assertions)]
    #[test]
    fn panics_are_caught() {
        let mut h = Harness::new().file("a.txt", "abc\n").keys("x");
        h.type_keys("M-x debug-panic RET");
        assert_eq!(
            h.message().as_deref(),
            Some("gmacs bug in debug-panic: deliberate panic")
        );
        assert_eq!(h.ed.exiting, None);
        h.type_keys("y");
        assert_eq!(h.text(), "xyabc\n");
        // Two redisplay panics in a row save everything and exit.
        h.type_keys("C-u M-x debug-panic RET");
        assert_eq!((h.ed.redisplay_panics, h.ed.exiting), (1, None));
        h.ed.redisplay();
        assert_eq!(h.ed.exiting, Some(70));
        assert_eq!(h.ed.redisplay_panics, 2);
    }
}
