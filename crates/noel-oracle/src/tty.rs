//! The terminal oracle's runner (design §24.5): run a case in a program
//! (normally `emacs -nw`) inside a pseudo-terminal, type its keys, and
//! capture the screen with the `vt100` terminal emulator.
//!
//! Each case runs in a fresh directory `/tmp/noel-oracle-tty-*/home`
//! holding the case's files. That directory is both the program's working
//! directory and its `$HOME`, so Emacs abbreviates it to `~/` in file
//! prompts and the screen doesn't depend on where the case ran. The rest of
//! the environment is fixed too: `TERM=xterm-256color`, `LANG` and `LC_ALL`
//! `C.UTF-8`, and a minimal `PATH`.
//!
//! Emacs is started as `emacs -nw -Q --init-directory=ROOT/emacs.d -l
//! harness-tty.el`, with `tests/oracle-tty/early-load-path` first in
//! `EMACSLOADPATH` to turn off native compilation before startup loads any
//! Lisp. While Emacs initializes the terminal it asks for the terminal's
//! version (secondary DA, primary DA, XTVERSION) and waits up to
//! `xterm-query-timeout` for answers; the runner answers like an old xterm
//! (version 95), which makes Emacs skip its other optional queries. The
//! harness then prints a private OSC sequence every time Emacs is idle.
//! After each key the runner waits for that signal, so the screen is
//! captured only after redisplay has finished. Other programs (`--program`)
//! don't send it; for them the runner waits until output has been quiet
//! for [`RunOptions::quiet`].

use std::ffi::OsString;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, poll};
use rustix::fs::{Mode, OFlags};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};

use crate::Case;
use crate::kbd::{TermKey, parse_keys};
use crate::screen::{AttrRun, TtyExpected, mask_screen, screen_text};

pub mod startup;

/// What [`run_case`] drives.
#[derive(Clone, Debug)]
pub enum Program {
    /// `EMACS -nw -Q -l HARNESS`, with the case's file and point passed in
    /// the environment (see `harness-tty.el`).
    Emacs { emacs: PathBuf, harness: PathBuf },
    /// `PROGRAM [+LINE:COL FILE]`, for end-to-end tests of other editors.
    Other(PathBuf),
}

#[derive(Clone, Debug)]
pub struct RunOptions {
    pub program: Program,
    /// How long output must be quiet before the screen counts as settled:
    /// after Emacs's idle signal, or on its own for other programs.
    pub quiet: Duration,
    /// How long output must be quiet after the last key, before capture.
    pub final_quiet: Duration,
    /// How long to wait for the program to settle after starting or after
    /// one key before giving up.
    pub key_timeout: Duration,
    /// Keep the case directory (and print where it is) instead of deleting
    /// it.
    pub keep_dir: bool,
}

impl RunOptions {
    pub fn emacs(emacs: PathBuf, harness: PathBuf) -> RunOptions {
        RunOptions {
            program: Program::Emacs { emacs, harness },
            quiet: Duration::from_millis(30),
            final_quiet: Duration::from_millis(300),
            key_timeout: Duration::from_secs(15),
            keep_dir: false,
        }
    }

    pub fn other(program: PathBuf) -> RunOptions {
        RunOptions {
            program: Program::Other(program),
            quiet: Duration::from_millis(150),
            final_quiet: Duration::from_millis(500),
            key_timeout: Duration::from_secs(15),
            keep_dir: false,
        }
    }
}

/// The screen after a case's last key.
#[derive(Clone, Debug)]
pub struct Capture {
    /// Each row's text with trailing whitespace removed and wide
    /// characters once, not yet masked.
    pub rows: Vec<String>,
    /// `(col, row)`, 0-based.
    pub cursor: (u16, u16),
    pub attrs: Vec<AttrRun>,
    /// Everything the program wrote, for debugging.
    pub raw: Vec<u8>,
}

impl Capture {
    /// The capture as an expectation, with the clock and load average
    /// masked.
    pub fn expected(&self) -> TtyExpected {
        TtyExpected {
            screen: mask_screen(&screen_text(&self.rows)),
            cursor: self.cursor,
            attrs: self.attrs.clone(),
        }
    }
}

#[derive(Debug)]
pub enum RunError {
    Case(String),
    Io(io::Error),
    /// The program didn't settle in time. Holds the screen at that point.
    Timeout {
        what: String,
        screen: String,
    },
    /// The program exited before the capture.
    Exited {
        what: String,
        screen: String,
    },
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Case(m) => f.write_str(m),
            RunError::Io(e) => write!(f, "{e}"),
            RunError::Timeout { what, screen } => {
                write!(f, "timed out {what}; the screen was:\n{screen}")
            }
            RunError::Exited { what, screen } => {
                write!(f, "the program exited {what}; the screen was:\n{screen}")
            }
        }
    }
}

impl std::error::Error for RunError {}

impl From<io::Error> for RunError {
    fn from(e: io::Error) -> RunError {
        RunError::Io(e)
    }
}

impl From<rustix::io::Errno> for RunError {
    fn from(e: rustix::io::Errno) -> RunError {
        RunError::Io(e.into())
    }
}

/// Runs `case` and captures the screen after its last key.
pub fn run_case(case: &Case, opts: &RunOptions) -> Result<Capture, RunError> {
    let (cols, rows) = case
        .size
        .ok_or_else(|| RunError::Case(format!("{}: no `--- size` section", case.name)))?;
    let keys = parse_keys(&case.keys).map_err(|e| RunError::Case(format!("{}: {e}", case.name)))?;
    let dir = CaseDir::create(case)?;
    let result = run_in(case, opts, &dir, cols, rows, &keys);
    if opts.keep_dir {
        eprintln!("{}: kept {}", case.name, dir.root.display());
        std::mem::forget(dir);
    }
    result
}

fn run_in(
    case: &Case,
    opts: &RunOptions,
    dir: &CaseDir,
    cols: u16,
    rows: u16,
    keys: &[TermKey],
) -> Result<Capture, RunError> {
    let home = dir.home();
    let new_command = |program: &Path| terminal_command(program, &home);
    let cmd = match &opts.program {
        Program::Emacs { emacs, harness } => {
            let mut cmd = new_command(emacs);
            // Emacs creates its init directory at startup; keep it out of
            // $HOME, where file name completion would list it.
            let mut init_dir = OsString::from("--init-directory=");
            init_dir.push(dir.root.join("emacs.d"));
            cmd.args(["-nw", "-Q"]).arg(init_dir).arg("-l").arg(harness);
            // See early-load-path/subdirs.el. The trailing `:` keeps the
            // default load path.
            let mut load_path = harness.with_file_name("early-load-path").into_os_string();
            load_path.push(":");
            cmd.env("EMACSLOADPATH", load_path);
            // Grammars for the oracle Emacs's own tree-sitter modes.
            if let Some(g) = std::env::var_os("NOEL_EMACS_GRAMMARS") {
                cmd.env("NOEL_EMACS_GRAMMARS", g);
            }
            if let Some(f) = case.files.first() {
                cmd.env("NOEL_ORACLE_FILE", &f.path);
                if let Some(p) = case.point_char() {
                    cmd.env("NOEL_ORACLE_POINT", p.to_string());
                }
                if let Some(m) = case.mark_char() {
                    cmd.env("NOEL_ORACLE_MARK", m.to_string());
                }
                if !case.settings.is_empty() {
                    let lines: Vec<String> = case
                        .settings
                        .iter()
                        .map(|(n, v)| format!("{n} {v}"))
                        .collect();
                    cmd.env("NOEL_ORACLE_SETTINGS", lines.join("\n"));
                }
                if let Some(mode) = &case.mode {
                    cmd.env("NOEL_ORACLE_MODE", mode);
                    // $HOME is the case's directory: name the author's
                    // Lisp directory from the real one.
                    if let Some(home) = std::env::var_os("HOME") {
                        let lisp = PathBuf::from(home).join(".emacs.d/lisp");
                        cmd.env("NOEL_ORACLE_LISP", lisp);
                    }
                }
                if let Some(script) = &case.server {
                    let script_path = dir.root.join("script.json");
                    std::fs::write(&script_path, script)?;
                    cmd.env("NOEL_ORACLE_SERVER", script_path);
                    if let Some(fake) = std::env::var_os("NOEL_FAKE_LSP") {
                        cmd.env("NOEL_FAKE_LSP", fake);
                    }
                }
            }
            cmd
        }
        Program::Other(program) => {
            let mut cmd = new_command(program);
            if let Some(f) = case.files.first() {
                let (line, col) = line_col(&f.contents, case.point.unwrap_or(0));
                cmd.arg(format!("+{line}:{col}")).arg(&f.path);
            }
            cmd
        }
    };
    let wait_for_idle = matches!(opts.program, Program::Emacs { .. });
    let mut term = Term::spawn(cmd, cols, rows)?;
    let result = (|| {
        term.settle(wait_for_idle, opts.quiet, opts.key_timeout, "starting")?;
        let last = keys.len();
        for (i, key) in keys.iter().enumerate() {
            term.write(&key.bytes(term.parser.screen().application_cursor()))?;
            let quiet = if i + 1 == last {
                opts.final_quiet
            } else {
                opts.quiet
            };
            let what = format!("after key {} ({})", i + 1, key.name);
            term.settle(wait_for_idle, quiet, opts.key_timeout, &what)?;
        }
        if last == 0 {
            term.settle(false, opts.final_quiet, opts.key_timeout, "at the end")?;
        }
        Ok(term.capture())
    })();
    term.kill();
    result
}

fn terminal_command(program: &Path, home: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.current_dir(home)
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", home)
        .env("TERM", "xterm-256color")
        .env("LANG", "C.UTF-8")
        .env("LC_ALL", "C.UTF-8");
    cmd
}

/// 1-based line and column of byte offset `at`, for `+LINE:COL`.
fn line_col(text: &str, at: usize) -> (usize, usize) {
    let before = &text[..at];
    let line = before.matches('\n').count() + 1;
    // +LINE:COL moves to a display column. The Emacs harness uses
    // goto-char instead, so count the cells before the same character.
    use unicode_segmentation::UnicodeSegmentation;
    use unicode_width::UnicodeWidthStr;
    let col = before
        .rsplit('\n')
        .next()
        .unwrap_or("")
        .graphemes(true)
        .fold(0, |col, g| {
            col + match g {
                "\t" => 8 - col % 8,
                _ if g.len() == 1 && g.as_bytes()[0].is_ascii_control() => 2,
                _ => g.width(),
            }
        })
        + 1;
    (line, col)
}

/// The OSC sequence `harness-tty.el` prints whenever Emacs is idle.
const IDLE_MARK: &[u8] = b"\x1b]5379;noel-oracle-idle\x07";

/// Terminal queries Emacs's `term/xterm.el` sends, and the answers of an
/// old xterm.
const ANSWERS: &[(&[u8], &[u8])] = &[
    // Secondary DA: xterm version 95, too old for modifyOtherKeys, OSC 52
    // and the background-color query.
    (b"\x1b[>0c", b"\x1b[>0;95;0c"),
    (b"\x1b[>c", b"\x1b[>0;95;0c"),
    // Primary DA: a VT100 with AVO, without OSC 52.
    (b"\x1b[c", b"\x1b[?1;2c"),
    (b"\x1b[0c", b"\x1b[?1;2c"),
    // XTVERSION: not one of the terminals that get xterm-mouse-mode.
    (b"\x1b[>0q", b"\x1bP>|XTerm(95)\x1b\\"),
    (b"\x1b[>q", b"\x1bP>|XTerm(95)\x1b\\"),
    // Background and foreground colors.
    (b"\x1b]11;?\x1b\\", b"\x1b]11;rgb:0000/0000/0000\x1b\\"),
    (b"\x1b]10;?\x1b\\", b"\x1b]10;rgb:ffff/ffff/ffff\x1b\\"),
];

struct Term {
    master: OwnedFd,
    child: Child,
    parser: vt100::Parser,
    raw: Vec<u8>,
    /// Where scanning for queries and idle marks resumes in `raw`.
    scanned: usize,
    idles: usize,
    last_output: Instant,
    exited: bool,
    /// Answer the Kitty keyboard capability probe in direct PTY tests.
    kitty: bool,
}

impl Term {
    fn spawn(mut cmd: Command, cols: u16, rows: u16) -> Result<Term, RunError> {
        #[cfg(not(target_os = "macos"))]
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC)?;
        #[cfg(target_os = "macos")]
        let master = {
            // macOS's posix_openpt only accepts RDWR and NOCTTY.
            let fd = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
            rustix::io::fcntl_setfd(&fd, rustix::io::FdFlags::CLOEXEC)?;
            fd
        };
        grantpt(&master)?;
        unlockpt(&master)?;
        let name = ptsname(&master, Vec::new())?;
        let slave = rustix::fs::open(
            name.as_c_str(),
            OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        tcsetwinsize(
            &slave,
            Winsize {
                ws_row: rows,
                ws_col: cols,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )?;
        cmd.stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        // SAFETY: setsid and ioctl are async-signal-safe system calls, and
        // the closure allocates nothing.
        unsafe {
            cmd.pre_exec(|| {
                rustix::process::setsid()?;
                rustix::process::ioctl_tiocsctty(rustix::stdio::stdin())?;
                Ok(())
            });
        }
        let child = cmd.spawn()?;
        // `cmd` holds the parent's copies of the slave; close them so a
        // read on the master fails once the child is gone.
        drop(cmd);
        Ok(Term {
            master,
            child,
            parser: vt100::Parser::new(rows, cols, 0),
            raw: Vec::new(),
            scanned: 0,
            idles: 0,
            last_output: Instant::now(),
            exited: false,
            kitty: false,
        })
    }

    fn write(&mut self, mut bytes: &[u8]) -> Result<(), RunError> {
        while !bytes.is_empty() {
            let n = rustix::io::write(&self.master, bytes)?;
            bytes = &bytes[n..];
        }
        Ok(())
    }

    /// Reads whatever output arrives within `timeout`.
    fn pump(&mut self, timeout: Duration) -> Result<(), RunError> {
        if self.exited {
            std::thread::sleep(timeout);
            return Ok(());
        }
        let ts = rustix::event::Timespec::try_from(timeout).unwrap_or(rustix::event::Timespec {
            tv_sec: 1,
            tv_nsec: 0,
        });
        let mut fds = [PollFd::new(&self.master, PollFlags::IN)];
        match poll(&mut fds, Some(&ts)) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => return Ok(()),
            Err(e) => return Err(e.into()),
        }
        let mut buf = [0u8; 65536];
        match rustix::io::read(self.master.as_fd(), &mut buf) {
            Ok(0) | Err(rustix::io::Errno::IO) => self.exited = true,
            Ok(n) => {
                self.parser.process(&buf[..n]);
                self.raw.extend_from_slice(&buf[..n]);
                self.last_output = Instant::now();
                self.scan()?;
            }
            Err(rustix::io::Errno::INTR | rustix::io::Errno::AGAIN) => {}
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    /// Answers terminal queries and counts idle marks in new output.
    fn scan(&mut self) -> Result<(), RunError> {
        let mut i = self.scanned;
        let mut answers: Vec<&[u8]> = Vec::new();
        'outer: while i < self.raw.len() {
            if self.raw[i] != 0x1b {
                i += 1;
                continue;
            }
            let rest = &self.raw[i..];
            // Emacs pushes flags before querying them. Noel probes first.
            let kitty = self.kitty.then(|| {
                let flags: &[u8] = if self.raw[..i].ends_with(b"\x1b[>29u") {
                    b"\x1b[?29u"
                } else {
                    b"\x1b[?0u"
                };
                (&b"\x1b[?u"[..], Some(flags))
            });
            let patterns = ANSWERS
                .iter()
                .map(|(q, a)| (*q, Some(*a)))
                .chain(kitty)
                .chain([(IDLE_MARK, None)]);
            for (pattern, answer) in patterns {
                if rest.starts_with(pattern) {
                    match answer {
                        Some(a) => answers.push(a),
                        None => self.idles += 1,
                    }
                    i += pattern.len();
                    continue 'outer;
                }
                if pattern.starts_with(rest) {
                    // Possibly a sequence split across reads.
                    break 'outer;
                }
            }
            i += 1;
        }
        self.scanned = i;
        for a in answers {
            self.write(a)?;
        }
        Ok(())
    }

    /// Waits until the screen has settled: for Emacs, until it has said it
    /// is idle (`wait_for_idle`) and output has then been quiet for
    /// `quiet`; for other programs, until output has been quiet for
    /// `quiet`.
    fn settle(
        &mut self,
        wait_for_idle: bool,
        quiet: Duration,
        timeout: Duration,
        what: &str,
    ) -> Result<(), RunError> {
        let start = Instant::now();
        let idles = self.idles;
        let tick = Duration::from_millis(5);
        loop {
            self.pump(tick)?;
            if self.exited {
                return Err(RunError::Exited {
                    what: what.to_string(),
                    screen: screen_text(&self.capture().rows),
                });
            }
            // A slow exec (notably on a cold macOS build) can outlast
            // the quiet interval. Don't type into a still-cooked terminal
            // before the program has written anything.
            let idle = if wait_for_idle {
                self.idles > idles
            } else {
                !self.raw.is_empty()
            };
            if idle && self.last_output.elapsed() >= quiet && start.elapsed() >= quiet {
                return Ok(());
            }
            if start.elapsed() > timeout {
                return Err(RunError::Timeout {
                    what: what.to_string(),
                    screen: screen_text(&self.capture().rows),
                });
            }
        }
    }

    fn capture(&self) -> Capture {
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        let mut text = Vec::new();
        let mut attrs = Vec::new();
        for row in 0..rows {
            let mut s = String::new();
            let mut run: Option<AttrRun> = None;
            for col in 0..cols {
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    if let Some(r) = &mut run {
                        r.end = col;
                    }
                    continue;
                }
                if cell.has_contents() {
                    s.push_str(cell.contents());
                } else {
                    s.push(' ');
                }
                let a = cell_attrs(cell);
                match &mut run {
                    Some(r) if r.attrs == a && r.end + 1 == col => r.end = col,
                    _ => {
                        if let Some(r) = run.take() {
                            attrs.push(r);
                        }
                        if !a.is_empty() {
                            run = Some(AttrRun {
                                row,
                                start: col,
                                end: col,
                                attrs: a,
                            });
                        }
                    }
                }
            }
            attrs.extend(run);
            text.push(s.trim_end().to_string());
        }
        let (crow, ccol) = screen.cursor_position();
        Capture {
            rows: text,
            cursor: (ccol, crow),
            attrs,
            raw: self.raw.clone(),
        }
    }

    fn kill(&mut self) {
        let pid = rustix::process::Pid::from_child(&self.child);
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A cell's display attributes as the `--- attrs` section writes them, or
/// an empty string for the defaults.
fn cell_attrs(cell: &vt100::Cell) -> String {
    let mut parts: Vec<String> = Vec::new();
    let color = |c: vt100::Color| match c {
        vt100::Color::Default => None,
        vt100::Color::Idx(i) => Some(i.to_string()),
        vt100::Color::Rgb(r, g, b) => Some(format!("#{r:02x}{g:02x}{b:02x}")),
    };
    if let Some(c) = color(cell.fgcolor()) {
        parts.push(format!("fg={c}"));
    }
    if let Some(c) = color(cell.bgcolor()) {
        parts.push(format!("bg={c}"));
    }
    for (on, name) in [
        (cell.bold(), "bold"),
        (cell.dim(), "dim"),
        (cell.italic(), "italic"),
        (cell.underline(), "underline"),
        (cell.inverse(), "inverse"),
    ] {
        if on {
            parts.push(name.to_string());
        }
    }
    parts.join(" ")
}

/// A case's temporary directory, removed when dropped. The case's files
/// are in `ROOT/home`, which is also `$HOME` and the working directory.
struct CaseDir {
    root: PathBuf,
}

impl CaseDir {
    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn create(case: &Case) -> Result<CaseDir, RunError> {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let root = loop {
            let p = PathBuf::from(format!(
                "/tmp/noel-oracle-tty-{}-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed),
                case.name
            ));
            match std::fs::create_dir(&p) {
                Ok(()) => break p,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        };
        let dir = CaseDir { root };
        std::fs::create_dir(dir.home())?;
        for f in &case.files {
            let p = dir.home().join(&f.path);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&p, &f.contents)?;
        }
        Ok(dir)
    }
}

impl Drop for CaseDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_col_counts_display_cells() {
        for (s, col) in [
            ("café ö", 7),
            ("ctl \x01 \x0c", 10),
            ("a\t界", 11),
            ("👨‍👩‍👦", 3),
        ] {
            assert_eq!(line_col(s, s.len()), (1, col));
        }
        assert_eq!(line_col("ab\ncé\nd", 0), (1, 1));
        assert_eq!(line_col("ab\ncé\nd", 2), (1, 3));
        assert_eq!(line_col("ab\ncé\nd", 6), (2, 3));
        assert_eq!(line_col("ab\ncé\nd", 7), (3, 1));
    }
}
