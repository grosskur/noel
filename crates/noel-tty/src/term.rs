//! The real terminal: setup and teardown, the input thread, and the
//! [`Frontend`] implementation (design §14, §21, §22).

use std::fs::File;
use std::io::{self, IsTerminal, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Once, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use noel_core::{Event, Frontend, Grid, Key, Poll, Signal, TermCaps};
use rustix::termios::{self, OptionalActions, Termios};
use termina::escape::osc::{Osc, Selection};
use termina::{EventReader, PlatformTerminal, PlatformWaker, Terminal};

use crate::caps::{Probe, QUERIES, detect_color_depth};
use crate::input::translate_event;
use crate::render::Renderer;

/// Alternate screen, bracketed paste, focus reporting.
const ENTER: &[u8] = b"\x1b[?1049h\x1b[?2004h\x1b[?1004h";
/// Push the kitty keyboard flags "disambiguate escape codes" and "report
/// alternate keys", so a shifted key with Ctrl or Alt comes as the
/// character it types: Ctrl+Shift+- as `C-_`, Alt+Shift+5 as `M-%`, as a
/// terminal's bytes give them to Emacs.
const KITTY_PUSH: &[u8] = b"\x1b[>5u";
const KITTY_POP: &[u8] = b"\x1b[<u";
/// [`ENTER`] undone in reverse order, plus anything a frame may have left
/// behind: synchronized output, SGR attributes, a hidden cursor.
const LEAVE: &[u8] = b"\x1b[?1004l\x1b[?2004l\x1b[?2026l\x1b[0m\x1b[?25h\x1b[?1049l";

/// How long to wait for the replies to the startup queries.
const PROBE_TIMEOUT: Duration = Duration::from_millis(100);

/// Like Emacs's `xterm-max-cut-length`: terminals drop or choke on longer
/// OSC 52 payloads, so longer copies are not sent.
const MAX_OSC52_BASE64: usize = 100_000;

/// After an input error other than end-of-file (EIO while the process is in
/// the background, say), wait this long before reading again.
const INPUT_RETRY: Duration = Duration::from_millis(50);

/// The key that sets the quit flag (design §11.6).
const QUIT_KEY: Key = Key::ctrl('g');

/// What [`restore_terminal`] needs, captured when the first [`TtyFrontend`]
/// starts and kept for the life of the process, so that restoring never
/// takes a lock or touches a closed file descriptor.
struct SavedTty {
    /// A duplicate of the terminal's output descriptor.
    fd: OwnedFd,
    /// The terminal mode before raw mode.
    termios: Termios,
}

static SAVED: OnceLock<SavedTty> = OnceLock::new();
/// The terminal is in noel's mode (raw, alternate screen, ...) and needs
/// restoring.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Kitty keyboard flags were pushed and need popping.
static KITTY: AtomicBool = AtomicBool::new(false);
/// A [`TtyFrontend`] exists. There is only one terminal to own.
static IN_USE: AtomicBool = AtomicBool::new(false);

/// Puts the terminal back the way it was before [`TtyFrontend::new`]: pops
/// the kitty flags, turns off focus reporting and bracketed paste, resets
/// SGR attributes, shows the cursor, leaves the alternate screen and leaves
/// raw mode.
///
/// It is idempotent and safe to call from any thread at any time: from the
/// panic hook, from the binary's SIGHUP/SIGTERM handling (a signal-handling
/// thread, not an async signal handler), or twice. It takes no locks and
/// allocates nothing. If the editor keeps running afterward (a panic caught
/// by `catch_unwind`), the next [`TtyFrontend`] draw takes the terminal back
/// and repaints.
pub fn restore_terminal() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    let Some(saved) = SAVED.get() else {
        return;
    };
    if KITTY.load(Ordering::SeqCst) {
        write_fd(&saved.fd, KITTY_POP);
    }
    write_fd(&saved.fd, LEAVE);
    // `Now`, not `Drain`: a panic hook must not block on a stuck terminal.
    let _ = termios::tcsetattr(&saved.fd, OptionalActions::Now, &saved.termios);
}

/// Installs a panic hook that restores the terminal and then runs the
/// previous hook, so the panic message lands on the normal screen in cooked
/// mode. Installing more than once has no further effect.
pub fn install_panic_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_terminal();
            previous(info);
        }));
    });
}

fn write_fd(fd: &OwnedFd, mut bytes: &[u8]) {
    while !bytes.is_empty() {
        match rustix::io::write(fd, bytes) {
            Ok(0) => return,
            Ok(n) => bytes = &bytes[n..],
            Err(rustix::io::Errno::INTR) => {}
            Err(_) => return,
        }
    }
}

/// Records the terminal's descriptor and mode for [`restore_terminal`], the
/// first time only. termina writes to stdout if it is a terminal and to
/// `/dev/tty` otherwise; this picks the same terminal.
fn save_tty() -> io::Result<()> {
    if SAVED.get().is_some() {
        return Ok(());
    }
    let fd: OwnedFd = if io::stdout().is_terminal() {
        io::stdout().as_fd().try_clone_to_owned()?
    } else {
        File::options()
            .read(true)
            .write(true)
            .open("/dev/tty")?
            .into()
    };
    let termios = termios::tcgetattr(&fd)?;
    let _ = SAVED.set(SavedTty { fd, termios });
    Ok(())
}

/// State shared with the input thread.
struct Shared {
    /// Set when the input thread decodes `C-g`.
    quit: Arc<AtomicBool>,
    /// No more input will come from the terminal.
    closed: AtomicBool,
    /// Tells the input thread to exit.
    stop: AtomicBool,
    /// The terminal size, as [`pack_size`] packs it.
    size: AtomicU32,
}

fn pack_size(cols: u16, rows: u16) -> u32 {
    (u32::from(cols) << 16) | u32::from(rows)
}

fn unpack_size(size: u32) -> (u16, u16) {
    ((size >> 16) as u16, size as u16)
}

/// The editor's terminal (design §14).
///
/// Creating one puts the terminal in raw mode on the alternate screen with
/// bracketed paste and focus reporting, detects what the terminal supports,
/// and starts the input thread. Dropping it (or [`TtyFrontend::stop`])
/// undoes all of that.
pub struct TtyFrontend {
    terminal: PlatformTerminal,
    renderer: Renderer,
    /// The frame being written, kept to reuse its allocation.
    out: Vec<u8>,
    caps: TermCaps,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    /// An event taken off the channel by [`Frontend::input_pending`].
    lookahead: Option<Event>,
    shared: Arc<Shared>,
    waker: PlatformWaker,
    input: Option<JoinHandle<()>>,
    /// False once stopped.
    running: bool,
}

impl TtyFrontend {
    /// Takes over the terminal. Fails if there is no terminal (neither
    /// stdout nor `/dev/tty`) or another `TtyFrontend` exists.
    pub fn new() -> io::Result<TtyFrontend> {
        if IN_USE.swap(true, Ordering::SeqCst) {
            return Err(io::Error::other("the terminal already has a TtyFrontend"));
        }
        match TtyFrontend::start() {
            Ok(frontend) => Ok(frontend),
            Err(err) => {
                restore_terminal();
                IN_USE.store(false, Ordering::SeqCst);
                Err(err)
            }
        }
    }

    fn start() -> io::Result<TtyFrontend> {
        let mut terminal = PlatformTerminal::new()?;
        save_tty()?;
        let (cols, rows) = terminal
            .get_dimensions()
            .map(|s| (s.cols, s.rows))
            .unwrap_or((80, 24));
        // From here on, a panic or an error restores the terminal.
        KITTY.store(false, Ordering::SeqCst);
        ACTIVE.store(true, Ordering::SeqCst);
        // On a cold macOS launch the first keys can already be queued.
        // termina's TCSAFLUSH discards them along with any pending input.
        #[cfg(target_os = "macos")]
        {
            let saved = SAVED.get().unwrap();
            let mut raw = saved.termios.clone();
            raw.make_raw();
            termios::tcsetattr(&saved.fd, OptionalActions::Now, &raw)?;
        }
        #[cfg(not(target_os = "macos"))]
        terminal.enter_raw_mode()?;
        terminal.write_all(ENTER)?;
        terminal.write_all(QUERIES)?;
        terminal.flush()?;
        let reader = terminal.event_reader();
        let probe = probe_replies(&reader);
        if probe.kitty_keyboard {
            KITTY.store(true, Ordering::SeqCst);
            terminal.write_all(KITTY_PUSH)?;
            terminal.flush()?;
        }
        let caps = TermCaps {
            color_depth: detect_color_depth(),
            background: probe.background,
            synchronized_output: probe.synchronized_output,
            kitty_keyboard: probe.kitty_keyboard,
            styled_underlines: std::env::var("TERM")
                .is_ok_and(|t| crate::terminfo::styled_underlines(&t)),
        };

        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Shared {
            quit: Arc::new(AtomicBool::new(false)),
            closed: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            size: AtomicU32::new(pack_size(cols, rows)),
        });
        let waker = reader.waker();
        let input = {
            let tx = tx.clone();
            let shared = shared.clone();
            let kitty = caps.kitty_keyboard;
            thread::Builder::new()
                .name("noel-input".into())
                .spawn(move || input_loop(reader, tx, shared, kitty))?
        };
        Ok(TtyFrontend {
            terminal,
            renderer: Renderer::new(caps.synchronized_output),
            out: Vec::new(),
            caps,
            tx,
            rx,
            lookahead: None,
            shared,
            waker,
            input: Some(input),
            running: true,
        })
    }

    /// A sender for injecting events into the input stream, such as
    /// `Event::Signal` from the binary's signal-handling thread.
    pub fn event_sender(&self) -> Sender<Event> {
        self.tx.clone()
    }

    /// Restores the terminal and stops the input thread. After this, `poll`
    /// returns what was already queued and then [`Poll::Closed`], and
    /// drawing does nothing. Dropping the frontend calls this.
    pub fn stop(&mut self) {
        if !self.running {
            return;
        }
        self.running = false;
        restore_terminal();
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.closed.store(true, Ordering::SeqCst);
        let _ = self.waker.wake();
        if let Some(input) = self.input.take() {
            let _ = input.join();
        }
        IN_USE.store(false, Ordering::SeqCst);
    }

    /// Puts the terminal back in noel's mode after [`restore_terminal`]
    /// (from `suspend` or a panic hook). The next frame repaints everything.
    fn take_back(&mut self) -> io::Result<()> {
        KITTY.store(self.caps.kitty_keyboard, Ordering::SeqCst);
        ACTIVE.store(true, Ordering::SeqCst);
        self.renderer.invalidate();
        self.terminal.enter_raw_mode()?;
        self.terminal.write_all(ENTER)?;
        if self.caps.kitty_keyboard {
            self.terminal.write_all(KITTY_PUSH)?;
        }
        self.terminal.flush()?;
        // A resize while the process was stopped sent no SIGWINCH to it.
        if let Ok(size) = self.terminal.get_dimensions() {
            let packed = pack_size(size.cols, size.rows);
            if self.shared.size.swap(packed, Ordering::SeqCst) != packed {
                let _ = self.tx.send(Event::Resize {
                    cols: size.cols,
                    rows: size.rows,
                });
            }
        }
        Ok(())
    }

    fn write_now(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.terminal.write_all(bytes)?;
        self.terminal.flush()
    }
}

impl Drop for TtyFrontend {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Reads the replies to [`QUERIES`] until the DA1 reply or the timeout.
/// Only escape sequences are read; keys typed meanwhile stay queued in the
/// reader for the input thread.
fn probe_replies(reader: &EventReader) -> Probe {
    let deadline = Instant::now() + PROBE_TIMEOUT;
    let is_reply = |event: &termina::Event| event.is_escape();
    let mut probe = Probe::default();
    while !probe.done {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || !matches!(reader.poll(Some(left), is_reply), Ok(true)) {
            break;
        }
        match reader.read(is_reply) {
            Ok(event) => {
                probe.feed(&event);
            }
            Err(_) => break,
        }
    }
    probe
}

/// The input thread: blocks on termina's reader and sends events to the
/// main thread (design §21).
fn input_loop(reader: EventReader, tx: Sender<Event>, shared: Arc<Shared>, kitty: bool) {
    while !shared.stop.load(Ordering::SeqCst) {
        match reader.read(|_| true) {
            Ok(event) => {
                if let termina::Event::WindowResized(size) = &event {
                    let packed = pack_size(size.cols, size.rows);
                    shared.size.store(packed, Ordering::SeqCst);
                }
                let Some(event) = translate_event(event, kitty) else {
                    continue;
                };
                // Set before the key is delivered, so a command running
                // when C-g arrives sees it (design §11.6).
                if event == Event::Key(QUIT_KEY) {
                    shared.quit.store(true, Ordering::SeqCst);
                }
                if tx.send(event).is_err() {
                    break;
                }
            }
            // The waker, from `stop`.
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => {
                // The terminal hung up, which to the editor is a SIGHUP:
                // auto-save and exit. `closed` first, so `poll` cannot block
                // after the last event.
                shared.closed.store(true, Ordering::SeqCst);
                let _ = tx.send(Event::Signal(Signal::Hup));
                break;
            }
            // EIO from reading the terminal while in the background, or
            // something transient. Don't spin.
            Err(_) => thread::sleep(INPUT_RETRY),
        }
    }
}

/// Whether stopping the process hands the terminal to a job-control shell
/// that can continue it: the parent is in another process group of the
/// same session. Otherwise (noel is the session leader, as under `xterm
/// -e`, or the parent shell has no job control) nothing would ever continue
/// it and the terminal would hang. A SIGTSTP would be discarded in that
/// case; a SIGSTOP is not.
fn can_suspend() -> bool {
    use rustix::process::{getpgid, getpgrp, getppid, getsid};
    let Some(parent) = getppid() else {
        return false;
    };
    match (getpgid(Some(parent)), getsid(Some(parent)), getsid(None)) {
        (Ok(parent_group), Ok(parent_session), Ok(session)) => {
            parent_group != getpgrp() && parent_session == session
        }
        _ => false,
    }
}

impl Frontend for TtyFrontend {
    fn waker(&self) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
        let tx = self.tx.clone();
        Some(std::sync::Arc::new(move || {
            let _ = tx.send(Event::Wake);
        }))
    }

    fn poll(&mut self, deadline: Option<Instant>) -> Poll {
        if let Some(event) = self.lookahead.take() {
            return Poll::Event(event);
        }
        if self.shared.closed.load(Ordering::SeqCst) {
            return match self.rx.try_recv() {
                Ok(event) => Poll::Event(event),
                Err(_) => Poll::Closed,
            };
        }
        match deadline {
            None => match self.rx.recv() {
                Ok(event) => Poll::Event(event),
                Err(_) => Poll::Closed,
            },
            Some(deadline) => {
                let timeout = deadline.saturating_duration_since(Instant::now());
                match self.rx.recv_timeout(timeout) {
                    Ok(event) => Poll::Event(event),
                    Err(RecvTimeoutError::Timeout) => Poll::Timeout,
                    Err(RecvTimeoutError::Disconnected) => Poll::Closed,
                }
            }
        }
    }

    fn input_pending(&mut self) -> bool {
        if self.lookahead.is_none() {
            self.lookahead = self.rx.try_recv().ok();
        }
        self.lookahead.is_some()
    }

    fn draw(&mut self, grid: &Grid, full: bool) {
        if !self.running {
            return;
        }
        if !ACTIVE.load(Ordering::SeqCst) {
            // Restored behind our back: the panic hook ran for a panic the
            // editor caught. Take the terminal back.
            if self.take_back().is_err() {
                return;
            }
        }
        let mut out = std::mem::take(&mut self.out);
        out.clear();
        self.renderer.render(grid, full, &mut out);
        if !out.is_empty() && self.write_now(&out).is_err() {
            self.renderer.invalidate();
        }
        self.out = out;
    }

    fn bell(&mut self) {
        if self.running {
            let _ = self.write_now(b"\x07");
        }
    }

    fn copy_to_clipboard(&mut self, text: &str) {
        let base64_len = text.len().div_ceil(3) * 4;
        if !self.running || base64_len > MAX_OSC52_BASE64 {
            return;
        }
        // `OSC 52 ; c ; <base64> ST`; termina does the encoding.
        let osc = Osc::SetSelection(Selection::CLIPBOARD, text).to_string();
        let _ = self.write_now(osc.as_bytes());
    }

    fn suspend(&mut self) {
        if !self.running || !can_suspend() {
            return;
        }
        restore_terminal();
        // SIGSTOP rather than SIGTSTP: the binary may catch SIGTSTP to
        // deliver it as `Signal::Tstp`, and SIGSTOP cannot be caught. The
        // call returns once the shell continues the process.
        let _ =
            rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::STOP);
        let _ = self.take_back();
    }

    fn size(&self) -> (u16, u16) {
        unpack_size(self.shared.size.load(Ordering::SeqCst))
    }

    fn caps(&self) -> TermCaps {
        self.caps.clone()
    }

    fn take_quit(&mut self) -> bool {
        self.shared.quit.swap(false, Ordering::SeqCst)
    }

    fn quit_flag(&self) -> Option<Arc<AtomicBool>> {
        Some(self.shared.quit.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_pack() {
        assert_eq!(unpack_size(pack_size(0, 0)), (0, 0));
        assert_eq!(unpack_size(pack_size(80, 24)), (80, 24));
        assert_eq!(unpack_size(pack_size(u16::MAX, 1)), (u16::MAX, 1));
    }

    #[test]
    fn osc52() {
        assert_eq!(
            Osc::SetSelection(Selection::CLIPBOARD, "copied text").to_string(),
            "\x1b]52;c;Y29waWVkIHRleHQ=\x1b\\"
        );
        assert_eq!(
            Osc::SetSelection(Selection::CLIPBOARD, "é").to_string(),
            "\x1b]52;c;w6k=\x1b\\"
        );
    }

    #[test]
    fn restore_without_a_terminal_is_harmless() {
        // Nothing was set up, so there is nothing to undo; calling it twice
        // is fine too.
        restore_terminal();
        restore_terminal();
    }
}
