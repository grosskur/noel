//! Command loop, input reading, key dispatch, timers and redisplay (design §11).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::buffer::BufferId;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandId, PrefixArg};
use crate::frontend::{Event, Poll, Signal};
use crate::key::{Key, KeySeq, describe_keys};
use crate::keymap::{KeymapId, Lookup};
use crate::settings::s;

use super::{BoundaryCause, Editor, Input, LoopExit, Lossage, ReadEnd, panic_message, unshift};

/// Infer the Python offset once, on the first tree (which may arrive
/// from the worker). Editing the first suite mustn't change it.
fn guess_python_offset(b: &mut crate::buffer::Buffer, settings: &crate::settings::Settings) {
    use crate::settings::{FromValue, SettingId, Value};
    if b.syntax_lang == Some(noel_syntax::Lang::Python) {
        let (width, _) = settings.lookup(SettingId::TabWidth, Some(&b.local), Some("python"));
        b.local.python_indent_offset = b
            .structure()
            .python_guess_offset(i64::from_value(width) as usize)
            .map(|n| Value::Int(n as i64));
    }
}

impl Editor {
    /// Reads one input, redisplaying when idle and running timers.
    pub fn read_input(&mut self, deadline: Option<Instant>) -> Result<Input, ReadEnd> {
        loop {
            if self.exiting.is_some() || self.input_closed {
                return Err(ReadEnd::Closed);
            }
            if let Some(i) = self.unread.pop_front() {
                return Ok(i);
            }
            if let Some(i) = self.kmacro.executing.pop_front() {
                return Ok(i);
            }
            if self.kmacro.depth > 0 {
                return Err(ReadEnd::MacroEnd);
            }
            // Check for input without blocking first, so that redisplay
            // is skipped while input is pending.
            let ev = match self.frontend.poll(Some(Instant::now())) {
                Poll::Timeout => {
                    if self.needs_redisplay || self.full_redraw {
                        self.redisplay();
                    }
                    let d = self.next_deadline(deadline);
                    self.frontend.poll(d)
                }
                other => other,
            };
            match ev {
                Poll::Event(e) => {
                    if let Some(i) = self.handle_event(e) {
                        if let Input::Key(k) = &i {
                            self.record_lossage(Lossage::Key(*k));
                        }
                        self.clock.last_input = Instant::now();
                        self.clock.input_events_since_auto_save += 1;
                        if let Some(rec) = &mut self.kmacro.recording {
                            rec.push(i.clone());
                        }
                        return Ok(i);
                    }
                }
                Poll::Timeout => {
                    self.run_timers();
                    if deadline.is_some_and(|d| Instant::now() >= d) {
                        return Err(ReadEnd::Timeout);
                    }
                }
                Poll::Closed => {
                    if !self.input_closed {
                        if let Some(mut hook) = self.on_input_closed.take() {
                            hook(self);
                        }
                        self.input_closed = true;
                    }
                    return Err(ReadEnd::Closed);
                }
            }
        }
    }

    /// `sleep-for`: shows the screen and waits, until input arrives, which
    /// is kept to be read next.
    pub fn sleep_for(&mut self, d: Duration) {
        if self.kmacro.depth > 0 || !self.unread.is_empty() {
            return;
        }
        if self.needs_redisplay || self.full_redraw {
            self.redisplay();
        }
        // Input that has run out is left for the next read to find.
        if let Poll::Event(e) = self.frontend.poll(Some(Instant::now() + d))
            && let Some(i) = self.handle_event(e)
        {
            self.unread.push_back(i);
        }
    }

    /// Handles a non-key event, or returns the input it carries.
    fn handle_event(&mut self, e: Event) -> Option<Input> {
        match e {
            Event::Key(k) => {
                if k == Key::ctrl('g') && self.quits_handled > 0 {
                    self.quits_handled -= 1;
                    return None;
                }
                // The input thread sets the quit flag as well; a C-g read as
                // a key has been handled by reading it.
                if k == Key::ctrl('g') {
                    self.frontend.take_quit();
                }
                Some(Input::Key(k))
            }
            Event::Paste(s) => Some(Input::Paste(s)),
            Event::Resize { cols, rows } => {
                self.resize_frame(cols, rows);
                None
            }
            Event::FocusIn => {
                crate::files::check_all_changed_on_disk(self);
                None
            }
            Event::FocusOut => None,
            Event::Wake => {
                self.poll_syntax();
                self.poll_processes();
                crate::lsp::poll(self);
                None
            }
            Event::Signal(Signal::Hup | Signal::Term) => {
                crate::files::emergency_auto_save(self);
                self.exiting = Some(1);
                None
            }
            Event::Signal(Signal::Tstp) => {
                self.frontend.suspend();
                self.full_redraw = true;
                None
            }
            Event::Signal(Signal::Cont) => {
                self.full_redraw = true;
                self.needs_redisplay = true;
                None
            }
        }
    }

    /// The earliest timer deadline, or `deadline` if earlier.
    fn next_deadline(&self, deadline: Option<Instant>) -> Option<Instant> {
        let mut d = Some(self.clock.next_time_update);
        let mut add = |x: Instant| d = Some(d.map_or(x, |y: Instant| y.min(x)));
        if let Some(x) = deadline {
            add(x);
        }
        if let Some((_, Some(t))) = &self.echo.minibuffer_message {
            add(*t);
        }
        if let Some((_, t)) = &self.echo.temp_message {
            add(*t);
        }
        if let Some(t) = self.paren_due
            && t > Instant::now()
        {
            add(t);
        }
        if let Some(t) = self.procs.next_deadline() {
            add(t);
        }
        if let Some(h) = &self.next_error_highlight {
            add(h.until);
        }
        let timeout = self.get::<s::AutoSaveTimeout>();
        if timeout > 0 && crate::files::any_needs_auto_save(self) {
            add(self.clock.last_input + Duration::from_secs(timeout as u64));
        }
        if self.get::<s::GlobalAutoRevertMode>() {
            add(self.clock.next_auto_revert);
        }
        if let Some(t) = self.lsp.next_deadline(self) {
            add(t);
        }
        d
    }

    pub(crate) fn run_timers(&mut self) {
        self.poll_processes();
        crate::lsp::run_timers(self);
        let now = Instant::now();
        if self
            .next_error_highlight
            .as_ref()
            .is_some_and(|h| now >= h.until)
        {
            self.next_error_highlight = None;
            self.needs_redisplay = true;
        }
        if self.paren_due.is_some_and(|t| now >= t) && !self.paren_shown {
            self.paren_shown = true;
            self.needs_redisplay = true;
        }
        if now >= self.clock.next_time_update {
            self.update_clock();
            self.needs_redisplay = true;
        }
        if let Some((_, Some(t))) = &self.echo.minibuffer_message
            && now >= *t
        {
            self.echo.minibuffer_message = None;
            self.needs_redisplay = true;
        }
        if let Some((_, t)) = &self.echo.temp_message
            && now >= *t
        {
            self.echo.temp_message = None;
            self.needs_redisplay = true;
        }
        let timeout = self.get::<s::AutoSaveTimeout>();
        if timeout > 0 && now >= self.clock.last_input + Duration::from_secs(timeout as u64) {
            crate::files::do_auto_save(self, false);
            self.clock.last_input = now;
        }
        if self.get::<s::GlobalAutoRevertMode>() && now >= self.clock.next_auto_revert {
            crate::commands::autorevert::auto_revert_buffers(self);
        }
        // Language servers last, so that what the timers above changed
        // (a reverted buffer) is scheduled to be sent.
        crate::lsp::arm_changes(self);
    }

    /// Removes temporary messages, which Emacs shows while a command
    /// waits (`sit-for`), so they are gone by the time it is idle. Tests
    /// use this to see the screen as it is once the editor has gone idle.
    pub fn expire_timed_messages(&mut self) {
        self.echo.temp_message = None;
        if self.echo.minibuffer_sit_for {
            self.echo.minibuffer_message = None;
            self.echo.minibuffer_sit_for = false;
        }
        if self.paren_due.is_some() {
            self.paren_due = Some(Instant::now());
        }
        self.needs_redisplay = true;
    }

    /// Refreshes the mode line's clock text.
    pub fn update_clock(&mut self) {
        let h24 = self.get::<s::DisplayTime24hrFormat>();
        let (text, secs_left) = crate::display::modeline::time_string(h24);
        self.clock.time_string = text;
        self.clock.next_time_update = Instant::now() + Duration::from_secs(secs_left.max(1));
    }

    /// The keymaps active for the next key sequence, highest priority
    /// first.
    pub fn active_keymaps(&self) -> Vec<KeymapId> {
        let mut maps = Vec::new();
        if let Some(t) = self.transient_map {
            maps.push(t);
        }
        if let Some(o) = self.overriding_map {
            maps.push(o);
        }
        if self.current == self.minibuffer
            && let Some(m) = &self.mini
        {
            maps.push(m.keymap);
            maps.push(self.global_map);
        } else {
            maps.extend(self.buffer_keymaps(self.current));
        }
        maps
    }

    /// The keymaps of buffer `b`'s modes, then the global map.
    pub fn buffer_keymaps(&self, b: BufferId) -> Vec<KeymapId> {
        let mut maps = Vec::new();
        maps.extend(crate::keymaps::minor_mode_maps(self, b));
        maps.extend(self.keymaps.by_name(self.buf(b).mode.command()));
        maps.extend(crate::keymaps::mode_map(self, self.buf(b).mode));
        maps.push(self.global_map);
        maps
    }

    /// Reads a complete key sequence and finds its command (design §10.3).
    /// Returns `None` for an undefined sequence.
    pub fn read_key_sequence(&mut self) -> Result<(KeySeq, Option<CommandId>), ReadEnd> {
        let mut keys = KeySeq::new();
        let mut echoing = false;
        self.echo.posted_during_read = false;
        loop {
            let echo_secs = self.get::<s::EchoKeystrokes>();
            let deadline = if !keys.is_empty() && !echoing && echo_secs > 0 {
                Some(Instant::now() + Duration::from_secs(echo_secs as u64))
            } else {
                None
            };
            let input = match self.read_input(deadline) {
                Ok(i) => i,
                Err(ReadEnd::Timeout) => {
                    echoing = true;
                    self.echo_keys(&keys);
                    continue;
                }
                Err(e) => return Err(e),
            };
            if keys.is_empty() {
                // A new command, typed or run from a macro: clear the
                // previous message.
                if !self.echo.posted_during_read {
                    self.echo.message = None;
                }
                self.echo.minibuffer_message = None;
                self.echo.temp_message = None;
                self.needs_redisplay = true;
            }
            let key = match input {
                Input::Paste(s) => {
                    self.paste = Some(s);
                    self.last_input = Some(Input::Paste(String::new()));
                    self.echo.keystrokes = None;
                    let id = self.commands.lookup("xterm-paste");
                    return Ok((keys, id));
                }
                Input::Key(k) => k,
            };
            self.last_input = Some(Input::Key(key));
            keys.push(key);
            let maps = self.active_keymaps();
            match self.keymaps.lookup(&maps, &keys) {
                Lookup::Command(c) => {
                    self.echo.keystrokes = None;
                    return Ok((keys, Some(c)));
                }
                Lookup::Prefix => {
                    if echoing {
                        self.echo_keys(&keys);
                    }
                }
                Lookup::Undefined => {
                    // Shift translation: try the key without Shift
                    // (`S-<right>` is `<right>` with shift selection).
                    if let Some(unshifted) = unshift(key, keys.len() > 1)
                        && self.keymaps.source(&maps, &keys).is_none()
                    {
                        let mut alt = keys.clone();
                        *alt.last_mut().unwrap() = unshifted;
                        match self.keymaps.lookup(&maps, &alt) {
                            Lookup::Command(c) => {
                                self.shift_translated = true;
                                // The command sees the key it's bound to,
                                // as Emacs's `last-command-event` is the
                                // translated one: `S-SPC` inserts a space.
                                self.last_input = Some(Input::Key(unshifted));
                                self.echo.keystrokes = None;
                                return Ok((alt, Some(c)));
                            }
                            Lookup::Prefix => {
                                keys = alt;
                                continue;
                            }
                            Lookup::Undefined => {}
                        }
                    }
                    self.echo.keystrokes = None;
                    return Ok((keys, None));
                }
            }
        }
    }

    fn echo_keys(&mut self, keys: &[Key]) {
        let mut s = String::new();
        if let Some(p) = self.prefix_arg
            && !p.is_none()
        {
            s.push_str(&p.describe());
            s.push(' ');
        }
        s.push_str(&describe_keys(keys));
        s.push('-');
        self.echo.keystrokes = Some(s);
        self.needs_redisplay = true;
    }

    // ----------------------------------------------------------------
    // The command loop (design §11.4).

    /// Runs the top-level command loop until the editor exits. Returns the
    /// exit code.
    pub fn run(&mut self) -> i32 {
        // A search for a long pattern stops when `C-g` is typed.
        noel_text::watch_quit(self.frontend.quit_flag());
        loop {
            if let Some(code) = self.exiting {
                return code;
            }
            if self.input_closed {
                return 0;
            }
            self.loop_exit = None;
            if self.command_loop_iteration().is_err() && !self.input_closed {
                continue;
            }
        }
    }

    /// Runs a nested command loop until a command requests an exit
    /// (`recursive-edit`). `Err(Quit)` if it was aborted.
    pub fn recursive_edit(&mut self) -> CmdResult {
        self.depth += 1;
        let result = loop {
            if self.exiting.is_some() || self.input_closed {
                break Err(CmdError::Quit);
            }
            if let Err(e) = self.command_loop_iteration() {
                break Err(match e {
                    ReadEnd::MacroEnd => CmdError::user("Keyboard macro terminated"),
                    _ => CmdError::Quit,
                });
            }
            match self.loop_exit.take() {
                Some(LoopExit::Exit) => break Ok(()),
                Some(LoopExit::Abort) => break Err(CmdError::Quit),
                None => {}
            }
        };
        self.depth -= 1;
        result
    }

    /// One iteration: read a key sequence and run its command.
    pub fn command_loop_iteration(&mut self) -> Result<(), ReadEnd> {
        self.current = self.windows[self.selected].buffer;
        self.this_command = None;
        self.shift_translated = false;
        let (keys, cmd) = self.read_key_sequence()?;
        self.point_before_adjustment = None;
        self.used_transient_map = self.transient_map;
        if let Some(t) = self.transient_map.take() {
            // `indent-rigidly`'s transient map deactivates the mark on exit.
            let in_map =
                cmd.is_some_and(|c| self.commands.get(c).name.starts_with("indent-rigidly-"));
            if Some(t) == self.keymaps.by_name("indent-rigidly-map") && !in_map {
                self.deactivate_mark_now();
            }
        }
        self.current = self.windows[self.selected].buffer;
        // A window start a scroll command chose holds only until the next
        // command (Emacs clears `force_start` here too).
        let sel = self.selected;
        self.windows[sel].force_start = false;
        let mut all = std::mem::take(&mut self.prefix_keys);
        all.extend(keys.iter().copied());
        self.this_command_keys = all;
        self.isearch_pre_command(&keys, cmd);
        let name = cmd.map(|c| self.commands.get(c).name);
        crate::lsp::pre_command(self, name);
        // `compilation-goto-locus-delete-o` on `pre-command-hook`.
        if self.next_error_highlight.take().is_some() {
            self.needs_redisplay = true;
        }
        match cmd {
            None => {
                // `undefined`: an error while defining a macro, which ends
                // the definition; otherwise a message.
                // `recent-keys` has a command of nil for it.
                self.record_lossage(Lossage::Command("nil"));
                let desc = describe_keys(&keys);
                let msg = format!("{desc} is undefined");
                if self.kmacro.recording.is_some() {
                    self.report_error("undefined", &CmdError::User(msg));
                } else {
                    self.ding();
                    self.message(msg);
                }
                self.prefix_arg = None;
                self.prefix_keys.clear();
                self.last_command = None;
            }
            Some(id) => self.execute_command(id),
        }
        Ok(())
    }

    /// `isearch-pre-command-hook`: a key `isearch-mode-map` doesn't bind
    /// ends the search before its command runs, except a prefix-argument
    /// command (`isearch-allow-prefix`).
    fn isearch_pre_command(&mut self, keys: &[Key], cmd: Option<CommandId>) {
        if self.isearch.is_none() {
            return;
        }
        let Some(map) = self.keymaps.by_name("isearch-mode-map") else {
            return;
        };
        let in_map = matches!(self.keymaps.lookup(&[map], keys), Lookup::Command(_));
        let prefix = cmd.is_some_and(|c| self.commands.get(c).flags.contains(CmdFlags::PREFIX));
        if !in_map && !prefix {
            self.isearch_done(false, false);
        }
    }

    /// Runs command `id` with the pending prefix argument, with undo
    /// boundaries, error reporting and post-command processing.
    pub fn execute_command(&mut self, id: CommandId) {
        // Queued keys (including macros) can edit a newly opened buffer
        // before its first redisplay. Infer Python's offset from the
        // original contents even in that case.
        if self.cur().mode.lang() == Some(noel_syntax::Lang::Python)
            && self.cur().syntax_lang != self.cur().mode.lang()
        {
            self.update_syntax();
        }
        let spec = self.commands.get(id);
        let (name, run, flags) = (spec.name, spec.run, spec.flags);
        self.record_lossage(Lossage::Command(name));
        self.this_command = Some(name);
        self.current_prefix_arg = self.prefix_arg.take().unwrap_or(PrefixArg::None);
        self.deactivate_mark = false;
        self.add_undo_boundaries();
        let cur = self.current;
        let pt = self.buffers[cur].point();
        self.point_before_command = Some((cur, pt));
        for (bid, b) in self.buffers.iter_mut() {
            b.text
                .set_point_before_command(if bid == cur { Some(pt) } else { None });
        }
        self.tick_snapshot = self
            .buffers
            .iter()
            .map(|(id, b)| (id, b.text.tick()))
            .collect();
        if !flags.contains(CmdFlags::SHIFT_SELECT) && !flags.contains(CmdFlags::PREFIX) {
            self.goal_column_reset_unless_vertical(name);
        }

        let arg = self.current_prefix_arg;
        // A command run inside another's minibuffer is recorded apart.
        let recorded = std::mem::replace(&mut self.command_recorded, false);
        let to_record = self.command_to_record.take();
        let result = self.command_execute(name, run, flags, arg, false);
        // Even if it then failed: its arguments were read.
        self.commit_command_history();
        self.command_to_record = to_record;
        self.command_recorded = recorded;
        if let Err(e) = &result {
            if !(self.input_closed || self.exiting.is_some()) || !matches!(e, CmdError::Quit) {
                self.report_error(name, e);
            }
            self.prefix_arg = None;
        }
        if flags.contains(CmdFlags::PREFIX) && result.is_ok() {
            // `prefix-command-preserve-state`: the next command sees the
            // real last command, and its keys include these.
            self.this_command = self.last_command;
            self.prefix_keys = self.this_command_keys.clone();
        } else {
            self.post_command(flags, result.is_ok());
            if !matches!(
                name,
                "repeat" | "universal-argument" | "digit-argument" | "negative-argument"
            ) {
                self.last_repeatable = Some((id, arg, self.last_input.clone()));
            }
        }
    }

    /// `command-execute`: calls a command, unless it is disabled, which
    /// asks first (`disabled-command-function`). `by_name` says `M-x` ran
    /// it, which the question says.
    pub fn command_execute(
        &mut self,
        name: &'static str,
        run: crate::command::CommandFn,
        flags: CmdFlags,
        arg: PrefixArg,
        by_name: bool,
    ) -> CmdResult {
        if self.disabled_commands.contains(name)
            && self.get::<s::DisabledCommandFunction>() != "nil"
        {
            return crate::commands::novice::disabled_command(self, name, run, flags, arg, by_name);
        }
        self.call_command(name, run, flags, arg)
    }

    /// Calls a command function inside `catch_unwind` (design §22).
    pub fn call_command(
        &mut self,
        name: &'static str,
        run: crate::command::CommandFn,
        flags: CmdFlags,
        arg: PrefixArg,
    ) -> CmdResult {
        if flags.contains(CmdFlags::CHANGES)
            && !(self.current == self.minibuffer && flags.contains(CmdFlags::HANDLES_PROMPT))
        {
            self.barf_if_read_only()?;
        }
        if flags.contains(CmdFlags::SHIFT_SELECT) {
            self.handle_shift_selection();
        }
        let result = catch_unwind(AssertUnwindSafe(|| run(self, arg)));
        #[cfg(debug_assertions)]
        crate::testing::CommandTrace::record(name, matches!(&result, Ok(Ok(()))));
        match result {
            Ok(r) => r,
            Err(panic) => {
                let msg = panic_message(&panic);
                crate::files::record_crash(self, name, &msg);
                Err(CmdError::User(format!("noel bug in {name}: {msg}")))
            }
        }
    }

    /// Emacs's `handle-shift-selection`.
    fn handle_shift_selection(&mut self) {
        if self.get::<s::ShiftSelectMode>() && self.shift_translated {
            let b = self.cur();
            if !(b.mark_active && b.shift_selection) {
                let pt = self.point();
                self.push_mark(pt, false, true);
                self.cur_mut().shift_selection = true;
            }
        } else if self.cur().shift_selection {
            self.deactivate_mark_now();
        }
    }

    /// `C-n`/`C-p` keep their goal column only across consecutive vertical
    /// motion.
    fn goal_column_reset_unless_vertical(&mut self, name: &str) {
        if !matches!(name, "next-line" | "previous-line") {
            self.goal_column = None;
        }
    }

    fn post_command(&mut self, flags: CmdFlags, completed: bool) {
        // Buffers changed by this command.
        let changed: Vec<BufferId> = self
            .tick_snapshot
            .iter()
            .filter(|(id, t)| self.buffers.get(*id).is_some_and(|b| b.text.tick() != *t))
            .map(|(id, _)| *id)
            .collect();
        for b in &changed {
            if !self.undoably_changed.contains(b) {
                self.undoably_changed.push(*b);
            }
        }
        if let Some((id, pt)) = self.point_before_command
            && id == self.current
            && let Some(name) = self.this_command
            && let Some(b) = self.buffers.get_mut(id)
            && b.mode.lang() == Some(noel_syntax::Lang::Sql)
        {
            crate::commands::sql::after_command(b, name, pt, changed.contains(&id), completed);
        }
        // `deactivate-mark` is local to each buffer: typing in the
        // minibuffer leaves the region of the buffer it reads for alone.
        let modified_any = changed
            .iter()
            .any(|&b| b != self.messages && (b != self.minibuffer || b == self.current));
        // A command that ends in an error doesn't come to deactivating
        // the mark, whatever it changed before.
        if completed && self.buffers.contains_key(self.current) {
            let deactivate =
                self.deactivate_mark || (modified_any && !flags.contains(CmdFlags::KEEP_REGION));
            if deactivate && self.cur().mark_active && self.get::<s::TransientMarkMode>() {
                self.deactivate_mark_now();
            }
        }
        self.last_command = self.this_command;
        // Markdown checks its table keymap after each command.
        // A malformed row can report a parser error even after a
        // motion that does not itself operate on a table.
        if self.buffers.contains_key(self.current)
            && self.cur().mode.lang() == Some(noel_syntax::Lang::Markdown)
        {
            self.cur_mut().markdown_in_table = crate::commands::mdtable::in_table(self);
        }
        // A failed command can leave point inside a fold. The next
        // command starts there, even when the text is still hidden.
        if completed && self.buffers.contains_key(self.current) {
            let before = self
                .point_before_command
                .filter(|(b, _)| *b == self.current)
                .map(|(_, p)| p);
            let pt = self.point();
            crate::commands::outline::adjust_point(self, before);
            if self.point() != pt {
                self.point_before_adjustment = Some((self.current, pt));
            }
        }
        if changed.contains(&self.minibuffer) {
            self.deselect_completion_if_typed();
        }
        crate::compile::nav::follow(self);
        crate::lsp::post_command(self);
        if self.get::<s::ShowParenMode>() {
            self.paren_due = Some(Instant::now() + super::SHOW_PAREN_DELAY);
            self.paren_shown = false;
        }
        // Keep point out of a minibuffer prompt and inside the buffer.
        self.needs_redisplay = true;
        // Trim undo lists.
        let limit = self.get::<s::UndoLimit>() as usize;
        let strong = self.get::<s::UndoStrongLimit>() as usize;
        for b in changed {
            if let Some(buf) = self.buffers.get_mut(b) {
                buf.text.truncate_undo(limit, strong);
            }
        }
        let interval = self.get::<s::AutoSaveInterval>();
        if interval > 0 && self.clock.input_events_since_auto_save >= interval as u64 {
            crate::files::do_auto_save(self, false);
        }
    }

    // ----------------------------------------------------------------
    // Undo boundaries and amalgamation (design §8.4).

    /// Emacs's `undo-auto--add-boundary`, run before each command.
    fn add_undo_boundaries(&mut self) {
        let amalgamate = std::mem::take(&mut self.this_command_amalgamating);
        if !amalgamate && !self.undoably_changed.contains(&self.current) {
            self.undoably_changed.push(self.current);
        }
        let changed = std::mem::take(&mut self.undoably_changed);
        for &b in &changed {
            let Some(buf) = self.buffers.get_mut(b) else {
                continue;
            };
            if buf.text.undo_needs_boundary() {
                let last = match &self.boundary_cause {
                    BoundaryCause::Amalgamate(n, _) => Some(*n),
                    _ => None,
                };
                buf.text.undo_boundary();
                self.boundary_cause = if amalgamate {
                    BoundaryCause::Amalgamate(last.map_or(0, |n| n + 1), changed.clone())
                } else {
                    BoundaryCause::Command
                };
            }
        }
    }

    /// Emacs's `undo-auto-amalgamate`, called at the start of
    /// `self-insert-command`, `delete-char` and `delete-backward-char`.
    pub fn undo_auto_amalgamate(&mut self) {
        self.this_command_amalgamating = true;
        if let BoundaryCause::Amalgamate(n, bufs) = &self.boundary_cause {
            let limit = self.get::<s::AmalgamatingUndoLimit>();
            if *n < limit && self.this_command.is_some() && self.this_command == self.last_command {
                for &b in bufs.clone().iter() {
                    if let Some(buf) = self.buffers.get_mut(b) {
                        buf.text.undo_remove_head_boundary();
                    }
                }
            } else {
                self.boundary_cause = BoundaryCause::Zero;
            }
        }
    }

    /// Undoes the effect of `undo_auto_amalgamate` for this command.
    pub fn cancel_amalgamation(&mut self) {
        self.this_command_amalgamating = false;
    }

    /// Adds an explicit undo boundary (`undo-boundary`).
    pub fn undo_boundary(&mut self) {
        self.cur_mut().text.undo_boundary();
        self.boundary_cause = BoundaryCause::Command;
    }

    // ----------------------------------------------------------------
    // Redisplay.

    /// The current buffer's structure (design §15.6): its text, and its
    /// syntax tree brought up to date, if it has one.
    pub fn structure(&mut self) -> noel_syntax::Structure<'_> {
        self.update_syntax();
        self.cur().structure()
    }

    /// Character scans consult MHTML's syntax properties, which
    /// can outlive a change to the block's closing tag.
    pub(crate) fn scan_page_syntax(&mut self) {
        if self.cur().mode.lang() == Some(noel_syntax::Lang::Mhtml) {
            self.update_syntax();
            let pos = self.point();
            if let Some(state) = &mut self.cur_mut().syntax {
                state.note_page_scan(pos);
            }
        }
    }

    /// The language whose commands work at `pos` in the current buffer
    /// ([`Buffer::lang_at`]), its syntax brought up to date first.
    ///
    /// [`Buffer::lang_at`]: crate::buffer::Buffer::lang_at
    pub fn lang_at(&mut self, pos: usize) -> Option<noel_syntax::Lang> {
        self.update_syntax();
        self.cur().lang_at(pos)
    }

    /// Give syntax-sensitive commands the foreground parse budget
    /// before falling back to a worker (design §15.3).
    pub fn update_syntax(&mut self) {
        self.update_syntax_with(noel_syntax::SyntaxState::update_for_command);
    }

    fn update_syntax_with(&mut self, update: fn(&mut noel_syntax::SyntaxState, &noel_text::Text)) {
        let max = self.get::<s::SyntaxMaxFileSize>().max(0) as usize;
        let long = self.get::<s::LongLineThreshold>().max(0) as usize;
        let waker = self.frontend.waker();
        for (id, b) in self.buffers.iter_mut() {
            let lang = b.mode.lang();
            if b.syntax_lang != lang {
                b.syntax_lang = lang;
                b.local.python_indent_offset = None;
                b.syntax = lang
                    .filter(|_| noel_syntax::should_parse(&b.text, max, long))
                    .map(|l| {
                        let mut st = noel_syntax::SyntaxState::new(l);
                        if let Some(w) = &waker {
                            st.set_notifier(w.clone());
                        }
                        st
                    });
            }
            if let Some(st) = &mut b.syntax {
                let first = st.tree().is_none();
                st.set_visible(id == self.current || self.windows.values().any(|w| w.buffer == id));
                update(st, &b.text);
                if first && st.tree().is_some() {
                    guess_python_offset(b, &self.settings);
                }
            }
        }
    }

    /// Takes in the background parses that finished.
    fn poll_syntax(&mut self) {
        for (_, b) in self.buffers.iter_mut() {
            if let Some(st) = &mut b.syntax {
                let first = st.tree().is_none();
                if st.poll(&b.text) {
                    if first {
                        guess_python_offset(b, &self.settings);
                    }
                    self.needs_redisplay = true;
                }
            }
        }
    }

    /// Draws the frame if anything changed.
    pub fn redisplay(&mut self) {
        self.update_syntax_with(noel_syntax::SyntaxState::update_for_display);
        self.draw_frame();
    }

    /// The server may change these lines again. Use the edited trees
    /// for this frame and parse on the regular post-command redisplay.
    pub(crate) fn redisplay_while_formatting(&mut self) {
        self.update_syntax_with(noel_syntax::SyntaxState::apply_edits);
        self.draw_frame();
    }

    fn draw_frame(&mut self) {
        // Override queries that failed to compile when first used.
        let errors = noel_syntax::take_query_errors();
        if !errors.is_empty() {
            crate::config::show_warnings(self, &errors);
        }
        let grid = match catch_unwind(AssertUnwindSafe(|| crate::display::render(self))) {
            Ok(g) => {
                self.redisplay_panics = 0;
                g
            }
            Err(panic) => {
                let msg = panic_message(&panic);
                crate::files::record_crash(self, "redisplay", &msg);
                self.redisplay_panics += 1;
                if self.redisplay_panics >= 2 {
                    crate::files::emergency_auto_save(self);
                    self.exiting = Some(70);
                }
                return;
            }
        };
        let full = std::mem::take(&mut self.full_redraw);
        self.frontend.draw(&grid, full);
        self.last_grid = Some(grid);
        self.needs_redisplay = false;
    }

    /// How many markers in buffer `b` nothing owns (design §8.3). Every
    /// marker belongs to the buffer (point, the mark, the mark ring), to a
    /// window showing it, or to a window's record of buffers it showed.
    pub fn leaked_markers(&self, b: BufferId) -> usize {
        let buf = self.buf(b);
        let mut owned = std::collections::HashSet::new();
        owned.insert(buf.text.point_marker());
        owned.extend(buf.mark);
        owned.extend(
            self.global_mark_ring
                .iter()
                .filter(|(id, _)| *id == b)
                .map(|&(_, m)| m),
        );
        owned.extend(buf.mark_ring.iter().copied());
        if let Some(index) = &buf.imenu {
            owned.extend(index.markers());
        }
        owned.extend(buf.hi_lock.markers());
        owned.extend(buf.folds.iter().flat_map(|f| [f.start, f.end]));
        owned.extend(crate::lsp::xref::markers(self, b));
        owned.extend(crate::commands::register::markers(self, b));
        if let Some(dabbrev) = &self.dabbrev {
            owned.extend(dabbrev.markers(b));
        }
        for results in self.buffers.values().filter_map(|buf| buf.occur.as_ref()) {
            owned.extend(results.markers(b));
        }
        owned.extend(
            self.held_markers
                .iter()
                .filter(|(hb, _)| *hb == b)
                .map(|&(_, m)| m),
        );
        for snap in &self.window_snapshots {
            owned.extend(snap.markers_in(b));
        }
        for w in self.windows.values() {
            if w.buffer == b {
                owned.extend([w.start, w.point]);
            }
            for p in w.prev_buffers.iter().filter(|p| p.buffer == b) {
                owned.extend([p.start, p.point]);
            }
        }
        buf.text.marker_count().saturating_sub(owned.len())
    }

    /// Panics if buffer `b` has leaked markers (debug builds only).
    pub fn check_markers(&self, b: BufferId) {
        if cfg!(debug_assertions) {
            let n = self.leaked_markers(b);
            assert!(n == 0, "{n} leaked markers in {}", self.buf(b).name);
        }
    }

    /// Asks every loop to unwind and the editor to exit (`kill-emacs`).
    pub fn kill_emacs(&mut self, code: i32) {
        self.exiting = Some(code);
    }

    /// Abbreviates a file name with `~` for display.
    pub fn abbreviate(&self, path: &Path) -> String {
        crate::files::abbreviate_file_name(self, path)
    }
}
