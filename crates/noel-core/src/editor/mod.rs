//! The editor and its command loop (design §9.1, §11).

mod command_loop;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use noel_text::{Insertion, TextError};
use slotmap::SlotMap;

use crate::buffer::{Buffer, BufferId, BufferKind, Mode};
use crate::command::{CmdError, CmdResult, CommandId, Commands, PrefixArg};
use crate::echo::Echo;
use crate::face::Faces;
use crate::frontend::Frontend;
use crate::key::{Key, KeyCode, KeySeq, Mods};
use crate::keymap::{KeymapId, Keymaps};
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
    /// windows are never displayed. Line motion also goes by logical
    /// lines. The batch oracle test sets it.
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

/// `show-paren-delay`: how long the editor is idle before
/// `show-paren-mode` shows the brackets at point.
pub(crate) const SHOW_PAREN_DELAY: Duration = Duration::from_millis(125);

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
    /// Emacs numbers internal windows as well as visible ones.
    pub(crate) last_window_number: usize,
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
    pub(crate) registers: crate::commands::register::Registers,
    pub(crate) killed_rectangle: Vec<String>,
    pub(crate) rectangle_yank: Option<crate::commands::rectangle::Yank>,
    pub commands: Commands,
    pub keymaps: Keymaps,
    pub global_map: KeymapId,
    pub settings: Settings,
    pub faces: Faces,
    pub histories: Histories,
    pub kmacro: MacroState,
    pub frontend: Box<dyn Frontend>,
    pub options: Options,
    /// Limit Dired navigation during random-key tests, including via "..".
    pub dired_root: Option<PathBuf>,
    /// getcwd may resolve a symlink in $HOME (e.g. /var on macOS).
    pub(crate) home_truename: Option<PathBuf>,
    /// Normally one directory. Buffers visiting the same file need
    /// separate copies with the same recovery key.
    pub(crate) recovery: std::cell::RefCell<Vec<crate::files::Session>>,
    pub clock: Clock,

    // Command loop state.
    pub last_command: Option<&'static str>,
    /// The current buffer and its point when the command started, which
    /// says which way a command moved point out of hidden text.
    pub point_before_command: Option<(BufferId, usize)>,
    /// Point at post-command-hook when the command loop subsequently
    /// moves it out of hidden text. The batch oracle observes this
    /// position, while the next command sees the visible cursor.
    pub point_before_adjustment: Option<(BufferId, usize)>,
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
    /// When `show-paren-mode` next highlights brackets: once the editor
    /// has been idle for [`SHOW_PAREN_DELAY`], after a command or after
    /// starting. It is set whether or not the mode is on, which redisplay
    /// asks.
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
    /// Direction set by `isearch-forward-exit-minibuffer` /
    /// `isearch-reverse-exit-minibuffer` when leaving `isearch-edit-string`.
    pub isearch_exit_minibuffer_dir: Option<bool>,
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
    /// First mark pushed in each successive buffer, newest first.
    pub global_mark_ring: VecDeque<(BufferId, noel_text::MarkerId)>,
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
        let main = windows.insert(new_window(&mut buffers[scratch], scratch, 1));
        let mini_window = windows.insert(new_window(&mut buffers[minibuffer], minibuffer, 2));
        let tree = WindowTree::new(main, cols, rows.saturating_sub(1).max(1));

        let mut ed = Editor {
            buffers,
            buffer_list: vec![scratch, messages],
            windows,
            last_window_number: 2,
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
            registers: Default::default(),
            killed_rectangle: Vec::new(),
            rectangle_yank: None,
            commands: Commands::default(),
            keymaps: Keymaps::default(),
            global_map: KeymapId(0),
            settings: Settings::new(options.processors.unwrap_or_else(num_processors)),
            faces: Faces::default(),
            histories: Histories::default(),
            kmacro: MacroState::default(),
            frontend,
            home_truename: options
                .paths
                .home
                .as_ref()
                .and_then(|h| h.canonicalize().ok()),
            recovery: Default::default(),
            options,
            dired_root: None,
            clock: Clock {
                time_string: String::new(),
                next_time_update: Instant::now(),
                last_input: Instant::now(),
                input_events_since_auto_save: 0,
                next_auto_revert: Instant::now(),
            },
            last_command: None,
            point_before_command: None,
            point_before_adjustment: None,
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
            paren_due: Some(Instant::now() + SHOW_PAREN_DELAY),
            paren_shown: false,
            query_replace_defaults: Vec::new(),
            search_props: HashMap::new(),
            query_replace_props: HashMap::new(),
            last_input_origin: None,
            isearch_exit_minibuffer_dir: None,
            window_snapshots: Vec::new(),
            fileloop: None,
            lossage: VecDeque::new(),
            hi_lock_faces: crate::commands::hilock::FACE_DEFAULTS.to_vec(),
            command_history: Vec::new(),
            global_mark_ring: VecDeque::new(),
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
            b.text.clip(b.text.marker(win.point).unwrap_or(0))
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
        let t = &self.buffers[win.buffer].text;
        t.clip(t.marker(win.start).unwrap_or(0))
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
        self.set_window_buffer_with_prev(w, b, true);
    }

    /// Shows buffer `b` in window `w` at `b`'s current point, without
    /// restoring a stale position from `w`'s `prev_buffers` (as
    /// `display-buffer` / `switch-to-buffer-other-window` do).
    pub fn set_window_buffer_fresh(&mut self, w: WindowId, b: BufferId) {
        self.set_window_buffer_with_prev(w, b, false);
    }

    fn set_window_buffer_with_prev(&mut self, w: WindowId, b: BufferId, restore_prev: bool) {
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
        // Reuse markers from a previous display of `b`, if requested.
        let prev = win.prev_buffers.iter().position(|p| p.buffer == b);
        let (start_m, point_m) = match prev {
            Some(i) if restore_prev => {
                let p = win.prev_buffers.remove(i);
                (p.start, p.point)
            }
            Some(i) => {
                let p = win.prev_buffers.remove(i);
                let pt = self.buffers[b].point();
                let t = &mut self.buffers[b].text;
                t.set_marker(p.start, t.bol(pt));
                t.set_marker(p.point, pt);
                (p.start, p.point)
            }
            None => {
                let buf = &mut self.buffers[b];
                let pt = buf.point();
                // Dired starts point at a file name, below the header
                // and the dot entries. Keep those rows visible on entry.
                let t = &mut buf.text;
                let top = if buf.mode == Mode::Dired {
                    0
                } else {
                    t.bol(pt)
                };
                let start = t.add_marker(top, Insertion::StayBefore);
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
        self.last_window_number += 1;
        let w = new_window(&mut self.buffers[b], b, self.last_window_number);
        self.windows.insert(w)
    }

    /// A recursive read needs its own input, undo list and window point.
    /// It takes the place of the one visible minibuffer window.
    pub(crate) fn push_minibuffer(&mut self, depth: usize) {
        let name = format!(" *Minibuf-{depth}*");
        let dir = self.cur().default_directory.clone();
        let mb = self.buffers.insert(Buffer::new(
            &name,
            BufferKind::Minibuffer,
            Mode::Minibuffer,
            dir,
        ));
        let number = self.win(self.mini_window).number;
        self.mini_window = self
            .windows
            .insert(new_window(&mut self.buffers[mb], mb, number));
        self.minibuffer = mb;
    }

    /// Frees a window that has left the tree.
    pub fn free_window(&mut self, w: WindowId) {
        if let Some(m) = &mut self.mini
            && m.completions_window.is_some_and(|(id, _)| id == w)
        {
            m.completions_window = None;
            m.selected_candidate = None;
        }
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

    /// A setting's value for `lang`, whatever buffer it is in: the
    /// user's `[language.NAME]`, the language's own default, or else
    /// the setting's. For a language inside another's buffer
    /// (JavaScript in `mhtml-ts-mode`), whose local values, a project's
    /// among them, are its own language's.
    pub fn language_setting<S: Setting>(&self, lang: noel_syntax::Lang) -> S::T {
        S::T::from_value(self.settings.lookup(S::ID, None, Some(lang.info().name)).0)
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
            self.echo.minibuffer_error = false;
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
            self.echo.minibuffer_error = true;
            self.echo.minibuffer_message = Some((
                format!(" [{text}]"),
                Some(Instant::now() + Duration::from_secs(timeout)),
            ));
        } else {
            // Outside the minibuffer, errors go in the echo area even
            // while a prompt is active in another window.
            self.log_message(&text);
            self.message_nolog(text);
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
            TextError::OutsideVisible => CmdError::user(e.to_string()),
            e => CmdError::Internal(anyhow::anyhow!("{e}")),
        }
    }

    /// Signals the read-only error if the current buffer is read-only
    /// (`barf-if-buffer-read-only`).
    pub fn barf_if_read_only(&self) -> CmdResult {
        if self.current == self.minibuffer
            && self.mini.as_ref().is_some_and(|m| m.prompt_point.is_some())
        {
            return Err(CmdError::user("Text is read-only"));
        }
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

    /// Replaces `range` in the current buffer with the same characters
    /// in another case ([`noel_text::Text::replace_in_place`]).
    pub fn replace_in_place(&mut self, range: std::ops::Range<usize>, s: &str) -> CmdResult {
        self.check_supersession(self.current)?;
        let b = self.current;
        match self.buffers[b].text.replace_in_place(range, s) {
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
        if self.current == self.minibuffer
            && let Some(m) = &mut self.mini
        {
            m.prompt_point = None;
        }
        let b = self.cur_mut();
        b.text.set_point(pos);
        b.rectangle_column = None;
    }

    pub fn point_min(&self) -> usize {
        self.cur().text.point_min()
    }

    /// The accessible end of the current buffer (point-max).
    pub fn text_len(&self) -> usize {
        self.cur().text.point_max()
    }

    pub fn char_at(&self, pos: usize) -> Option<char> {
        if pos >= self.text_len() {
            None
        } else {
            self.cur().text.char_at(pos)
        }
    }

    pub fn char_before(&self, pos: usize) -> Option<char> {
        if pos <= self.point_min() {
            None
        } else {
            self.cur().text.char_before(pos)
        }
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
        if self.current == self.minibuffer
            && let Some(m) = &mut self.mini
        {
            m.prompt_mark = m.prompt_point.filter(|_| pos == 0);
        }
        let b = self.cur_mut();
        b.set_mark_pos(pos);
        b.mark_active = true;
    }

    /// Pushes the old mark onto the mark ring and sets the mark to `pos`
    /// (`push-mark`). Shows "Mark set" unless `nomsg`.
    pub fn push_mark(&mut self, pos: usize, nomsg: bool, activate: bool) {
        if self.current == self.minibuffer
            && let Some(m) = &mut self.mini
        {
            m.prompt_mark = m.prompt_point.filter(|_| pos == 0);
        }
        if self.current != self.minibuffer
            && self
                .global_mark_ring
                .front()
                .is_none_or(|&(b, _)| b != self.current)
        {
            let m = self.cur_mut().text.add_marker(pos, Insertion::StayBefore);
            self.global_mark_ring.push_front((self.current, m));
            let max = self.get::<s::GlobalMarkRingMax>() as usize;
            while self.global_mark_ring.len() > max {
                if let Some((b, old)) = self.global_mark_ring.pop_back()
                    && let Some(buf) = self.buffers.get_mut(b)
                {
                    buf.text.remove_marker(old);
                }
            }
        }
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
        b.rectangle_mark = false;
        b.rectangle_column = None;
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

fn new_window(buf: &mut Buffer, b: BufferId, number: usize) -> Window {
    let pt = buf.point();
    let start = buf.text.add_marker(0, Insertion::StayBefore);
    let point = buf.text.add_marker(pt, Insertion::StayBefore);
    Window {
        number,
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
        highlight_cache: None,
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
/// `<right>`, `M-F` → `M-f`, `C-S-a` → `C-a`. A bare capital can
/// also be the final key of a prefix sequence, as in `C-x r S`.
fn unshift(k: Key, after_prefix: bool) -> Option<Key> {
    if k.mods.contains(Mods::SHIFT) {
        return Some(Key::new(k.code, k.mods.without(Mods::SHIFT)));
    }
    if let KeyCode::Char(c) = k.code
        && c.is_uppercase()
        && (after_prefix || !k.mods.is_empty())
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
    fn a_message_joins_text_pasted_into_the_log() {
        let mut h = Harness::new()
            .keys("C-x b *Messages* RET C-x C-q M->")
            .paste("oné");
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
