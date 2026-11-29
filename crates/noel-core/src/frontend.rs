//! The boundary between the editor and the terminal (design §14, §21).
//!
//! The editor sees only [`Event`]s coming in and [`Grid`]s going out.
//! `noel-tty` implements [`Frontend`] for a real terminal; the headless
//! frontend in [`crate::testing`] implements it for tests.

use std::time::Instant;

use crate::grid::Grid;
use crate::key::Key;

/// Input to the editor's main loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Key(Key),
    /// A bracketed paste, delivered as one event (design §10.2).
    Paste(String),
    Resize {
        cols: u16,
        rows: u16,
    },
    FocusIn,
    FocusOut,
    Signal(Signal),
    /// Work finished on another thread (a background parse): look again.
    Wake,
}

/// Signals delivered as events (design §21).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Hup,
    Term,
    /// An external `SIGTSTP`: suspend as `C-z` does.
    Tstp,
    Cont,
}

/// The result of waiting for input.
#[derive(Debug, PartialEq, Eq)]
pub enum Poll {
    Event(Event),
    /// The deadline passed with no input.
    Timeout,
    /// No more input will ever arrive (headless input exhausted, or the
    /// terminal went away).
    Closed,
}

/// How many colors the terminal can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ColorDepth {
    Eight,
    Sixteen,
    TwoFiftySix,
    TrueColor,
}

/// What the terminal reported about itself at startup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermCaps {
    pub color_depth: ColorDepth,
    /// The background color from an OSC 11 reply, if the terminal answered.
    pub background: Option<(u8, u8, u8)>,
    /// DEC mode 2026 synchronized output.
    pub synchronized_output: bool,
    /// The kitty keyboard protocol ("disambiguate escape codes" is on).
    pub kitty_keyboard: bool,
    /// Styled (wavy) underlines: the terminfo entry for `TERM` has
    /// `Smulx` or `Su`, as Emacs 30 decides (design §27.5).
    pub styled_underlines: bool,
}

impl Default for TermCaps {
    fn default() -> TermCaps {
        TermCaps {
            color_depth: ColorDepth::TwoFiftySix,
            background: None,
            synchronized_output: false,
            kitty_keyboard: false,
            styled_underlines: false,
        }
    }
}

/// The editor's view of its terminal.
pub trait Frontend {
    /// Waits for the next event, until `deadline` if given.
    fn poll(&mut self, deadline: Option<Instant>) -> Poll;

    /// True if an event is already waiting, so redisplay can be skipped
    /// (design §11.4 step 6).
    fn input_pending(&mut self) -> bool;

    /// Draws a frame. `full` forces a complete repaint (`C-l`, resume,
    /// resize).
    fn draw(&mut self, grid: &Grid, full: bool);

    /// Rings the bell (`ding`).
    fn bell(&mut self);

    /// Copies text to the system clipboard with OSC 52.
    fn copy_to_clipboard(&mut self, text: &str);

    /// Restores the terminal, stops the process, and when it is continued,
    /// takes the terminal back. The next `draw` should repaint fully.
    fn suspend(&mut self);

    /// The terminal size as `(cols, rows)`.
    fn size(&self) -> (u16, u16);

    fn caps(&self) -> TermCaps;

    /// A function other threads call to wake the event loop with
    /// [`Event::Wake`], if the frontend has a queue they can reach.
    fn waker(&self) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
        None
    }

    /// Reads and clears the quit flag, which the input thread sets as soon
    /// as it decodes `C-g`, before the key itself is delivered (design
    /// §11.6). Long-running commands poll it through `check_quit`.
    fn take_quit(&mut self) -> bool {
        false
    }

    /// The quit flag itself, for what can't poll through the editor: a
    /// search for a long pattern watches it (`noel_text::watch_quit`),
    /// and gives up when it is set, leaving it for `take_quit`.
    fn quit_flag(&self) -> Option<std::sync::Arc<std::sync::atomic::AtomicBool>> {
        None
    }
}
