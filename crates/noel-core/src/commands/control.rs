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
            "Suspend noel and return to the shell; `fg' resumes it."
        ),
        cmd!(
            "save-buffers-kill-terminal",
            save_buffers_kill_terminal,
            CmdFlags::NONE,
            "&optional ARG",
            "Offer to save modified file buffers, then exit noel."
        ),
        cmd!(
            "save-buffers-kill-emacs",
            save_buffers_kill_emacs,
            CmdFlags::NONE,
            "&optional ARG RESTART",
            "Offer to save modified file buffers, then exit noel."
        ),
        cmd!(
            "kill-emacs",
            kill_emacs,
            CmdFlags::NONE,
            "&optional ARG RESTART",
            "Exit noel right away, without saving anything."
        ),
        cmd!(
            "kbd-macro-query",
            kbd_macro_query,
            CmdFlags::NONE,
            "FLAG",
            "Pause a keyboard macro to ask whether to continue.\nWith a prefix argument, enter a recursive edit."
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
            "Insert current value of `kmacro-counter', then increment it by ARG.\nInteractively, ARG defaults to 1.  With \\[universal-argument], insert\nthe previous value of `kmacro-counter', and do not increment the\ncurrent value."
        ),
        cmd!(
            "kmacro-set-counter",
            kmacro_set_counter,
            CmdFlags::NONE,
            "ARG",
            "Set the value of `kmacro-counter' to ARG, or prompt for value if no argument.\nWith \\[universal-argument] prefix, reset counter to its value prior to this iteration of the\nmacro."
        ),
        cmd!(
            "kmacro-name-last-macro",
            kmacro_name_last_macro,
            CmdFlags::NONE,
            "SYMBOL",
            "Assign a name to the last keyboard macro defined.\nArgument SYMBOL is the name to define; it becomes a command that runs\nthe macro."
        ),
        cmd!(
            "apply-macro-to-region-lines",
            apply_macro_to_region_lines,
            CmdFlags::NONE,
            "TOP BOTTOM &optional MACRO",
            "Apply last keyboard macro to all lines in the region.\nFor each line that begins in the region, move to the beginning of\nthe line, and run the last keyboard macro."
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
    let keys = ed
        .keymaps
        .effective_keys(&ed.buffer_keymaps(ed.current), id);
    // Emacs prefers keys without a menu or remap; for us, shortest first,
    // then those without Meta via ESC.
    keys.into_iter().next().map(|k| describe_keys(&k))
}

pub fn execute_extended_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let mut names = ed.commands.names();
    // The Markdown table commands are not autoloaded in Emacs and
    // require a Markdown buffer, even for converting a region.
    if ed.cur().mode.lang() != Some(noel_syntax::Lang::Markdown) {
        names.retain(|name| !name.starts_with("markdown-ts-table-"));
    }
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
    // `execute-extended-command`, and then the command it runs.
    ed.commit_command_history();
    ed.this_command = Some(cname);
    ed.push_command_history(cname);
    let before = ed.echo.message.clone();
    ed.echo.message = None;
    let r = ed.command_execute(cname, run, flags, arg, true);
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
    if modified_left && !ed.yes_or_no_p("Modified buffers exist; exit anyway?")? {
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
    let answer = ed.yes_or_no_p("Active processes exist; kill them and exit anyway?");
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
        let k = &mut ed.kmacro;
        let initial = k.initial_counter.take();
        k.counter = if arg.is_none() {
            initial.unwrap_or(0)
        } else {
            arg.count()
        };
        k.counter_start = k.counter;
        k.last_counter = k.counter;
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

/// The counter takes a value set before, if any.
fn take_initial_counter(ed: &mut Editor) {
    if let Some(n) = ed.kmacro.initial_counter.take() {
        ed.kmacro.counter = n;
    }
}

/// `kmacro-display-counter`.
fn display_counter(ed: &mut Editor, n: i64) {
    ed.message(format!("New macro counter value: {n} ({n})"));
}

pub fn kmacro_insert_counter(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    take_initial_counter(ed);
    if arg.is_raw() {
        // The value before the last increment, unchanged.
        let n = ed.kmacro.last_counter;
        return ed.insert(&n.to_string());
    }
    let n = ed.kmacro.counter;
    ed.insert(&n.to_string())?;
    // `kmacro-add-counter`.
    let k = &mut ed.kmacro;
    k.last_counter = k.counter;
    k.counter += arg.count();
    if ed.kmacro.depth == 0 {
        let n = ed.kmacro.counter;
        display_counter(ed, n);
    }
    Ok(())
}

/// `kmacro-set-counter` (`C-x C-k C-c`): with no macro being defined or
/// run, the value the next one starts from; in one, the counter, or with
/// `C-u` what it was at the start of this iteration.
pub fn kmacro_set_counter(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = if arg.is_none() {
        read_number(ed, "Macro counter value: ")?
    } else {
        arg.count()
    };
    let k = &mut ed.kmacro;
    if k.recording.is_none() && k.depth == 0 {
        k.initial_counter = Some(n);
        display_counter(ed, n);
        return Ok(());
    }
    k.last_counter = k.counter;
    k.counter = if arg.is_raw() { k.counter_start } else { n };
    if k.depth == 0 {
        let n = k.counter;
        display_counter(ed, n);
    }
    Ok(())
}

/// `read-number` with no default: asks again until a number is given.
fn read_number(ed: &mut Editor, prompt: &str) -> Result<i64, CmdError> {
    loop {
        let s = ed.read_string(prompt, None, HistKind::Minibuffer)?;
        // `read`, of the first thing typed.
        if let Some(Ok(n)) = s.split_whitespace().next().map(str::parse::<i64>) {
            return Ok(n);
        }
        ed.message("Please enter a number.");
    }
}

/// `kmacro-name-last-macro` (`C-x C-k n`): makes a command of the last
/// macro, which runs it with a counter of its own, starting from the
/// counter as it is now.
pub fn kmacro_name_last_macro(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let name = ed.read_string("Name for last kbd macro: ", None, HistKind::Minibuffer)?;
    let Some(keys) = ed.kmacro.last.clone() else {
        return Err(CmdError::user("No keyboard macro defined"));
    };
    let named = ed.kmacro.named.keys().find(|n| **n == name).copied();
    if named.is_none() && ed.commands.lookup(&name).is_some() {
        return Err(CmdError::user(format!(
            "Function {name} is already defined and not a keyboard macro"
        )));
    }
    if name.is_empty() {
        return Err(CmdError::user("No command name given"));
    }
    let counter = ed.kmacro.counter;
    let name = match named {
        Some(n) => n,
        None => {
            let n: &'static str = Box::leak(name.into_boxed_str());
            ed.commands.register(crate::command::CommandSpec {
                name: n,
                doc: "Keyboard macro.",
                args: "&optional ARG",
                run: run_named_macro,
                flags: CmdFlags::NONE,
            });
            n
        }
    };
    ed.kmacro.named.insert(name, (keys, counter));
    Ok(())
}

/// A macro named with `C-x C-k n`, run as many times as the prefix
/// argument says (0: until an error), with its own counter, which the
/// global one is set aside for (the `kmacro` closure).
fn run_named_macro(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let Some(name) = ed.this_command else {
        return Ok(());
    };
    let Some((keys, counter)) = ed.kmacro.named.get(name).cloned() else {
        return Ok(());
    };
    let saved = std::mem::replace(&mut ed.kmacro.counter, counter);
    let result = run_macro(ed, &keys, arg.count(), true);
    let counter = std::mem::replace(&mut ed.kmacro.counter, saved);
    // Kept only if the macro ran to its end, as an error unwinds it.
    if let Ok(true) = result
        && let Some(m) = ed.kmacro.named.get_mut(name)
    {
        m.1 = counter;
    }
    result.map(|_| ())
}

/// `apply-macro-to-region-lines` (`C-x C-k r`): runs the last macro at
/// the start of each line that starts in the region, with the mark
/// inactive. A macro that fails ends it there. Point stays.
pub fn apply_macro_to_region_lines(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let r = ed.region_or_error()?;
    let Some(keys) = ed.kmacro.last.clone() else {
        return Err(CmdError::user("No keyboard macro has been defined"));
    };
    let b = ed.current;
    let t = &ed.cur().text;
    let first = if t.bol(r.start) == r.start {
        r.start
    } else {
        (t.eol(r.start) + 1).min(t.len())
    };
    let pt = t.point();
    let text = &mut ed.buf_mut(b).text;
    let saved = text.add_marker(pt, noel_text::Insertion::StayBefore);
    let end = text.add_marker(r.end, noel_text::Insertion::StayBefore);
    let next = text.add_marker(first, noel_text::Insertion::StayBefore);
    // The macro might kill the buffer, which mustn't count these as lost.
    ed.held_markers.extend([saved, end, next].map(|m| (b, m)));
    let mark_active = ed.buf(b).mark_active;
    let result = (|| -> CmdResult {
        loop {
            if !ed.buffers.contains_key(b) {
                return Err(CmdError::user("Marker does not point anywhere"));
            }
            let t = &ed.buf(b).text;
            let line = t.marker_pos(next);
            if line >= t.marker_pos(end) {
                return Ok(());
            }
            let after = (t.eol(line) + 1).min(t.len());
            let text = &mut ed.buf_mut(b).text;
            text.set_marker(next, after);
            text.set_point(line);
            let here = text.add_marker(line, noel_text::Insertion::StayBefore);
            ed.held_markers.push((b, here));
            ed.buf_mut(b).mark_active = false;
            let done = run_macro(ed, &keys, 1, false);
            ed.held_markers.retain(|&(_, m)| m != here);
            let Some(buf) = ed.buffers.get_mut(b) else {
                return Err(CmdError::user("Marker does not point anywhere"));
            };
            buf.mark_active = mark_active;
            let back = buf.text.marker_pos(here);
            buf.text.remove_marker(here);
            buf.text.set_point(back);
            if !done? {
                return Ok(());
            }
        }
    })();
    ed.held_markers.retain(|&(hb, _)| hb != b);
    if let Some(buf) = ed.buffers.get_mut(b) {
        let back = buf.text.marker_pos(saved);
        for m in [saved, end, next] {
            buf.text.remove_marker(m);
        }
        buf.text.set_point(back);
    }
    result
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

/// While the macro is paused, read from the keyboard. In particular,
/// neither the answer nor a recursive edit belongs to the recording.
pub fn kbd_macro_query(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.kmacro.depth == 0 {
        if ed.kmacro.recording.is_none() {
            return Err(CmdError::user("Not defining or executing kbd macro"));
        }
        if arg.is_none() {
            return Ok(());
        }
    }
    let recording = ed.kmacro.recording.take();
    let depth = std::mem::take(&mut ed.kmacro.depth);
    let mut pending = std::mem::take(&mut ed.kmacro.executing);
    let result = (|| {
        if !arg.is_none() {
            return ed.recursive_edit();
        }
        loop {
            let k = ed.read_key(Some("Proceed with macro? (Y, N, RET, C-l, C-r) "))?;
            match k.to_string().as_str() {
                "y" | "Y" | "SPC" => break,
                "n" | "N" | "DEL" => {
                    pending.clear();
                    break;
                }
                "q" | "Q" | "RET" => {
                    ed.kmacro.failed = true;
                    break;
                }
                "C-g" => return Err(CmdError::Quit),
                "C-l" => ed.full_redraw = true,
                "C-r" => ed.recursive_edit()?,
                _ => ed.frontend.bell(),
            }
        }
        Ok(())
    })();
    ed.kmacro.recording = recording;
    ed.kmacro.depth = depth;
    ed.kmacro.executing = pending;
    result
}

/// Runs the last macro `count` times (0: until an error).
pub fn execute_kbd_macro(ed: &mut Editor, count: i64) -> CmdResult {
    let Some(keys) = ed.kmacro.last.clone() else {
        return Err(CmdError::user("No kbd macro has been defined"));
    };
    run_macro(ed, &keys, count, true).map(|_| ())
}

/// How deep macros may run macros. Emacs has no such number: a macro that
/// runs itself through `apply-macro-to-region-lines` gets about this far
/// before `max-lisp-eval-depth` stops it.
const MAX_MACRO_DEPTH: u32 = 100;

/// Runs the macro `keys` `count` times (0 or less: until an error), each time
/// first noting the counter with `setup` (`kmacro-loop-setup-function`).
/// Whether it ran them all without an error.
fn run_macro(ed: &mut Editor, keys: &[Input], count: i64, setup: bool) -> Result<bool, CmdError> {
    // A macro that runs itself would never end. Emacs's ends when its
    // commands nest deeper than `max-lisp-eval-depth`.
    if ed.kmacro.depth >= MAX_MACRO_DEPTH {
        return Err(CmdError::user("Lisp nesting exceeds ‘max-lisp-eval-depth’"));
    }
    let mut i = 0;
    let saved_keys = ed.this_command_keys.clone();
    ed.kmacro.iterations = 0;
    while count <= 0 || i < count {
        if setup {
            ed.kmacro.counter_start = ed.kmacro.counter;
        }
        ed.kmacro.executing = keys.iter().cloned().collect();
        ed.kmacro.depth += 1;
        ed.kmacro.failed = false;
        let saved_last = ed.last_command;
        let saved_this = ed.this_command;
        ed.last_command = None;
        while !ed.kmacro.executing.is_empty() && !ed.kmacro.failed && ed.exiting.is_none() {
            // `C-g` ends a macro between its commands: one that runs
            // until an error may never meet one.
            if let Err(quit) = ed.check_quit() {
                ed.report_error("", &quit);
                break;
            }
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
            // An error ends the macros this one runs in too, as it
            // returns to Emacs's top level.
            ed.kmacro.failed = ed.kmacro.depth > 0;
            ed.this_command_keys = saved_keys;
            ed.macro_commands_done();
            // `bitch_at_user`'s error.
            if std::mem::take(&mut ed.kmacro.bell) {
                let n = i - 1;
                ed.message(format!(
                    "After {n} kbd macro iteration{}: Keyboard macro terminated by a command ringing the bell",
                    if n == 1 { "" } else { "s" }
                ));
            }
            return Ok(false);
        }
    }
    ed.this_command_keys = saved_keys;
    ed.macro_commands_done();
    Ok(true)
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

    // The oracle's keys are all typed before any is read, so it can't
    // type `C-g` while a macro runs.
    #[test]
    fn quit_ends_a_macro_that_would_run_forever() {
        let mut h = Harness::new().file("a.txt", "abc\n").keys("<f3> x <f4>");
        h.frontend.state.borrow_mut().quit = true;
        // With a zero argument the macro runs until an error, which
        // typing x never is.
        h.type_keys("C-u 0 C-x e");
        assert_eq!(
            h.message().as_deref(),
            Some("After 0 kbd macro iterations: Quit")
        );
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
            Some("noel bug in debug-panic: deliberate panic")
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
