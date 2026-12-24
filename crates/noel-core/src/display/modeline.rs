//! The mode line (design §13.7), laid out like the oracle Emacs's default
//! `mode-line-format` on a terminal, as recorded by the terminal oracle:
//!
//! ```text
//! -UU-:--- F1  notes.txt      All (1,0)      (Text) 8:40PM 0.63 -----
//! ```

use crate::buffer::BufferKind;
use crate::editor::Editor;
use crate::settings::s;
use crate::window::WindowId;
use unicode_width::UnicodeWidthStr;

/// Column ranges of a mode line and the faces drawn over the mode line's
/// own there.
pub type Faces = Vec<(std::ops::Range<usize>, &'static str)>;

/// The mode line text of window `w`, before padding with dashes, and the
/// faces of its parts: the buffer name's, and those of the mode's
/// process status.
pub fn mode_line(ed: &Editor, w: WindowId, percent: &str) -> (String, Faces) {
    let win = ed.win(w);
    let b = ed.buf(win.buffer);
    let mut s = String::from("-");
    // Keyboard, terminal and buffer coding systems.
    s.push_str("UU");
    s.push(buffer_coding_mnemonic(ed, win.buffer));
    s.push(match b.file.as_ref().map(|f| f.format.eol) {
        Some(noel_text::Eol::Dos) => '\\',
        _ => ':',
    });
    let ro = b.is_read_only();
    let modified = b.is_modified();
    s.push(if ro {
        '%'
    } else if modified {
        '*'
    } else {
        '-'
    });
    s.push(if modified {
        '*'
    } else if ro {
        '%'
    } else {
        '-'
    });
    s.push('-');
    if win.dedicated {
        s.push('d');
    }
    s.push_str(" F1  ");
    let name_start = s.width();
    s.push_str(&b.name);
    let min_width: usize = if b.mode == crate::buffer::Mode::Dired {
        17
    } else {
        12
    };
    // The mode-line field pads to a character count. Faces, like the
    // rest of the grid, span terminal cells.
    s.extend(std::iter::repeat_n(
        ' ',
        min_width.saturating_sub(b.name.chars().count()),
    ));
    let name_end = s.width();
    s.push_str("   ");
    s.push_str(&format!("{percent:>3}"));
    let line_mode = ed.get::<s::LineNumberMode>();
    let col_mode = ed.get::<s::ColumnNumberMode>();
    let pt = ed.window_point(w);
    let line = || b.text.line_of(pt) - b.text.line_of(b.text.point_min()) + 1;
    let col = || {
        crate::display::layout::current_column(
            &b.text,
            pt,
            ed.get_in::<s::TabWidth>(win.buffer).max(1) as usize,
        )
    };
    match (line_mode, col_mode) {
        (true, true) => s.push_str(&format!("{:<10}", format!(" ({},{})", line(), col()))),
        (true, false) => s.push_str(&format!("{:<6}", format!(" L{}", line()))),
        (false, true) => s.push_str(&format!("{:<6}", format!(" C{}", col()))),
        (false, false) => {}
    }
    s.push_str("  ");
    let mut faces = vec![(name_start..name_end, "mode-line-buffer-id")];
    if ed.procs.compiling() {
        s.push_str("[Compiling] ");
    }
    s.push('(');
    s.push_str(b.mode_name_at(pt));
    for (part, face) in &b.mode_line_process {
        let start = s.width();
        s.push_str(part);
        if let Some(f) = face {
            faces.push((start..s.width(), f));
        }
    }
    // flymake and eldoc in a buffer a language server manages (design
    // §27.5, §27.6), loaded after the modes below.
    for (part, face) in crate::lsp::flymake::lighter(ed, win.buffer) {
        let start = s.width();
        s.push_str(&part);
        if let Some(f) = face {
            faces.push((start..s.width(), f));
        }
    }
    if crate::lsp::eldoc::on(ed, win.buffer) {
        s.push_str(" ElDoc");
    }
    for m in minor_mode_lighters(ed, win.buffer) {
        s.push_str(m);
    }
    if b.text.narrowed() {
        s.push_str(" Narrow");
    }
    s.push(')');
    s.push(' ');
    // eglot's entry in `mode-line-misc-info`, before the clock.
    if let Some((part, fs)) = crate::lsp::mode_line(ed, win.buffer) {
        let base = s.width();
        s.push_str(&part);
        for (r, f) in fs {
            faces.push((base + r.start..base + r.end, f));
        }
    }
    if ed.get::<s::DisplayTimeMode>() {
        s.push_str(&ed.clock.time_string);
        s.push(' ');
    }
    (s, faces)
}

/// The buffer's coding-system mnemonic: `U` for UTF-8, `-` for a file
/// whose coding system is still undecided.
fn buffer_coding_mnemonic(ed: &Editor, b: crate::buffer::BufferId) -> char {
    let buf = ed.buf(b);
    match (&buf.file, buf.kind) {
        (Some(f), BufferKind::File) if f.ascii_only => '-',
        _ => 'U',
    }
}

fn minor_mode_lighters(ed: &Editor, b: crate::buffer::BufferId) -> Vec<&'static str> {
    let mut v = Vec::new();
    let buf = ed.buf(b);
    if buf.view.is_some() {
        v.push(" View");
    }
    // hi-lock, loaded after the others, is first in `minor-mode-alist`.
    if buf.hi_lock.active() {
        v.push(" Hi");
    }
    // markdown-ts-mode turns outline-minor-mode on.
    if buf.mode.lang() == Some(noel_syntax::Lang::Markdown) {
        v.push(" Outl");
    }
    if buf.next_error_follow {
        v.push(" Fol");
    }
    if ed.isearch.as_ref().is_some_and(|search| search.buffer == b) {
        v.push(" Isearch");
    }
    if buf.overwrite {
        v.push(" Ovwrt");
    }
    if ed.kmacro.recording.is_some() {
        v.push(" Def");
    }
    v
}

/// The `%p` field: `Top`, `Bot`, `All` or a percentage of the buffer above
/// the window start, counted in characters as Emacs counts.
pub fn percent(ed: &Editor, w: WindowId, start: usize, end_visible: bool) -> String {
    let b = ed.buf(ed.win(w).buffer);
    let min = b.text.point_min();
    let total = b.text.char_index(b.text.point_max()) - b.text.char_index(min);
    let at_start = start == min;
    if end_visible {
        return if at_start { "All".into() } else { "Bot".into() };
    }
    if at_start {
        return "Top".into();
    }
    let pos = b.text.char_index(start) - b.text.char_index(min);
    // Rounded up, as Emacs's `decode_mode_spec` does.
    let pct = if total > 1_000_000 {
        pos.div_ceil(total / 100)
    } else {
        (pos * 100).div_ceil(total.max(1))
    };
    format!("{:>2}%", pct.min(99))
}

/// The clock and load average, as `display-time-mode` shows them
/// (`6:33PM 0.93`), and the seconds until the next minute.
pub fn time_string(h24: bool) -> (String, u64) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (hour, min, sec) = local_hms(now as i64);
    let clock = if h24 {
        format!("{hour:02}:{min:02}")
    } else {
        let h12 = (hour + 11) % 12 + 1;
        format!("{h12}:{min:02}{}", if hour < 12 { "AM" } else { "PM" })
    };
    let mut s = clock;
    if let Some(load) = load_average() {
        // `display-time-load-average-threshold` is 0.1.
        if load > 0.1 {
            let n = (load * 100.0) as u64;
            let digits = format!("{n:03}");
            let (int, frac) = digits.split_at(digits.len() - 2);
            s.push_str(&format!(" {int}.{frac}"));
        }
    }
    (s, 60 - (sec as u64 % 60))
}

#[cfg(target_os = "macos")]
fn load_average() -> Option<f64> {
    let mut load = 0.0;
    // SAFETY: getloadavg writes at most one double into our local.
    (unsafe { libc::getloadavg(&mut load, 1) } == 1).then_some(load)
}

#[cfg(not(target_os = "macos"))]
fn load_average() -> Option<f64> {
    let s = std::fs::read_to_string("/proc/loadavg").ok()?;
    s.split_whitespace().next()?.parse().ok()
}

// The batch oracle can't record a machine's changing load.
#[cfg(all(test, target_os = "macos"))]
#[test]
fn macos_has_a_one_minute_load_average() {
    assert!(load_average().is_some_and(|v| v.is_finite() && v >= 0.0));
}

/// The local time as `current-time-string` writes it:
/// `Mon Oct 26 10:00:00 2026`.
pub fn current_time_string() -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: localtime_r writes into `tm`, which we own.
    unsafe { libc::localtime_r(&now, &mut tm) };
    format!(
        "{} {} {:>2} {:02}:{:02}:{:02} {}",
        DAYS[tm.tm_wday.clamp(0, 6) as usize],
        MONTHS[tm.tm_mon.clamp(0, 11) as usize],
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        tm.tm_year + 1900
    )
}

/// Local hour, minute and second for a Unix time.
pub fn local_hms(t: i64) -> (u32, u32, u32) {
    let tt = t as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: localtime_r writes into `tm`, which we own.
    let ok = unsafe { !libc::localtime_r(&tt, &mut tm).is_null() };
    if ok {
        (tm.tm_hour as u32, tm.tm_min as u32, tm.tm_sec as u32)
    } else {
        let s = t.rem_euclid(86_400);
        ((s / 3600) as u32, ((s / 60) % 60) as u32, (s % 60) as u32)
    }
}
