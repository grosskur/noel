//! A headless frontend and test harness (design §24.3).
//!
//! ```
//! use noel_core::testing::Harness;
//! let h = Harness::new().file("t.txt", "fn main() {\n    foo(bar);\n}\n").keys("C-n C-a C-k C-k C-y C-y");
//! assert_eq!(h.text(), "fn main() {\n    foo(bar);\n    foo(bar);\n}\n");
//! ```

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use crate::command::{CmdFlags, CmdResult, PrefixArg};
use crate::editor::{Editor, Options, Paths};
use crate::frontend::{ColorDepth, Event, Frontend, Poll, TermCaps};
use crate::grid::Grid;
use crate::key::{Key, KeyCode, Mods, parse_keys};
use crate::keymap::Binding;

#[cfg(debug_assertions)]
mod command_trace;
#[cfg(debug_assertions)]
pub use command_trace::CommandTrace;
pub mod fake_lsp;

/// The host's signal description, for expectations of process messages.
/// Emacs uses the C library's wording too, which differs across systems.
pub fn signal_description(signal: i32) -> String {
    // SAFETY: strsignal's result is copied immediately, without modifying it.
    let name = unsafe { libc::strsignal(signal) };
    assert!(!name.is_null(), "no description for signal {signal}");
    unsafe { std::ffi::CStr::from_ptr(name) }
        .to_str()
        .expect("a signal description")
        .to_string()
}

/// The key the word `<wait>` stands for in [`parse_keys_with_wait`]: one
/// no terminal sends.
pub const WAIT: Key = Key {
    code: KeyCode::F(255),
    mods: Mods::NONE,
};

/// Binds [`WAIT`] globally to `harness-wait`, which waits until every
/// language server has handled everything sent to it, as the oracle
/// harness's command of that name does. Being a command, it waits while
/// the keys after it are still to be read, so a question a server's
/// request asks reads them.
pub fn bind_wait(ed: &mut Editor) {
    if ed.commands.lookup("harness-wait").is_none() {
        ed.commands.register(crate::cmd!(
            "harness-wait",
            harness_wait,
            CmdFlags::NONE,
            "",
            "Wait until the language servers have handled everything sent to them."
        ));
    }
    let id = ed.commands.id("harness-wait");
    let global = ed.global_map;
    ed.keymaps.bind_seq(global, &[WAIT], Binding::Command(id));
}

fn harness_wait(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    crate::lsp::sync_all(ed, std::time::Duration::from_secs(10));
    Ok(())
}

/// [`parse_keys`], where the word `<wait>` is [`WAIT`].
pub fn parse_keys_with_wait(keys: &str) -> Result<Vec<Key>, crate::key::KeyParseError> {
    let words: Vec<&str> = keys.split_whitespace().collect();
    let mut out = Vec::new();
    for (i, seg) in words.split(|w| *w == "<wait>").enumerate() {
        if i > 0 {
            out.push(WAIT);
        }
        out.extend(parse_keys(&seg.join(" "))?);
    }
    Ok(out)
}

/// What the headless frontend saw, shared with the test.
#[derive(Debug, Default)]
pub struct HeadlessState {
    pub queue: VecDeque<Event>,
    pub size: (u16, u16),
    pub last_grid: Option<Grid>,
    pub draws: usize,
    pub bells: usize,
    pub clipboard: Vec<String>,
    pub suspends: usize,
    /// Report no pending input once before each event, so the editor
    /// redisplays between keys as it does when typing at a terminal.
    pub idle_between_events: bool,
    idled: bool,
    /// Set to have the next quit check see `C-g`, as if typed while a
    /// command was busy.
    pub quit: bool,
    /// The same, for another thread to set, as the terminal's input
    /// thread sets its flag.
    pub interrupt: Arc<AtomicBool>,
}

/// A frontend fed from a queue of events. When the queue is empty, input
/// is closed.
#[derive(Clone)]
pub struct HeadlessFrontend {
    pub state: Rc<RefCell<HeadlessState>>,
}

impl HeadlessFrontend {
    pub fn new(cols: u16, rows: u16) -> HeadlessFrontend {
        HeadlessFrontend {
            state: Rc::new(RefCell::new(HeadlessState {
                size: (cols, rows),
                ..HeadlessState::default()
            })),
        }
    }
}

impl Frontend for HeadlessFrontend {
    fn poll(&mut self, deadline: Option<Instant>) -> Poll {
        let mut s = self.state.borrow_mut();
        let nonblocking = deadline.is_some_and(|d| d <= Instant::now());
        if s.idle_between_events && nonblocking && !s.idled && !s.queue.is_empty() {
            s.idled = true;
            return Poll::Timeout;
        }
        s.idled = false;
        match s.queue.pop_front() {
            Some(e) => Poll::Event(e),
            None => Poll::Closed,
        }
    }

    fn input_pending(&mut self) -> bool {
        let s = self.state.borrow();
        !s.queue.is_empty() && (!s.idle_between_events || s.idled)
    }

    fn draw(&mut self, grid: &Grid, _full: bool) {
        let mut s = self.state.borrow_mut();
        s.last_grid = Some(grid.clone());
        s.draws += 1;
    }

    fn bell(&mut self) {
        self.state.borrow_mut().bells += 1;
    }

    fn copy_to_clipboard(&mut self, text: &str) {
        self.state.borrow_mut().clipboard.push(text.to_string());
    }

    fn suspend(&mut self) {
        self.state.borrow_mut().suspends += 1;
    }

    fn size(&self) -> (u16, u16) {
        self.state.borrow().size
    }

    fn caps(&self) -> TermCaps {
        TermCaps {
            color_depth: ColorDepth::TwoFiftySix,
            background: Some((0, 0, 0)),
            ..TermCaps::default()
        }
    }

    fn take_quit(&mut self) -> bool {
        let mut s = self.state.borrow_mut();
        // Both are cleared.
        let interrupted = s.interrupt.swap(false, Ordering::SeqCst);
        std::mem::take(&mut s.quit) || interrupted
    }

    fn quit_flag(&self) -> Option<Arc<AtomicBool>> {
        Some(self.state.borrow().interrupt.clone())
    }
}

/// A fresh, empty temporary directory, removed on drop.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        Self::new_in(std::env::temp_dir(), tag)
    }

    /// Uses a chosen root for tests whose display depends on path length.
    pub fn new_in(root: impl AsRef<Path>, tag: &str) -> TempDir {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = root
            .as_ref()
            .join(format!("noel-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("create temp dir");
        TempDir(std::fs::canonicalize(&p).unwrap_or(p))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An editor driven by keys, for tests.
pub struct Harness {
    pub ed: Editor,
    pub frontend: HeadlessFrontend,
    pub dir: TempDir,
    visited: bool,
}

impl Default for Harness {
    fn default() -> Harness {
        Harness::new()
    }
}

impl Harness {
    pub fn new() -> Harness {
        Harness::with_size(80, 24)
    }

    /// An editor with a `cols`×`rows` frame, started in a fresh temporary
    /// directory that is also its home directory and state directory.
    pub fn with_size(cols: u16, rows: u16) -> Harness {
        let dir = TempDir::new("test");
        let frontend = HeadlessFrontend::new(cols, rows);
        let options = Options {
            cwd: dir.path().to_path_buf(),
            no_config: true,
            text_mode_only: false,
            processors: Some(4),
            batch_display: false,
            paths: Paths {
                state_dir: Some(dir.path().join(".state")),
                config_file: None,
                home: Some(dir.path().to_path_buf()),
            },
        };
        let mut ed = Editor::new(Box::new(frontend.clone()), options);
        let d = dir.path().to_path_buf();
        for b in ed.buffer_list.clone() {
            ed.buf_mut(b).default_directory = d.clone();
        }
        Harness {
            ed,
            frontend,
            dir,
            visited: false,
        }
    }

    /// Ends this session without saving anything, as a crash would, and
    /// starts a new editor of the same size in the same directory.
    pub fn restart(self) -> Harness {
        let (cols, rows) = self.ed.frontend.size();
        let Harness { ed, dir, .. } = self;
        let options = ed.options.clone();
        drop(ed);
        let frontend = HeadlessFrontend::new(cols, rows);
        let mut ed = Editor::new(Box::new(frontend.clone()), options);
        for b in ed.buffer_list.clone() {
            ed.buf_mut(b).default_directory = dir.path().to_path_buf();
        }
        Harness {
            ed,
            frontend,
            dir,
            visited: false,
        }
    }

    /// Sets a setting as the user config's `[settings]` would, from its
    /// Emacs name and value (`"t"`, `"20"`, `"\"text\""`).
    pub fn set(mut self, name: &str, value: &str) -> Harness {
        let id = crate::settings::SettingId::from_name(name).expect("a setting");
        let v = id.parse_emacs(value).expect("a value for it");
        self.ed.settings.user.insert(id, v);
        self
    }

    /// Writes a file into the directory. The first file written is visited.
    pub fn file(mut self, name: &str, contents: &str) -> Harness {
        let p = self.dir.path().join(name);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&p, contents).unwrap();
        if !self.visited {
            self.visited = true;
            self.ed.visit_startup_file(&p, None).unwrap();
        }
        self
    }

    /// Waits for the editor's processes to finish, handling their output
    /// and sentinels, then redisplays.
    pub fn wait_for_processes(mut self) -> Harness {
        self.ed
            .wait_for_processes(std::time::Duration::from_secs(10));
        self.ed.redisplay();
        self
    }

    /// Types `keys` (in `kbd` notation) and runs until they are used up.
    pub fn keys(mut self, keys: &str) -> Harness {
        self.type_keys(keys);
        self
    }

    /// Types `keys`, in `kbd` notation, where `<wait>` waits for the
    /// language servers ([`bind_wait`]).
    pub fn type_keys(&mut self, keys: &str) {
        if keys.split_whitespace().any(|w| w == "<wait>") {
            bind_wait(&mut self.ed);
        }
        let seq = parse_keys_with_wait(keys).unwrap_or_else(|e| panic!("{e}"));
        {
            let mut s = self.frontend.state.borrow_mut();
            for k in seq {
                s.queue.push_back(Event::Key(k));
            }
        }
        self.run();
    }

    pub fn paste(mut self, text: &str) -> Harness {
        self.frontend
            .state
            .borrow_mut()
            .queue
            .push_back(Event::Paste(text.to_string()));
        self.run();
        self
    }

    /// Resizes the terminal to `cols`×`rows`.
    pub fn resize(mut self, cols: u16, rows: u16) -> Harness {
        {
            let mut s = self.frontend.state.borrow_mut();
            s.size = (cols, rows);
            s.queue.push_back(Event::Resize { cols, rows });
        }
        self.run();
        self
    }

    /// Runs the command loop until input runs out, then redisplays.
    pub fn run(&mut self) {
        self.ed.input_closed = false;
        self.ed.run();
        self.ed.input_closed = false;
        self.ed.redisplay();
    }

    pub fn text(&self) -> String {
        self.ed.cur().contents()
    }

    pub fn point(&self) -> usize {
        self.ed.cur().point()
    }

    pub fn message(&self) -> Option<String> {
        self.ed.echo.message.clone()
    }

    /// The last frame as text.
    pub fn screen(&self) -> String {
        self.frontend
            .state
            .borrow()
            .last_grid
            .as_ref()
            .map(Grid::to_text)
            .unwrap_or_default()
    }

    pub fn assert_text(self, want: &str) -> Harness {
        assert_eq!(self.text(), want);
        self
    }
}

impl Editor {
    /// Visits a file named on the command line, going to `line` and
    /// column if given (`+LINE:COL`).
    pub fn visit_startup_file(
        &mut self,
        path: &Path,
        pos: Option<(usize, usize)>,
    ) -> crate::command::CmdResult {
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.options.cwd.join(path)
        };
        let b = crate::files::find_file_noselect(self, &path)?;
        crate::commands::buffers::switch_to_buffer_in_selected(self, b);
        if let Some((line, col)) = pos {
            let t = &self.buf(b).text;
            let bol = t.line_start(line.saturating_sub(1));
            let tw = self.get_in::<crate::settings::s::TabWidth>(b).max(1) as usize;
            // The column is 1-based, as Emacs's `+LINE:COLUMN`.
            let (p, _) = crate::display::layout::move_to_column(t, bol, col.saturating_sub(1), tw);
            self.set_point(p);
        }
        Ok(())
    }
}
