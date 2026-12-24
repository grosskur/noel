//! Exercise stock terminal sessions without loading the oracle's Lisp
//! harness, overriding a major mode or changing either editor's defaults.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use rustix::termios::{Winsize, tcsetwinsize};

use super::{Capture, CaseDir, RunError, Term, terminal_command};
use crate::{Case, screen_text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    Xterm,
    Kitty,
}

/// The two stock screens and the results after a real paste and resize.
pub struct Startup {
    pub empty: Capture,
    pub file: Capture,
    pub resized: Capture,
    pub prompt: String,
    pub saved: String,
}

const TIMEOUT: Duration = Duration::from_secs(10);

/// Drive the same command line, PTY and input protocol in both editors.
/// C-z needs a shell parent in the same session for POSIX job control.
pub fn run(exe: &Path, keyboard: Keyboard) -> Result<Startup, RunError> {
    let case = Case::parse(
        "startup",
        "--- file sample.py\nvalue = 7\n--- file resume.txt\nresume me\n",
    )
    .map_err(|e| RunError::Case(e.to_string()))?;
    let dir = CaseDir::create(&case)?;
    let home = dir.home();
    let editor = || {
        let mut cmd = terminal_command(exe, &home);
        cmd.args(["-nw", "-Q"]);
        cmd
    };
    let empty = session(editor(), keyboard, |t| {
        let screen = t.wait_for("starting without a file", |s| {
            s.rows[22].contains("*scratch*") || s.rows[22].contains("*GNU Emacs*")
        })?;
        t.control("xc")?;
        Ok(screen)
    })?;
    let mut cmd = editor();
    cmd.arg("sample.py");
    let (file, resized, prompt) = session(cmd, keyboard, |t| {
        let file = t.wait_for("opening sample.py", |s| {
            s.rows[22].contains("sample.py") && s.rows[22].contains("Python")
        })?;
        t.write("\x1b[200~alpha\rβ\x1b[201~".as_bytes())?;
        t.wait_for("pasting two lines", |s| {
            s.rows.iter().any(|r| r == "βvalue = 7") && s.cursor.0 == 1
        })?;
        t.control("a")?;
        t.wait_for("typing C-a", |s| s.cursor.0 == 0)?;
        tcsetwinsize(
            &t.master,
            Winsize {
                ws_row: 30,
                ws_col: 150,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )?;
        t.parser.screen_mut().set_size(30, 150);
        let resized = t.wait_for("resizing to 150x30", |s| {
            s.rows[28].contains("sample.py") && s.rows[28].contains("Python")
        })?;
        t.control("xc")?;
        let save = t.wait_for("quitting with unsaved work", |s| {
            s.rows[29].contains("Save file") && s.rows[29].contains("sample.py")
        })?;
        t.write(b"y")?;
        Ok((
            file,
            resized,
            save.rows[29].replace(home.to_string_lossy().as_ref(), "~"),
        ))
    })?;
    let saved = std::fs::read_to_string(home.join("sample.py"))?;

    let mut shell = terminal_command(Path::new("/bin/sh"), &home);
    shell.arg("-i").env("PS1", "job> ").env("EDITOR", exe);
    session(shell, keyboard, |t| {
        t.wait_for("starting the shell", |s| s.rows[0] == "job>")?;
        t.write(b"\"$EDITOR\" -nw -Q resume.txt\r")?;
        t.wait_for("opening resume.txt", |s| s.rows[22].contains("resume.txt"))?;
        t.control("z")?;
        t.wait_for("suspending with C-z", |s| {
            s.rows
                .iter()
                .any(|r| r.contains("Stopped") || r.contains("Suspended"))
                && s.rows.iter().any(|r| r == "job>")
        })?;
        t.write(b"fg\r")?;
        t.wait_for("resuming with fg", |s| {
            s.rows[22].contains("resume.txt") && s.rows.iter().any(|r| r == "resume me")
        })?;
        t.control("f")?;
        t.wait_for("moving after resume", |s| s.cursor.0 == 1)?;
        t.control("xc")?;
        t.wait_for("returning to the shell", |s| {
            s.rows[usize::from(s.cursor.1)] == "job>"
        })?;
        t.write(b"exit\r")
    })?;
    Ok(Startup {
        empty,
        file,
        resized,
        prompt,
        saved,
    })
}

fn session<T>(
    command: Command,
    keyboard: Keyboard,
    steps: impl FnOnce(&mut Term) -> Result<T, RunError>,
) -> Result<T, RunError> {
    let mut term = Term::spawn(command, 80, 24)?;
    term.kitty = keyboard == Keyboard::Kitty;
    let outcome = steps(&mut term).and_then(|result| {
        let start = Instant::now();
        while start.elapsed() < TIMEOUT {
            term.pump(Duration::from_millis(10))?;
            if let Some(status) = term.child.try_wait()? {
                if status.success() {
                    return Ok(result);
                }
                return Err(RunError::Exited {
                    what: status.to_string(),
                    screen: screen_text(&term.capture().rows),
                });
            }
        }
        Err(RunError::Timeout {
            what: "waiting for a clean exit".into(),
            screen: screen_text(&term.capture().rows),
        })
    });
    if outcome.is_err() {
        term.kill();
    }
    outcome
}

impl Term {
    /// Send Control letters in the negotiated wire encoding.
    fn control(&mut self, keys: &str) -> Result<(), RunError> {
        for key in keys.bytes() {
            if self.kitty {
                self.write(format!("\x1b[{key};5u").as_bytes())?;
            } else {
                self.write(&[key & 0x1f])?;
            }
        }
        Ok(())
    }

    /// Wait for the expected state rather than sleeping through a fixed
    /// startup interval, which can be too short on a cold build.
    fn wait_for(
        &mut self,
        what: &str,
        ready: impl Fn(&Capture) -> bool,
    ) -> Result<Capture, RunError> {
        let start = Instant::now();
        loop {
            self.pump(Duration::from_millis(10))?;
            if self.exited || start.elapsed() >= TIMEOUT {
                let what = what.to_string();
                let screen = screen_text(&self.capture().rows);
                return Err(if self.exited {
                    RunError::Exited { what, screen }
                } else {
                    RunError::Timeout { what, screen }
                });
            }
            if self.last_output.elapsed() >= Duration::from_millis(30) {
                let screen = self.capture();
                if ready(&screen) {
                    return Ok(screen);
                }
            }
        }
    }
}

/// Process startup and the latency of a key through terminal output.
pub struct Timing {
    pub startup: Duration,
    pub frames: Vec<Duration>,
    /// Resident bytes at the first frame, and the high water mark
    /// through the last key, before saving.
    pub resident_bytes: Option<u64>,
    pub peak_bytes: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Editor {
    Noel,
    Emacs,
    Helix,
}

fn memory(pid: u32, field: &str) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    status.lines().find_map(|line| {
        let kib = line.strip_prefix(field)?.split_whitespace().next()?;
        Some(kib.parse::<u64>().ok()? * 1024)
    })
}

pub fn measure(exe: &Path, file: &str, contents: &str) -> Result<Timing, RunError> {
    measure_editor(Editor::Noel, exe, file, contents, 0, 100)
}

/// Alternate insert and delete on the first line. Each key must change
/// the text on the grid and move the cursor to the expected cell.
pub fn measure_editor(
    editor: Editor,
    exe: &Path,
    file: &str,
    contents: &str,
    at: u16,
    pairs: usize,
) -> Result<Timing, RunError> {
    assert_eq!(Path::new(file).file_name(), Some(file.as_ref()));
    let case = Case::parse("latency", "").map_err(|e| RunError::Case(e.to_string()))?;
    let dir = CaseDir::create(&case)?;
    let home = dir.home();
    let path = home.join(file);
    std::fs::write(&path, contents)?;
    let byte = usize::from(at);
    assert!(
        contents.as_bytes()[..=byte]
            .iter()
            .all(|c| c.is_ascii_graphic() || *c == b' ')
    );
    let first = &contents[..1];
    let original = &contents[byte..=byte];
    assert_ne!(original, "x");
    let mut cmd = terminal_command(exe, &home);
    if editor != Editor::Helix {
        cmd.args(["-nw", "-Q"]);
    }
    cmd.arg(file);
    let start = Instant::now();
    let timing = session(cmd, Keyboard::Xterm, |t| {
        // Stock Emacs has a menu row. Helix draws its own cursor
        // after a gutter whose width depends on the line count.
        let row = u16::from(editor == Editor::Emacs);
        let frame = |s: &vt100::Screen| {
            s.alternate_screen() && s.hide_cursor() == (editor == Editor::Helix)
        };
        t.wait_for_frame("opening the file", |s| {
            let (y, x) = s.cursor_position();
            frame(s)
                && y == row
                && (x == 0 || editor == Editor::Helix)
                && s.cell(y, x).is_some_and(|c| c.contents() == first)
                && s.rows(0, 80).nth(22).is_some_and(|r| r.contains(file))
        })?;
        let startup = start.elapsed();
        let resident_bytes = memory(t.child.id(), "VmRSS:");
        let mut col = t.parser.screen().cursor_position().1;
        if editor == Editor::Helix {
            t.write(b"i")?;
            t.wait_for_frame("entering insert mode", |s| {
                s.rows(0, 80).nth(22).is_some_and(|r| r.contains("INS"))
            })?;
        }
        for _ in 0..at {
            t.write(b"\x1b[C")?;
            col += 1;
            t.wait_for_frame("moving to the edit", |s| {
                frame(s) && s.cursor_position() == (row, col)
            })?;
        }
        let mut frames = Vec::with_capacity(pairs * 2);
        for _ in 0..pairs {
            for (key, offset, cell) in [(b'x', 1, "x"), (0x7f, 0, original)] {
                let press = Instant::now();
                t.write(&[key])?;
                t.wait_for_frame("drawing an edit", |s| {
                    frame(s)
                        && s.cursor_position() == (row, col + offset)
                        && s.cell(row, col).is_some_and(|c| c.contents() == cell)
                })?;
                frames.push(press.elapsed());
            }
        }
        let peak_bytes = memory(t.child.id(), "VmHWM:");
        // A final, untimed change proves the editor actually saved.
        t.write(b"Z")?;
        if editor == Editor::Helix {
            t.write(b"\x1b")?;
            t.wait_for_frame("leaving insert mode", |s| {
                s.rows(0, 80).nth(22).is_some_and(|r| r.contains("NOR"))
            })?;
            t.write(b":wq\r")?;
        } else {
            t.control("xsxc")?;
        }
        Ok(Timing {
            startup,
            frames,
            resident_bytes,
            peak_bytes,
        })
    })?;
    let saved = std::fs::read(&path)?;
    if saved.get(byte) != Some(&b'Z')
        || saved[..byte] != contents.as_bytes()[..byte]
        || saved[byte + 1..] != contents.as_bytes()[byte..]
    {
        return Err(RunError::Case(format!(
            "incorrect saved contents for {file}"
        )));
    }
    Ok(timing)
}

impl Term {
    /// Avoid a fixed settling interval or a full-grid copy per key.
    fn wait_for_frame(
        &mut self,
        what: &str,
        ready: impl Fn(&vt100::Screen) -> bool,
    ) -> Result<(), RunError> {
        let start = Instant::now();
        loop {
            self.pump(Duration::from_millis(100))?;
            if ready(self.parser.screen()) {
                return Ok(());
            }
            if self.exited || start.elapsed() >= TIMEOUT {
                return Err(RunError::Timeout {
                    what: what.into(),
                    screen: screen_text(&self.capture().rows),
                });
            }
        }
    }
}
