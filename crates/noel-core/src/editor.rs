//! The editor and its command loop (design §9.1, §11).

use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use noel_text::{Insertion, TextError};
use slotmap::SlotMap;

use crate::buffer::{Buffer, BufferId, BufferKind, Mode};
use crate::command::{CmdError, CmdFlags, CmdResult, CommandId, Commands, PrefixArg};
use crate::echo::Echo;
use crate::face::Faces;
use crate::frontend::{Event, Frontend, Poll, Signal};
use crate::key::{Key, KeyCode, KeySeq, Mods, describe_keys};
use crate::keymap::{KeymapId, Keymaps, Lookup};
use crate::killring::KillRing;
use crate::minibuffer::{Histories, MiniState};
use crate::settings::{FromValue, Setting, SettingId, Settings, Source, Value, s};
use crate::window::{MinSize, Window, WindowId, WindowTree};

/// Where noel keeps state and finds its config.
#[derive(Clone, Debug, Default)]
pub struct Paths {
    /// `$XDG_STATE_HOME/noel`: auto-save files, crash log, trust store.
    pub state_dir: Option<PathBuf>,
    /// `$XDG_CONFIG_HOME/noel/config.toml`.
    pub config_file: Option<PathBuf>,
    /// The user's home directory, for abbreviating file names as `~`.
    pub home: Option<PathBuf>,
}

/// Startup options.
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub paths: Paths,
    /// The directory noel was started in.
    pub cwd: PathBuf,
    /// Skip the user config (`-q`/`-Q`).
    pub no_config: bool,
    /// Put every file in text mode, as the oracle harnesses make Emacs do.
    pub text_mode_only: bool,
    /// The number of processors defaults such as `compile-command`'s are
    /// computed for; `None` asks the system. Tests use the oracle
    /// harnesses' 4.
    pub processors: Option<usize>,
    /// Answer `pos-visible-in-window-p` as `emacs --batch` does, whose
    /// windows are never displayed: nothing is visible. The batch oracle
    /// test sets it.
    pub batch_display: bool,
}

/// How a nested command loop ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopExit {
    /// `exit-minibuffer`, `exit-recursive-edit`.
    Exit,
    /// `abort-recursive-edit` (`C-g` in the minibuffer).
    Abort,
}

/// Why `read_key` returned without a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadEnd {
    /// The deadline passed.
    Timeout,
    /// No more input: the terminal closed or the test input ran out.
    Closed,
    /// A keyboard macro being executed ran out of keys.
    MacroEnd,
}

/// One unit of input read by the command loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Key(Key),
    Paste(String),
}

/// Emacs's `undo-auto--last-boundary-cause`.
#[derive(Clone, Debug, PartialEq, Eq)]
enum BoundaryCause {
    Command,
    /// An amalgamating command ran: the count of consecutive ones, and the
    /// buffers it changed.
    Amalgamate(i64, Vec<BufferId>),
    /// Emacs's `0`: the amalgamation limit was reached.
    Zero,
}

/// Keyboard macro state (design §11.8).
#[derive(Clone, Debug, Default)]
pub struct MacroState {
    /// Keys recorded so far, while defining.
    pub recording: Option<Vec<Input>>,
    /// The last macro defined.
    pub last: Option<Vec<Input>>,
    /// Keys still to be fed while executing a macro.
    pub executing: VecDeque<Input>,
    /// Nesting depth of macro execution.
    pub depth: u32,
    /// The macro counter (`kmacro-counter`).
    pub counter: i64,
    /// What the counter was before it last changed (`kmacro-last-counter`).
    pub last_counter: i64,
    /// The counter at the start of this iteration of the macro
    /// (`kmacro-counter-value-start`).
    pub counter_start: i64,
    /// A value set for the counter with no macro defined or run, which the
    /// next macro or counter insertion takes (`kmacro-initial-counter-value`).
    pub initial_counter: Option<i64>,
    /// Macros named with `C-x C-k n`, with the counter each was named
    /// with, which each run starts from.
    pub named: std::collections::HashMap<&'static str, (Vec<Input>, i64)>,
    /// An error stopped the macro being executed.
    pub failed: bool,
    /// Iterations of the executing macro completed so far.
    pub iterations: i64,
    /// The bell, rather than an error, stopped the macro being executed.
    pub bell: bool,
}

/// An entry of `recent-keys`: a key typed, or a command the command loop
/// ran.
#[derive(Clone, Debug)]
pub enum Lossage {
    Key(Key),
    Command(&'static str),
}

/// How many keys and commands `recent-keys` keeps (`lossage-size`).
const LOSSAGE_SIZE: usize = 300;

/// What `cycle-spacing` remembers between calls.
#[derive(Clone, Debug)]
pub struct CycleSpacing {
    pub orig_pos: usize,
    pub whitespace: String,
    pub n: PrefixArg,
    pub step: usize,
}

/// Timer-driven state.
#[derive(Clone, Debug)]
pub struct Clock {
    /// Text of the mode line's time field, refreshed every 60 s.
    pub time_string: String,
    pub next_time_update: Instant,
    pub last_input: Instant,
    pub input_events_since_auto_save: u64,
    /// When `global-auto-revert-mode` next looks at the files.
    pub next_auto_revert: Instant,
}

pub struct Editor {
    pub buffers: SlotMap<BufferId, Buffer>,
    /// Buffers in `buffer-list` order, most recently selected first.
    pub buffer_list: Vec<BufferId>,
    pub windows: SlotMap<WindowId, Window>,
    pub tree: WindowTree,
    pub selected: WindowId,
    /// The minibuffer window at the bottom of the frame.
    pub mini_window: WindowId,
    /// Height of the minibuffer window.
    pub mini_height: u16,
    /// The minibuffer's buffer (` *Minibuf-1*`).
    pub minibuffer: BufferId,
    pub messages: BufferId,
    /// The active minibuffer read, if any.
    pub mini: Option<MiniState>,
    /// The current buffer: the selected window's buffer at the start of
    /// each command, changed temporarily by `with_buffer`.
    pub current: BufferId,
    pub echo: Echo,
    pub kill_ring: KillRing,
    pub commands: Commands,
    pub keymaps: Keymaps,
    pub global_map: KeymapId,
    pub settings: Settings,
    pub faces: Faces,
    pub histories: Histories,
    pub kmacro: MacroState,
    pub frontend: Box<dyn Frontend>,
    pub options: Options,
    pub clock: Clock,

    // Command loop state.
    pub last_command: Option<&'static str>,
    /// The current buffer and its point when the command started, which
    /// says which way a command moved point out of hidden text.
    pub point_before_command: Option<(BufferId, usize)>,
    pub this_command: Option<&'static str>,
    /// The argument for the command now running (`current-prefix-arg`).
    pub current_prefix_arg: PrefixArg,
    /// The argument a prefix command left for the next command.
    pub prefix_arg: Option<PrefixArg>,
    /// The keys that invoked the current command, including prefix
    /// argument keys (`this-command-keys`).
    pub this_command_keys: KeySeq,
    /// Keys of prefix-argument commands waiting for the next command.
    pub prefix_keys: KeySeq,
    /// The last key of the current command (`last-command-event`).
    pub last_input: Option<Input>,
    /// Input pushed back to be read again (`unread-command-events`).
    pub unread: VecDeque<Input>,
    /// Commands that ask before they run (their `disabled` property), as
    /// long as `disabled-command-function` isn't nil.
    pub disabled_commands: std::collections::HashSet<&'static str>,
    /// The current command's keys were found by removing Shift.
    pub shift_translated: bool,
    /// Deactivate the mark after this command (`deactivate-mark`).
    pub deactivate_mark: bool,
    /// A keymap active for the next key sequence only
    /// (`set-transient-map`).
    pub transient_map: Option<KeymapId>,
    /// A keymap above all the others while a mode needs it
    /// (`overriding-terminal-local-map`): `isearch-mode-map`.
    pub overriding_map: Option<KeymapId>,
    /// The search in progress (design §16).
    pub isearch: Option<crate::isearch::Isearch>,
    /// Asynchronous subprocesses (design §18).
    pub procs: crate::process::ProcessTable,
    /// Language servers (design §27).
    pub lsp: crate::lsp::Servers,
    /// The compilation buffer `next-error` used last
    /// (`next-error-last-buffer`).
    pub next_error_last_buffer: Option<BufferId>,
    /// The source line `next-error` is highlighting.
    pub next_error_highlight: Option<crate::compile::Highlight>,
    /// Project configs read so far, by path (design §20).
    pub projects: HashMap<PathBuf, crate::project::Project>,
    /// The roots of the projects `C-x p f` has used this session, most
    /// recent first (Emacs's `project--list`, which noel doesn't save).
    pub known_projects: Vec<PathBuf>,
    /// `shell-command-saved-pos`: where point goes in a shell command's
    /// output buffer when the command is done, newest first.
    pub shell_command_saved_pos: Vec<(BufferId, usize)>,
    /// `help-form`: the text `C-h` shows while a question is asked.
    pub help_form: Option<String>,
    /// The `read-multiple-choice` question being asked, if any.
    pub rmc: Option<crate::minibuffer::MultipleChoice>,
    /// The last search's case folding (`isearch-last-case-fold-search`).
    pub last_isearch_case_fold: Option<crate::isearch::Fold>,
    /// When `show-paren-mode` next highlights brackets: after
    /// `show-paren-delay` (0.125 s) of idleness following a command.
    pub paren_due: Option<Instant>,
    /// The brackets have been shown since `paren_due` passed.
    pub paren_shown: bool,
    /// What `query-replace` is highlighting while it asks.
    pub replace_highlight: Option<crate::replace::ReplaceHighlight>,
    /// `query-replace-defaults`: FROM and TO pairs, newest first, each
    /// with the word or symbol search FROM came from, which Emacs keeps
    /// as its `isearch-regexp-function` property.
    pub query_replace_defaults: Vec<(String, String, Option<crate::isearch::RegexpFunction>)>,
    /// What each search ring entry remembers of its search, which Emacs
    /// keeps as the string's properties (`isearch-string-propertize`).
    pub search_props: HashMap<(crate::minibuffer::HistKind, String), crate::isearch::SearchProps>,
    /// The word or symbol search each string `M-%` in isearch put in the
    /// query-replace history came from, kept as its properties in Emacs.
    pub query_replace_props: HashMap<String, crate::isearch::RegexpFunction>,
    /// Where the last minibuffer input's first character came from.
    pub last_input_origin: Option<crate::minibuffer::InputOrigin>,
    /// The windows saved while a command asks questions.
    pub window_snapshots: Vec<crate::commands::windows::WindowSnapshot>,
    /// The multi-file operation `M-x fileloop-continue` goes on with.
    pub fileloop: Option<crate::commands::fileloop::FileLoop>,
    /// The last keys typed and the commands run, for `C-h l`
    /// (`recent-keys`).
    pub lossage: VecDeque<Lossage>,
    /// The commands that read their arguments in the minibuffer, newest
    /// first, as `command-history` has them (without the arguments).
    pub command_history: Vec<&'static str>,
    /// Whether the running command is in `command_history` already.
    command_recorded: bool,
    /// The running command, to be recorded when it ends, as its arguments
    /// took input.
    command_to_record: Option<&'static str>,
    /// Markers a running command holds in a buffer, which killing the
    /// buffer meanwhile doesn't count as leaked.
    pub held_markers: Vec<(BufferId, noel_text::MarkerId)>,
    /// The faces highlighting commands choose from
    /// (`hi-lock-face-defaults`), to which a face chosen is added.
    pub hi_lock_faces: Vec<&'static str>,
    /// The transient map that was active when the current command's keys
    /// were read.
    pub used_transient_map: Option<KeymapId>,
    /// Set by `exit-minibuffer` and friends to end a nested loop.
    pub loop_exit: Option<LoopExit>,
    /// Nesting depth of command loops (0 at top level).
    pub depth: u32,
    /// The editor is exiting (`kill-emacs`); every loop unwinds.
    pub exiting: Option<i32>,
    /// No more input will arrive.
    pub input_closed: bool,
    /// Called once, the first time input runs out, before anything
    /// unwinds (the oracle harness captures state here).
    #[allow(clippy::type_complexity)]
    pub on_input_closed: Option<Box<dyn FnMut(&mut Editor)>>,
    /// `C-g`s already handled by `check_quit`, whose keys should be dropped.
    pub quits_handled: u32,
    /// Repaint the whole terminal at the next redisplay.
    pub full_redraw: bool,
    /// Redisplay at the next opportunity.
    pub needs_redisplay: bool,
    /// Text pasted by the last paste event, for `xterm-paste`.
    pub paste: Option<String>,
    /// Goal column for vertical motion (`temporary-goal-column`).
    pub goal_column: Option<usize>,
    /// Cycle position for `recenter-top-bottom` and
    /// `move-to-window-line-top-bottom`.
    pub recenter_cycle: usize,
    /// Buffer ticks before the current command, to find changed buffers.
    tick_snapshot: Vec<(BufferId, u64)>,
    boundary_cause: BoundaryCause,
    this_command_amalgamating: bool,
    /// Buffers changed since the last undo boundary.
    undoably_changed: Vec<BufferId>,
    /// The last frame drawn, for tests.
    pub last_grid: Option<crate::grid::Grid>,
    /// Consecutive redisplay panics.
    pub redisplay_panics: u32,
    /// Redisplays left to panic on purpose (`debug-panic`).
    #[cfg(debug_assertions)]
    pub debug_redisplay_panics: u32,
    /// Warnings collected for `*Warnings*` (config errors and the like).
    pub warnings: Vec<String>,
    /// Use time counter for windows.
    pub window_use_counter: u64,
    /// The command repeated by `C-x z`.
    pub last_repeatable: Option<(CommandId, PrefixArg, Option<Input>)>,
    /// Per-command scratch data that commands keep between invocations,
    /// such as the yank range for `yank-pop`.
    pub yank_range: Option<(BufferId, usize, usize)>,
    /// Arbitrary small state for interactive cycles keyed by command name.
    pub cmd_state: HashMap<&'static str, i64>,
    pub cycle_spacing: Option<CycleSpacing>,
    /// What `dabbrev-expand` found so far, for typing it again.
    pub dabbrev: Option<crate::commands::dabbrev::Dabbrev>,
}

impl Editor {
    pub fn new(frontend: Box<dyn Frontend>, options: Options) -> Editor {
        let (cols, rows) = frontend.size();
        let procs = crate::process::ProcessTable::new(frontend.waker());
        let lsp = crate::lsp::Servers::new(frontend.waker());
        let cwd = options.cwd.clone();
        let mut buffers: SlotMap<BufferId, Buffer> = SlotMap::with_key();
        let mut scratch = Buffer::new("*scratch*", BufferKind::Scratch, Mode::Text, cwd.clone());
        scratch.text.set_modified(false);
        let scratch = buffers.insert(scratch);
        let mut mb = Buffer::new(
            " *Minibuf-1*",
            BufferKind::Minibuffer,
            Mode::Minibuffer,
            cwd.clone(),
        );
        mb.text.set_undo_enabled(true);
        let minibuffer = buffers.insert(mb);
        let mut msgs = Buffer::new(
            "*Messages*",
            BufferKind::Messages,
            Mode::Messages,
            cwd.clone(),
        );
        msgs.text.set_read_only(true);
        msgs.text.set_modified(true);
        let messages = buffers.insert(msgs);

        let mut windows: SlotMap<WindowId, Window> = SlotMap::with_key();
        let main = windows.insert(new_window(&mut buffers[scratch], scratch));
        let mini_window = windows.insert(new_window(&mut buffers[minibuffer], minibuffer));
        let tree = WindowTree::new(main, cols, rows.saturating_sub(1).max(1));

        let mut ed = Editor {
            buffers,
            buffer_list: vec![scratch, messages],
            windows,
            tree,
            selected: main,
            mini_window,
            mini_height: 1,
            minibuffer,
            messages,
            mini: None,
            current: scratch,
            echo: Echo::default(),
            kill_ring: KillRing::default(),
            commands: Commands::default(),
            keymaps: Keymaps::default(),
            global_map: KeymapId(0),
            settings: Settings::new(options.processors.unwrap_or_else(num_processors)),
            faces: Faces::default(),
            histories: Histories::default(),
            kmacro: MacroState::default(),
            frontend,
            options,
            clock: Clock {
                time_string: String::new(),
                next_time_update: Instant::now(),
                last_input: Instant::now(),
                input_events_since_auto_save: 0,
                next_auto_revert: Instant::now(),
            },
            last_command: None,
            point_before_command: None,
            rmc: None,
            this_command: None,
            current_prefix_arg: PrefixArg::None,
            prefix_arg: None,
            this_command_keys: KeySeq::new(),
            prefix_keys: KeySeq::new(),
            last_input: None,
            unread: VecDeque::new(),
            disabled_commands: crate::commands::novice::DISABLED.iter().copied().collect(),
            shift_translated: false,
            deactivate_mark: false,
            transient_map: None,
            overriding_map: None,
            isearch: None,
            procs,
            lsp,
            next_error_last_buffer: None,
            next_error_highlight: None,
            projects: HashMap::new(),
            known_projects: Vec::new(),
            shell_command_saved_pos: Vec::new(),
            help_form: None,
            last_isearch_case_fold: None,
            replace_highlight: None,
            paren_due: None,
            paren_shown: false,
            query_replace_defaults: Vec::new(),
            search_props: HashMap::new(),
            query_replace_props: HashMap::new(),
            last_input_origin: None,
            window_snapshots: Vec::new(),
            fileloop: None,
            lossage: VecDeque::new(),
            hi_lock_faces: crate::commands::hilock::FACE_DEFAULTS.to_vec(),
            command_history: Vec::new(),
            held_markers: Vec::new(),
            command_recorded: false,
            command_to_record: None,
            used_transient_map: None,
            loop_exit: None,
            depth: 0,
            exiting: None,
            input_closed: false,
            on_input_closed: None,
            quits_handled: 0,
            full_redraw: true,
            needs_redisplay: true,
            paste: None,
            goal_column: None,
            recenter_cycle: 0,
            tick_snapshot: Vec::new(),
            boundary_cause: BoundaryCause::Command,
            this_command_amalgamating: false,
            undoably_changed: Vec::new(),
            last_grid: None,
            redisplay_panics: 0,
            #[cfg(debug_assertions)]
            debug_redisplay_panics: 0,
            warnings: Vec::new(),
            window_use_counter: 0,
            last_repeatable: None,
            yank_range: None,
            cmd_state: HashMap::new(),
            cycle_spacing: None,
            dabbrev: None,
        };
        crate::commands::register_all(&mut ed.commands);
        ed.global_map = crate::keymaps::build(&mut ed.keymaps, &ed.commands);
        let caps = ed.frontend.caps();
        ed.faces = Faces::new(&caps, None);
        ed.update_clock();
        ed
    }

    // ----------------------------------------------------------------
    // Buffers.

    pub fn buf(&self, id: BufferId) -> &Buffer {
        &self.buffers[id]
    }

    pub fn buf_mut(&mut self, id: BufferId) -> &mut Buffer {
        &mut self.buffers[id]
    }

    /// The current buffer.
    pub fn cur(&self) -> &Buffer {
        &self.buffers[self.current]
    }

    pub fn cur_mut(&mut self) -> &mut Buffer {
        &mut self.buffers[self.current]
    }

    /// The log of echo-area messages (`messages-buffer`): the buffer named
    /// `*Messages*`. One killed or renamed is made again, or a buffer since
    /// given the name is used as it is.
    pub fn messages_buffer(&mut self) -> BufferId {
        if self
            .buffers
            .get(self.messages)
            .is_none_or(|b| b.name != "*Messages*")
        {
            self.messages = match self.find_buffer("*Messages*") {
                Some(b) => b,
                None => {
                    let b =
                        self.get_buffer_create("*Messages*", BufferKind::Messages, Mode::Messages);
                    self.buf_mut(b).text.set_read_only(true);
                    b
                }
            };
        }
        self.messages
    }

    pub fn find_buffer(&self, name: &str) -> Option<BufferId> {
        self.buffer_list
            .iter()
            .copied()
            .find(|&b| self.buffers[b].name == name)
    }

    /// A name not used by any buffer: `name`, else `name<2>`, `name<3>` ...
    pub fn generate_new_buffer_name(&self, name: &str) -> String {
        if self.find_buffer(name).is_none() && name != self.buffers[self.minibuffer].name {
            return name.to_string();
        }
        (2..)
            .map(|n| format!("{name}<{n}>"))
            .find(|n| self.find_buffer(n).is_none())
            .unwrap()
    }

    /// Creates a buffer, appended to the end of the buffer list.
    pub fn create_buffer(&mut self, name: &str, kind: BufferKind, mode: Mode) -> BufferId {
        let name = self.generate_new_buffer_name(name);
        let dir = self.cur().default_directory.clone();
        let mut b = Buffer::new(name, kind, mode, dir);
        if mode.is_special() {
            b.text.set_read_only(true);
        }
        let id = self.buffers.insert(b);
        self.buffer_list.push(id);
        id
    }

    /// The buffer called `name`, creating it if needed (`get-buffer-create`).
    pub fn get_buffer_create(&mut self, name: &str, kind: BufferKind, mode: Mode) -> BufferId {
        match self.find_buffer(name) {
            Some(b) => b,
            None => self.create_buffer(name, kind, mode),
        }
    }

    /// Moves a buffer to the front of the buffer list (`bury-buffer` is
    /// the opposite).
    pub fn record_buffer(&mut self, b: BufferId) {
        if b == self.minibuffer {
            return;
        }
        self.buffer_list.retain(|&x| x != b);
        self.buffer_list.insert(0, b);
    }

    pub fn bury_buffer(&mut self, b: BufferId) {
        self.buffer_list.retain(|&x| x != b);
        self.buffer_list.push(b);
    }

    /// Runs `f` with `b` as the current buffer (`with-current-buffer`).
    pub fn with_buffer<R>(&mut self, b: BufferId, f: impl FnOnce(&mut Editor) -> R) -> R {
        let old = self.current;
        self.current = b;
        let r = f(self);
        if self.buffers.contains_key(old) {
            self.current = old;
        }
        r
    }

    // ----------------------------------------------------------------
    // Windows.

    pub fn win(&self, w: WindowId) -> &Window {
        &self.windows[w]
    }

    pub fn win_mut(&mut self, w: WindowId) -> &mut Window {
        &mut self.windows[w]
    }

    pub fn selected_window(&self) -> &Window {
        &self.windows[self.selected]
    }

    /// Whether the minibuffer window is selected.
    pub fn in_minibuffer(&self) -> bool {
        self.selected == self.mini_window
    }

    /// Point of window `w`: the buffer's point for the selected window,
    /// else the window's own point marker.
    pub fn window_point(&self, w: WindowId) -> usize {
        let win = &self.windows[w];
        let b = &self.buffers[win.buffer];
        if w == self.selected {
            b.point()
        } else {
            b.text.marker(win.point).unwrap_or(0)
        }
    }

    pub fn set_window_point(&mut self, w: WindowId, pos: usize) {
        let (buf, marker) = (self.windows[w].buffer, self.windows[w].point);
        if w == self.selected {
            self.buffers[buf].text.set_point(pos);
        } else {
            self.buffers[buf].text.set_marker(marker, pos);
        }
    }

    pub fn window_start(&self, w: WindowId) -> usize {
        let win = &self.windows[w];
        self.buffers[win.buffer].text.marker(win.start).unwrap_or(0)
    }

    pub fn set_window_start(&mut self, w: WindowId, pos: usize) {
        let (buf, marker) = (self.windows[w].buffer, self.windows[w].start);
        self.buffers[buf].text.set_marker(marker, pos);
    }

    /// Selects window `w`: saves the old window's point and takes `w`'s
    /// point as its buffer's point (`select-window`).
    pub fn select_window(&mut self, w: WindowId) {
        self.select_window_maybe_record(w, true);
    }

    /// `select-window` with NORECORD, as `save-selected-window` restores
    /// a selection: the buffer list and the windows' use times stay.
    pub fn select_window_norecord(&mut self, w: WindowId) {
        self.select_window_maybe_record(w, false);
    }

    fn select_window_maybe_record(&mut self, w: WindowId, record: bool) {
        if w == self.selected {
            self.current = self.windows[w].buffer;
            return;
        }
        let old = self.selected;
        if self.windows.contains_key(old) {
            let (ob, om) = (self.windows[old].buffer, self.windows[old].point);
            let p = self.buffers[ob].point();
            self.buffers[ob].text.set_marker(om, p);
        }
        self.selected = w;
        let (nb, nm) = (self.windows[w].buffer, self.windows[w].point);
        let p = self.buffers[nb].text.marker_pos(nm);
        self.buffers[nb].text.set_point(p);
        self.current = nb;
        if !record {
            return;
        }
        self.window_use_counter += 1;
        self.windows[w].use_time = self.window_use_counter;
        if w != self.mini_window {
            self.record_buffer(nb);
        }
    }

    /// Shows buffer `b` in window `w` (`set-window-buffer`). The window's
    /// point and start come from the buffer, or from when `w` last showed
    /// it.
    pub fn set_window_buffer(&mut self, w: WindowId, b: BufferId) {
        let old_buf = self.windows[w].buffer;
        if old_buf == b {
            return;
        }
        // Remember the old buffer's position in this window.
        let old_point = self.window_point(w);
        let (old_start_m, old_point_m) = (self.windows[w].start, self.windows[w].point);
        if w == self.selected {
            self.buffers[old_buf]
                .text
                .set_marker(old_point_m, old_point);
        }
        let win = &mut self.windows[w];
        win.prev_buffers.retain(|p| p.buffer != old_buf);
        win.prev_buffers.push(crate::window::PrevBuffer {
            buffer: old_buf,
            start: old_start_m,
            point: old_point_m,
        });
        // Reuse markers from a previous display of `b`, if any.
        let prev = win.prev_buffers.iter().position(|p| p.buffer == b);
        let (start_m, point_m) = match prev {
            Some(i) => {
                let p = win.prev_buffers.remove(i);
                (p.start, p.point)
            }
            None => {
                let pt = self.buffers[b].point();
                let t = &mut self.buffers[b].text;
                let start = t.add_marker(t.bol(pt), Insertion::StayBefore);
                let point = t.add_marker(pt, Insertion::StayBefore);
                (start, point)
            }
        };
        let win = &mut self.windows[w];
        win.buffer = b;
        win.start = start_m;
        win.point = point_m;
        win.hscroll = 0;
        win.rows.clear();
        win.force_start = false;
        if w == self.selected {
            let p = self.buffers[b].text.marker_pos(point_m);
            self.buffers[b].text.set_point(p);
            self.current = b;
        }
    }

    /// Creates a window object showing `b` (not yet in the tree).
    pub fn make_window(&mut self, b: BufferId) -> WindowId {
        let w = new_window(&mut self.buffers[b], b);
        self.windows.insert(w)
    }

    /// Frees a window that has left the tree.
    pub fn free_window(&mut self, w: WindowId) {
        if let Some(win) = self.windows.remove(w) {
            if let Some(b) = self.buffers.get_mut(win.buffer) {
                b.text.remove_marker(win.start);
                b.text.remove_marker(win.point);
            }
            for p in win.prev_buffers {
                if let Some(b) = self.buffers.get_mut(p.buffer) {
                    b.text.remove_marker(p.start);
                    b.text.remove_marker(p.point);
                }
            }
        }
    }

    /// Windows in the tree showing buffer `b`.
    pub fn windows_showing(&self, b: BufferId) -> Vec<WindowId> {
        self.tree
            .leaves()
            .into_iter()
            .filter(|&w| self.windows[w].buffer == b)
            .collect()
    }

    pub fn min_size(&self) -> MinSize {
        MinSize {
            height: self.get::<s::WindowMinHeight>().clamp(1, 1000) as u16,
            width: self.get::<s::WindowMinWidth>().clamp(2, 1000) as u16,
        }
    }

    /// Resizes the frame to the terminal size.
    pub fn resize_frame(&mut self, cols: u16, rows: u16) {
        let min = self.min_size();
        let h = rows.saturating_sub(self.mini_height).max(1);
        self.tree.set_size(cols.max(1), h, min);
        self.full_redraw = true;
        self.needs_redisplay = true;
    }

    // ----------------------------------------------------------------
    // Settings.

    /// The current buffer's word punctuation (its mode's syntax table).
    pub fn word_punct(&self) -> &'static str {
        self.cur().mode.word_punct()
    }

    /// A setting's value in the current buffer.
    pub fn get<S: Setting>(&self) -> S::T {
        self.get_in::<S>(self.current)
    }

    pub fn get_in<S: Setting>(&self, b: BufferId) -> S::T {
        S::T::from_value(self.setting_value(S::ID, Some(b)))
    }

    pub fn setting_value(&self, id: SettingId, b: Option<BufferId>) -> &Value {
        let buf = b.and_then(|b| self.buffers.get(b));
        let local = buf.map(|b| &b.local);
        let lang = buf.and_then(|b| b.mode.lang()).map(|l| l.info().name);
        let (v, src) = self.settings.lookup(id, local, lang);
        // Text and programming modes set `require-final-newline` locally
        // from `mode-require-final-newline`, over the init file's.
        if id == SettingId::RequireFinalNewline
            && matches!(src, Source::Default | Source::UserConfig)
            && buf.is_some_and(|b| b.mode.requires_final_newline())
        {
            return self.setting_value(SettingId::ModeRequireFinalNewline, None);
        }
        v
    }

    /// Sets a setting the way `M-x set-variable` does: per-buffer settings
    /// in the current buffer, global ones globally.
    pub fn set_setting(&mut self, id: SettingId, v: Value) {
        match id.spec().scope {
            crate::settings::Scope::PerBuffer => {
                self.cur_mut().local.runtime.insert(id, v);
            }
            crate::settings::Scope::Global => {
                self.settings.runtime.insert(id, v);
            }
        }
        self.needs_redisplay = true;
    }

    // ----------------------------------------------------------------
    // Messages and errors.

    /// Shows `msg` in the echo area and logs it to `*Messages*`
    /// (`message`). While the minibuffer is active, the message is shown in
    /// brackets after the input instead.
    pub fn message(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        self.log_message(&msg);
        // While a minibuffer is active, from whichever window, it shows
        // the message after its text (`set-minibuffer-message`).
        if self.mini.is_some() {
            let timeout = self.get::<s::MinibufferMessageTimeout>() as u64;
            self.echo.minibuffer_message = Some((
                format!(" [{msg}]"),
                Some(Instant::now() + Duration::from_secs(timeout)),
            ));
        } else {
            self.echo.message = Some(msg);
        }
        self.echo.posted_during_read = true;
        self.needs_redisplay = true;
    }

    /// Shows a message without logging it (`(let ((message-log-max nil)) ...)`).
    pub fn message_nolog(&mut self, msg: impl Into<String>) {
        self.echo.message = Some(msg.into());
        self.echo.posted_during_read = true;
        self.needs_redisplay = true;
    }

    /// Clears the echo area (`(message nil)`).
    pub fn clear_message(&mut self) {
        self.echo.message = None;
        self.needs_redisplay = true;
    }

    /// Appends a line to `*Messages*`, collapsing repeats as Emacs does.
    pub fn log_message(&mut self, msg: &str) {
        let b = self.messages_buffer();
        let b = &mut self.buffers[b];
        b.with_writable(|t| {
            let len = t.len();
            // The last line, if the buffer ends with one: text typed at
            // the end of a writable `*Messages*` is a line the message
            // joins, as in Emacs.
            let repeat = (len > 0 && t.byte_at(len - 1) == Some(b'\n'))
                .then(|| {
                    let start = t.bol(len - 1);
                    let line = t.slice_string(start..len - 1);
                    let (base, count) = split_repeat(&line);
                    (base == msg).then_some((start, count))
                })
                .flatten();
            match repeat {
                Some((start, count)) => {
                    let line = format!("{msg} [{} times]", count + 1);
                    let _ = t.replace(start..len - 1, &line);
                }
                None => {
                    let _ = t.insert(len, &format!("{msg}\n"));
                }
            }
            let end = t.len();
            t.set_point(end);
        });
    }

    /// Rings the bell (`ding`), and stops a keyboard macro being run. With
    /// `ring-bell-function` `ignore`, the bell is silent, but the macro
    /// still stops.
    pub fn ding(&mut self) {
        if self.get::<s::RingBellFunction>() != "ignore" {
            if self.get::<s::VisibleBell>() {
                self.full_redraw = true;
            }
            self.frontend.bell();
        }
        if self.kmacro.depth > 0 {
            // In a macro, the bell is an error of its own, unless an error
            // rings it.
            self.kmacro.bell |= !self.kmacro.failed;
            self.kmacro.failed = true;
        }
        self.kmacro.executing.clear();
    }

    /// After a keyboard macro's commands, which the command loop has
    /// finished with, the command that ran them doesn't count their
    /// changes again: it deactivates the mark only for its own.
    pub fn macro_commands_done(&mut self) {
        self.tick_snapshot = self
            .buffers
            .iter()
            .map(|(id, b)| (id, b.text.tick()))
            .collect();
        self.deactivate_mark = false;
    }

    /// Reports a command error as Emacs's `command-error-default-function`
    /// does.
    pub fn report_error(&mut self, cmd: &str, e: &CmdError) {
        let mut text = match e {
            CmdError::Quit => "Quit".to_string(),
            CmdError::User(s) => s.clone(),
            CmdError::Internal(e) => format!("{cmd}: {e:#}"),
        };
        if self.kmacro.depth > 0 {
            self.kmacro.failed = true;
            let n = self.kmacro.iterations;
            text = format!(
                "After {n} kbd macro iteration{}: {text}",
                if n == 1 { "" } else { "s" }
            );
        }
        self.ding();
        self.discard_input();
        if self.mini.is_some() && self.in_minibuffer() {
            // `minibuffer-error-function`: log, and show after the input.
            self.log_message(&text);
            let timeout = self.get::<s::MinibufferMessageTimeout>() as u64;
            self.echo.minibuffer_message = Some((
                format!(" [{text}]"),
                Some(Instant::now() + Duration::from_secs(timeout)),
            ));
        } else {
            self.message(text);
        }
    }

    /// `discard-input`: drops pending keyboard macro input, and ends a
    /// macro being defined without the keys of the failed command.
    pub fn discard_input(&mut self) {
        self.kmacro.executing.clear();
        if self.kmacro.depth == 0
            && let Some(mut keys) = self.kmacro.recording.take()
        {
            let n = self.this_command_keys.len().max(1);
            keys.truncate(keys.len().saturating_sub(n));
            if !keys.is_empty() {
                self.kmacro.last = Some(keys);
            }
        }
    }

    // ----------------------------------------------------------------
    // Editing helpers. Commands change buffers through these, so read-only
    // errors are reported in Emacs's words.

    pub fn read_only_error(&self, b: BufferId) -> CmdError {
        CmdError::User(format!(
            "Buffer is read-only: #<buffer {}>",
            self.buffers[b].name
        ))
    }

    pub fn text_error(&self, b: BufferId, e: TextError) -> CmdError {
        match e {
            TextError::ReadOnly => self.read_only_error(b),
            e => CmdError::Internal(anyhow::anyhow!("{e}")),
        }
    }

    /// Signals the read-only error if the current buffer is read-only
    /// (`barf-if-buffer-read-only`).
    pub fn barf_if_read_only(&self) -> CmdResult {
        if self.cur().is_read_only() {
            Err(self.read_only_error(self.current))
        } else {
            Ok(())
        }
    }

    /// Replaces `range` in the current buffer.
    pub fn replace(&mut self, range: std::ops::Range<usize>, s: &str) -> CmdResult {
        self.check_supersession(self.current)?;
        let b = self.current;
        match self.buffers[b].text.replace(range, s) {
            Ok(_) => Ok(()),
            Err(e) => Err(self.text_error(b, e)),
        }
    }

    /// Inserts at point, leaving point after the text (`insert`).
    pub fn insert(&mut self, s: &str) -> CmdResult {
        self.check_supersession(self.current)?;
        let b = self.current;
        match self.buffers[b].text.insert_at_point(s) {
            Ok(_) => Ok(()),
            Err(e) => Err(self.text_error(b, e)),
        }
    }

    /// Inserts at `pos` without moving point unless point was there and
    /// should advance.
    pub fn insert_at(&mut self, pos: usize, s: &str) -> CmdResult {
        self.replace(pos..pos, s)
    }

    pub fn delete_region(&mut self, range: std::ops::Range<usize>) -> CmdResult {
        self.replace(range, "")
    }

    pub fn point(&self) -> usize {
        self.cur().point()
    }

    pub fn set_point(&mut self, pos: usize) {
        self.cur_mut().text.set_point(pos);
    }

    pub fn text_len(&self) -> usize {
        self.cur().len()
    }

    pub fn char_at(&self, pos: usize) -> Option<char> {
        self.cur().text.char_at(pos)
    }

    pub fn char_before(&self, pos: usize) -> Option<char> {
        self.cur().text.char_before(pos)
    }

    pub fn slice(&self, range: std::ops::Range<usize>) -> String {
        self.cur().text.slice_string(range)
    }

    // ----------------------------------------------------------------
    // The mark (design §9.5).

    pub fn mark(&self) -> Option<usize> {
        self.cur().mark_pos()
    }

    /// Sets the mark and activates it (`set-mark`).
    pub fn set_mark(&mut self, pos: usize) {
        let b = self.cur_mut();
        b.set_mark_pos(pos);
        b.mark_active = true;
    }

    /// Pushes the old mark onto the mark ring and sets the mark to `pos`
    /// (`push-mark`). Shows "Mark set" unless `nomsg`.
    pub fn push_mark(&mut self, pos: usize, nomsg: bool, activate: bool) {
        let max = self.get::<s::MarkRingMax>() as usize;
        let b = self.cur_mut();
        if let Some(old) = b.mark_pos() {
            let m = b.text.add_marker(old, Insertion::StayBefore);
            b.mark_ring.push_front(m);
            while b.mark_ring.len() > max {
                if let Some(m) = b.mark_ring.pop_back() {
                    b.text.remove_marker(m);
                }
            }
        }
        b.set_mark_pos(pos);
        if activate {
            b.mark_active = true;
        }
        if !nomsg && self.kmacro.depth == 0 && self.mini.is_none() {
            self.message("Mark set");
        }
    }

    /// Deactivates the mark in the current buffer (`deactivate-mark`).
    pub fn deactivate_mark_now(&mut self) {
        let b = self.cur_mut();
        b.mark_active = false;
        b.shift_selection = false;
        self.needs_redisplay = true;
    }

    /// The active region, or an error if there is no mark.
    pub fn region_or_error(&self) -> Result<std::ops::Range<usize>, CmdError> {
        match self.cur().region_any() {
            Some(r) => Ok(r),
            None => Err(CmdError::user(
                "The mark is not set now, so there is no region",
            )),
        }
    }

    pub fn region_active(&self) -> bool {
        self.cur().region().is_some() && self.get::<s::TransientMarkMode>()
    }

    // ----------------------------------------------------------------
    // Quit.

    /// Returns `Err(Quit)` if `C-g` was typed (design §11.6).
    pub fn check_quit(&mut self) -> CmdResult {
        if self.frontend.take_quit() {
            self.quits_handled += 1;
            return Err(CmdError::Quit);
        }
        Ok(())
    }

    // ----------------------------------------------------------------
    // Reading input.

    /// Notes that the running command read an argument, in the
    /// minibuffer or as a key, so that it goes in `command-history` when it
    /// ends, as `call-interactively` records a command whose arguments
    /// took input.
    pub fn record_command_history(&mut self) {
        if !self.command_recorded && self.command_to_record.is_none() {
            self.command_to_record = self.this_command;
        }
    }

    /// Forgets that the running command read an argument: what it read
    /// was asked as it ran, as `save-buffer` asks for a file name.
    pub fn not_an_argument(&mut self) {
        self.command_to_record = None;
    }

    /// Records the running command, if it read an argument.
    pub fn commit_command_history(&mut self) {
        if let Some(name) = self.command_to_record.take() {
            self.push_command_history(name);
        }
    }

    /// Adds `name` to `command-history`, as `execute-extended-command`
    /// records the command it runs.
    pub fn push_command_history(&mut self, name: &'static str) {
        let max = self.get::<s::HistoryLength>() as usize;
        self.command_history.insert(0, name);
        self.command_history.truncate(max.max(1));
        self.command_recorded = true;
    }

    /// Adds to `recent-keys`, dropping the oldest past `lossage-size`.
    fn record_lossage(&mut self, l: Lossage) {
        self.lossage.push_back(l);
        while self.lossage.len() > LOSSAGE_SIZE {
            self.lossage.pop_front();
        }
    }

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
    /// Bracketed minibuffer messages stay: Emacs removes them with a timer
    /// (`minibuffer-message-timeout`) after it has gone idle.
    pub fn expire_timed_messages(&mut self) {
        self.echo.temp_message = None;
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
                    if let Some(unshifted) = unshift(key) {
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
            self.post_command(flags);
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
        if flags.contains(CmdFlags::CHANGES) {
            self.barf_if_read_only()?;
        }
        if flags.contains(CmdFlags::SHIFT_SELECT) {
            self.handle_shift_selection();
        }
        match catch_unwind(AssertUnwindSafe(|| run(self, arg))) {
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

    fn post_command(&mut self, flags: CmdFlags) {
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
        // `deactivate-mark` is local to each buffer: typing in the
        // minibuffer leaves the region of the buffer it reads for alone.
        let modified_any = changed
            .iter()
            .any(|&b| b != self.messages && (b != self.minibuffer || b == self.current));
        if self.buffers.contains_key(self.current) {
            let deactivate =
                self.deactivate_mark || (modified_any && !flags.contains(CmdFlags::KEEP_REGION));
            if deactivate && self.cur().mark_active && self.get::<s::TransientMarkMode>() {
                self.deactivate_mark_now();
            }
        }
        self.last_command = self.this_command;
        if self.buffers.contains_key(self.current) {
            let before = self
                .point_before_command
                .filter(|(b, _)| *b == self.current)
                .map(|(_, p)| p);
            crate::commands::outline::adjust_point(self, before);
        }
        if changed.contains(&self.minibuffer) {
            self.deselect_completion_if_typed();
        }
        crate::compile::nav::follow(self);
        crate::lsp::post_command(self);
        if self.get::<s::ShowParenMode>() {
            self.paren_due = Some(Instant::now() + Duration::from_millis(125));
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
        let b = &self.buffers[self.current];
        noel_syntax::Structure::new(
            &b.text,
            b.syntax.as_ref().and_then(|s| s.tree()),
            b.mode.lang(),
        )
    }

    /// Brings each language buffer's syntax tree up to date before
    /// redisplay (design §15.3): 500 ms for a first parse, 50 ms after an
    /// edit (3 ms in a file over a megabyte); past that, the parse goes on
    /// in the background.
    pub fn update_syntax(&mut self) {
        let max = self.get::<s::SyntaxMaxFileSize>().max(0) as usize;
        let long = self.get::<s::LongLineThreshold>().max(0) as usize;
        let waker = self.frontend.waker();
        for (_, b) in self.buffers.iter_mut() {
            let lang = b.mode.lang();
            if b.syntax_lang != lang {
                b.syntax_lang = lang;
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
                // In a file over a megabyte, an incremental parse can take
                // longer than a key may, so it finishes in the background
                // and the edited old tree highlights until then.
                let budget = if st.tree().is_none() {
                    Duration::from_millis(500)
                } else if b.text.len() > 1 << 20 {
                    Duration::from_millis(3)
                } else {
                    Duration::from_millis(50)
                };
                st.update(&b.text, budget);
            }
        }
    }

    /// Takes in the background parses that finished.
    fn poll_syntax(&mut self) {
        for (_, b) in self.buffers.iter_mut() {
            if let Some(st) = &mut b.syntax
                && st.poll(&b.text)
            {
                self.needs_redisplay = true;
            }
        }
    }

    /// Draws the frame if anything changed.
    pub fn redisplay(&mut self) {
        self.update_syntax();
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
        owned.extend(buf.mark_ring.iter().copied());
        if let Some(index) = &buf.imenu {
            owned.extend(index.markers());
        }
        owned.extend(buf.hi_lock.markers());
        owned.extend(buf.folds.iter().flat_map(|f| [f.start, f.end]));
        owned.extend(crate::lsp::xref::markers(self, b));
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

/// Every buffer is checked for leaked markers when the editor goes away,
/// which in tests is at the end of each one.
#[cfg(debug_assertions)]
impl Drop for Editor {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let ids: Vec<_> = self.procs.procs.keys().copied().collect();
            for id in ids {
                self.delete_process(id);
            }
            for b in self.buffers.keys() {
                self.check_markers(b);
            }
        }
    }
}

/// The number of processors noel may use (`num-processors`).
fn num_processors() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

fn new_window(buf: &mut Buffer, b: BufferId) -> Window {
    let pt = buf.point();
    let start = buf.text.add_marker(0, Insertion::StayBefore);
    let point = buf.text.add_marker(pt, Insertion::StayBefore);
    Window {
        buffer: b,
        point,
        start,
        hscroll: 0,
        prev_buffers: Vec::new(),
        next_buffers: Vec::new(),
        rows: Vec::new(),
        text_width: 0,
        text_height: 0,
        force_start: false,
        quit_restore: None,
        use_time: 0,
        dedicated: false,
    }
}

/// `"msg [3 times]"` → `("msg", 3)`; anything else → `(line, 1)`.
fn split_repeat(line: &str) -> (&str, u64) {
    if let Some(rest) = line.strip_suffix(" times]")
        && let Some(i) = rest.rfind(" [")
        && let Ok(n) = rest[i + 2..].parse::<u64>()
    {
        return (&rest[..i], n);
    }
    (line, 1)
}

/// The key with Shift removed, for shift translation: `S-<right>` →
/// `<right>`, `M-F` → `M-f`, `C-S-a` → `C-a`.
fn unshift(k: Key) -> Option<Key> {
    if k.mods.contains(Mods::SHIFT) {
        return Some(Key::new(k.code, k.mods.without(Mods::SHIFT)));
    }
    if let KeyCode::Char(c) = k.code
        && c.is_uppercase()
        && !k.mods.is_empty()
    {
        let lower = c.to_lowercase().next()?;
        return Some(Key::new(KeyCode::Char(lower), k.mods));
    }
    None
}

pub(crate) fn panic_message(p: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic".to_string()
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::Harness;

    /// A message joins what was typed at the end of a writable
    /// `*Messages*`, as Emacs's `message_dolog` has it, and only a whole
    /// line counts as the message it repeats. No oracle case can check
    /// it: batch Emacs's `*Messages*` holds the harness's own messages.
    #[test]
    fn a_message_joins_text_typed_into_the_log() {
        let mut h = Harness::new().keys("C-x b * M e s s a g e s * RET C-x C-q M-> o n é");
        for _ in 0..3 {
            h.ed.log_message("on\u{e9}");
        }
        assert!(
            h.text()
                .ends_with("\non\u{e9}on\u{e9}\non\u{e9} [2 times]\n"),
            "{:?}",
            h.text()
        );
    }
}
