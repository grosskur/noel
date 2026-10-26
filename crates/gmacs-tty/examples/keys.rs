//! Shows every event the terminal layer delivers, for testing by hand:
//!
//! ```text
//! cargo run -p gmacs-tty --example keys
//! ```
//!
//! `C-x C-c` exits, `C-x C-z` suspends, `C-x C-w` copies the last line with
//! OSC 52, and `C-x C-g` rings the bell.

use std::io;

use gmacs_core::{Color, Event, Frontend, Grid, Key, Poll, Style, TermCaps};
use gmacs_tty::{TtyFrontend, install_panic_hook};

fn main() -> io::Result<()> {
    install_panic_hook();
    let mut term = TtyFrontend::new()?;
    let caps = term.caps();
    let mut log: Vec<String> = Vec::new();
    let mut prefix = false;
    loop {
        let (cols, rows) = term.size();
        term.draw(&screen(cols, rows, &caps, &log), false);
        let event = match term.poll(None) {
            Poll::Event(event) => event,
            Poll::Timeout => continue,
            Poll::Closed => break,
        };
        let quit = term.take_quit();
        log.push(match &event {
            Event::Key(key) if quit => format!("key {key}  (quit flag set)"),
            Event::Key(key) => format!("key {key}"),
            Event::Paste(text) => format!("paste {text:?}"),
            Event::Resize { cols, rows } => format!("resize {cols}x{rows}"),
            Event::FocusIn => "focus in".into(),
            Event::FocusOut => "focus out".into(),
            Event::Signal(signal) => format!("signal {signal:?}"),
            Event::Wake => "wake".into(),
        });
        let Event::Key(key) = event else {
            continue;
        };
        if prefix {
            if key == Key::ctrl('c') {
                break;
            } else if key == Key::ctrl('z') {
                term.suspend();
            } else if key == Key::ctrl('w') {
                let last = log.iter().rev().nth(2).cloned().unwrap_or_default();
                term.copy_to_clipboard(&last);
            } else if key == Key::ctrl('g') {
                term.bell();
            }
        }
        prefix = key == Key::ctrl('x');
    }
    Ok(())
}

/// The whole screen: a title line, the terminal's capabilities, and as many
/// of the latest events as fit, with the cursor after the last one.
fn screen(cols: u16, rows: u16, caps: &TermCaps, log: &[String]) -> Grid {
    let mut grid = Grid::new(cols, rows);
    let title = Style {
        inverse: true,
        bold: true,
        ..Style::default()
    };
    let dim = Style {
        fg: Some(Color::Indexed(6)),
        ..Style::default()
    };
    if rows == 0 {
        return grid;
    }
    grid.fill(0..cols, 0, " ", title);
    grid.put_str(
        0,
        0,
        cols,
        " gmacs-tty keys   C-x C-c quit   C-x C-z suspend   C-x C-w copy   C-x C-g bell",
        title,
    );
    if rows > 1 {
        let caps = format!(
            "colors {:?}, background {:?}, synchronized output {}, kitty keyboard {}",
            caps.color_depth, caps.background, caps.synchronized_output, caps.kitty_keyboard
        );
        grid.put_str(0, 1, cols, &caps, dim);
    }
    let first_row = 3.min(rows);
    let visible = (rows - first_row) as usize;
    let shown = &log[log.len().saturating_sub(visible)..];
    for (i, line) in shown.iter().enumerate() {
        let row = first_row + i as u16;
        let end = grid.put_str(0, row, cols, line, Style::default());
        if i + 1 == shown.len() {
            grid.cursor = Some((end.min(cols.saturating_sub(1)), row));
        }
    }
    grid
}
