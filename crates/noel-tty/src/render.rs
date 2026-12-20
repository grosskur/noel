//! Turning [`Grid`]s into escape sequences (design §13.8).
//!
//! [`Renderer`] remembers the last grid it drew and the terminal's SGR
//! state, cursor position and cursor visibility, and writes only what
//! changed. It writes into a `Vec<u8>`, so it can be tested against a
//! terminal emulator without a terminal.

use noel_core::{Cell, Color, Grid, Style, UnderlineStyle};
use unicode_width::UnicodeWidthStr;

const SYNC_BEGIN: &[u8] = b"\x1b[?2026h";
const SYNC_END: &[u8] = b"\x1b[?2026l";
const HIDE_CURSOR: &[u8] = b"\x1b[?25l";
const SHOW_CURSOR: &[u8] = b"\x1b[?25h";

/// A trailing run of blank cells this long or longer is cleared with EL
/// instead of written as spaces.
const MIN_ERASE: usize = 4;

/// A vertical scroll region (`DECSTBM` + `SU`/`SD`) must preserve at least
/// this many non-blank rows to pay for the escape sequence overhead.
const MIN_SCROLL_SAVED: usize = 3;

/// Writes the escape sequences that turn the previous frame into the next.
#[derive(Debug)]
pub struct Renderer {
    /// What the terminal shows. `None` before the first frame.
    shown: Option<Grid>,
    /// The terminal's SGR state, if known.
    sgr: Option<Style>,
    /// The terminal's cursor position as `(col, row)`, if known. It is
    /// unknown after writing the last column (the terminal is then in its
    /// "pending wrap" state) and after a grapheme whose width terminals
    /// disagree about.
    pos: Option<(u16, u16)>,
    cursor_visible: Option<bool>,
    synchronized_output: bool,
    force_full: bool,
}

impl Renderer {
    /// A renderer for a terminal whose contents are unknown. With
    /// `synchronized_output`, each frame is wrapped in DEC mode 2026.
    pub fn new(synchronized_output: bool) -> Renderer {
        Renderer {
            shown: None,
            sgr: None,
            pos: None,
            cursor_visible: None,
            synchronized_output,
            force_full: true,
        }
    }

    /// Forgets everything about the terminal's state, so the next frame
    /// repaints everything. Used after the terminal was restored and taken
    /// back (suspend, a panic hook) or a write failed.
    pub fn invalidate(&mut self) {
        *self = Renderer::new(self.synchronized_output);
    }

    /// Appends to `out` the bytes that make the terminal show `grid`. A
    /// `full` frame, the first frame, and a frame whose size differs from
    /// the last one clear the screen and repaint everything. Nothing is
    /// appended if nothing changed.
    pub fn render(&mut self, grid: &Grid, full: bool, out: &mut Vec<u8>) {
        let full = full
            || self.force_full
            || self
                .shown
                .as_ref()
                .is_none_or(|s| s.width != grid.width || s.height != grid.height);
        let start = out.len();
        if self.synchronized_output {
            out.extend_from_slice(SYNC_BEGIN);
        }
        let body = out.len();
        let mut shown = match self.shown.take() {
            Some(shown) if !full => shown,
            _ => {
                self.begin_changes(out);
                out.extend_from_slice(b"\x1b[0m\x1b[2J");
                self.sgr = Some(Style::default());
                self.pos = None;
                // The screen is now blank, which is what a new grid is.
                Grid::new(grid.width, grid.height)
            }
        };
        if !full {
            self.apply_scroll_regions(&mut shown, grid, out);
        }
        for row in 0..grid.height {
            self.render_row(&mut shown, grid, row, out);
        }
        match grid.cursor {
            Some((col, row)) if col < grid.width && row < grid.height => {
                self.move_to(col, row, out);
                if self.cursor_visible != Some(true) {
                    out.extend_from_slice(SHOW_CURSOR);
                    self.cursor_visible = Some(true);
                }
            }
            _ => {
                if self.cursor_visible != Some(false) {
                    out.extend_from_slice(HIDE_CURSOR);
                    self.cursor_visible = Some(false);
                }
            }
        }
        shown.cursor = grid.cursor;
        self.shown = Some(shown);
        self.force_full = false;
        if out.len() == body {
            out.truncate(start);
        } else if self.synchronized_output {
            out.extend_from_slice(SYNC_END);
        }
    }

    /// Called before writing anything that changes the screen. Without
    /// synchronized output, the cursor is hidden while drawing so it does
    /// not flicker across the screen.
    fn begin_changes(&mut self, out: &mut Vec<u8>) {
        if !self.synchronized_output && self.cursor_visible != Some(false) {
            out.extend_from_slice(HIDE_CURSOR);
            self.cursor_visible = Some(false);
        }
    }

    /// Rewrites the span of `row` from its first to its last changed cell,
    /// and updates `shown` to match.
    fn render_row(&mut self, shown: &mut Grid, grid: &Grid, row: u16, out: &mut Vec<u8>) {
        let width = grid.width as usize;
        let old = shown.row(row);
        let new = grid.row(row);
        let Some(mut first) = (0..width).position(|i| old[i] != new[i]) else {
            return;
        };
        let mut last = (0..width).rposition(|i| old[i] != new[i]).unwrap_or(first);
        // Never start or end in the middle of a wide character, old or new:
        // writing over half of one makes terminals blank the other half.
        while first > 0 && (new[first].is_continuation() || old[first].is_continuation()) {
            first -= 1;
        }
        while last + 1 < width
            && (new[last + 1].is_continuation() || old[last + 1].is_continuation())
        {
            last += 1;
        }
        // If the row ends in enough default blanks, erase them with EL.
        let blank = Cell::default();
        let mut blank_from = width;
        while blank_from > first && new[blank_from - 1] == blank {
            blank_from -= 1;
        }
        let erase = blank_from <= last && last + 1 - blank_from >= MIN_ERASE;
        let end = if erase { blank_from } else { last + 1 };

        self.begin_changes(out);
        // Columns before `covered` hold what has been written so far.
        let mut covered = first;
        for col in first..end {
            let cell = &new[col];
            if cell.is_continuation() && col < covered {
                continue;
            }
            self.move_to(col as u16, row, out);
            self.set_style(&cell.style, out);
            let (advance, exact) = if cell.is_continuation() {
                // A continuation with no wide character before it: the grid
                // is malformed. Keep the columns lined up.
                out.push(b' ');
                (1, true)
            } else {
                let cols = 1 + new[col + 1..]
                    .iter()
                    .take_while(|c| c.is_continuation())
                    .count();
                write_text(&cell.text, cols, out)
            };
            covered = col + advance;
            self.pos = (exact && covered < width).then_some((covered as u16, row));
        }
        if erase {
            self.move_to(blank_from as u16, row, out);
            self.set_style(&Style::default(), out);
            out.extend_from_slice(b"\x1b[K");
        }
        let base = row as usize * width;
        shown.cells[base + first..=base + last].clone_from_slice(&new[first..=last]);
    }

    /// Detects contiguous blocks of changed rows that shifted vertically
    /// (such as scrolling a window) and moves them with `DECSTBM` + `SU`/`SD`
    /// before the per-row diff pass (design §13.8).
    fn apply_scroll_regions(&mut self, shown: &mut Grid, grid: &Grid, out: &mut Vec<u8>) {
        let height = grid.height as usize;
        if height < 4 {
            return;
        }
        // An ordinary edit only changes a row or two. No scroll can
        // win until at least four consecutive rows have changed.
        let changed: Vec<bool> = (0..grid.height)
            .map(|r| shown.row(r) != grid.row(r))
            .collect();
        if !changed.windows(4).any(|rows| rows.iter().all(|&c| c)) {
            return;
        }
        let width = grid.width as usize;
        let blank_cell = Cell::default();
        let old_hashes: Vec<u64> = (0..grid.height).map(|r| row_hash(shown.row(r))).collect();
        let new_hashes: Vec<u64> = (0..grid.height).map(|r| row_hash(grid.row(r))).collect();
        let new_blank: Vec<bool> = (0..grid.height)
            .map(|r| grid.row(r).iter().all(|c| *c == blank_cell))
            .collect();

        // Partition into maximal contiguous spans of changed rows so
        // unchanged mode lines, header lines and echo areas act as natural
        // window boundaries.
        let mut span_start = 0;
        while span_start < height {
            if !changed[span_start] {
                span_start += 1;
                continue;
            }
            let mut span_end = span_start;
            while span_end + 1 < height && changed[span_end + 1] {
                span_end += 1;
            }
            let len = span_end - span_start + 1;
            if len >= 4 {
                let max_k = (len / 2).min(len - 2);
                let mut best: Option<(usize, usize, usize, i32)> = None; // (score, top, bottom, delta)
                for k in 1..=max_k {
                    // Scroll UP by k: new[r] == old[r + k]
                    let mut first = None;
                    let mut last = 0;
                    let mut score = 0usize;
                    for r in span_start..=(span_end - k) {
                        if !new_blank[r]
                            && new_hashes[r] == old_hashes[r + k]
                            && grid.row(r as u16) == shown.row((r + k) as u16)
                        {
                            if first.is_none() {
                                first = Some(r);
                            }
                            last = r;
                            score += 1;
                        }
                    }
                    if let Some(f) = first
                        && score >= MIN_SCROLL_SAVED
                        && best.is_none_or(|b| score > b.0)
                    {
                        best = Some((score, f, last + k, k as i32));
                    }

                    // Scroll DOWN by k: new[r] == old[r - k]
                    let mut first = None;
                    let mut last = 0;
                    let mut score = 0usize;
                    for r in (span_start + k)..=span_end {
                        if !new_blank[r]
                            && new_hashes[r] == old_hashes[r - k]
                            && grid.row(r as u16) == shown.row((r - k) as u16)
                        {
                            if first.is_none() {
                                first = Some(r);
                            }
                            last = r;
                            score += 1;
                        }
                    }
                    if let Some(f) = first
                        && score >= MIN_SCROLL_SAVED
                        && best.is_none_or(|b| score > b.0)
                    {
                        best = Some((score, f - k, last, -(k as i32)));
                    }
                }

                if let Some((_, top, bottom, delta)) = best {
                    let k = delta.unsigned_abs() as usize;
                    self.begin_changes(out);
                    // Reset SGR before SU/SD so newly uncovered rows fill
                    // with the default background under BCE terminals.
                    self.set_style(&Style::default(), out);
                    // DECSTBM: 1-based inclusive top;bottom.
                    out.extend_from_slice(b"\x1b[");
                    push_num(out, top as u32 + 1);
                    out.push(b';');
                    push_num(out, bottom as u32 + 1);
                    out.push(b'r');
                    // SU (scroll up) or SD (scroll down).
                    out.extend_from_slice(b"\x1b[");
                    if k > 1 {
                        push_num(out, k as u32);
                    }
                    out.push(if delta > 0 { b'S' } else { b'T' });
                    // Restore full-screen scroll region.
                    out.extend_from_slice(b"\x1b[r");
                    self.pos = None;

                    // Mirror the scroll in `shown`.
                    if delta > 0 {
                        for r in top..=(bottom - k) {
                            let src = (r + k) * width;
                            let dst = r * width;
                            for c in 0..width {
                                shown.cells[dst + c] = shown.cells[src + c].clone();
                            }
                        }
                        for r in (bottom - k + 1)..=bottom {
                            let dst = r * width;
                            shown.cells[dst..dst + width].fill(Cell::default());
                        }
                    } else {
                        for r in ((top + k)..=bottom).rev() {
                            let src = (r - k) * width;
                            let dst = r * width;
                            for c in 0..width {
                                shown.cells[dst + c] = shown.cells[src + c].clone();
                            }
                        }
                        for r in top..(top + k) {
                            let dst = r * width;
                            shown.cells[dst..dst + width].fill(Cell::default());
                        }
                    }
                }
            }
            span_start = span_end + 1;
        }
    }

    /// Moves the cursor to `(col, row)`, unless it is already there.
    fn move_to(&mut self, col: u16, row: u16, out: &mut Vec<u8>) {
        match self.pos {
            Some(pos) if pos == (col, row) => {}
            Some((_, r)) if r == row && col == 0 => out.push(b'\r'),
            Some((c, r)) if r == row && col > c => {
                // CUF: forward n columns.
                out.extend_from_slice(b"\x1b[");
                if col - c > 1 {
                    push_num(out, u32::from(col - c));
                }
                out.push(b'C');
            }
            Some((_, r)) if r == row => {
                // CHA: to an absolute column.
                out.extend_from_slice(b"\x1b[");
                push_num(out, u32::from(col) + 1);
                out.push(b'G');
            }
            _ => {
                // CUP.
                out.extend_from_slice(b"\x1b[");
                push_num(out, u32::from(row) + 1);
                out.push(b';');
                push_num(out, u32::from(col) + 1);
                out.push(b'H');
            }
        }
        self.pos = Some((col, row));
    }

    /// Changes the terminal's SGR state to `style`, by changing only the
    /// attributes that differ or by resetting and setting, whichever is
    /// shorter.
    fn set_style(&mut self, style: &Style, out: &mut Vec<u8>) {
        if self.sgr.as_ref() == Some(style) {
            return;
        }
        let mut reset = b";0".to_vec();
        sgr_params(&Style::default(), style, &mut reset);
        let params = match &self.sgr {
            Some(current) => {
                let mut diff = Vec::new();
                sgr_params(current, style, &mut diff);
                if diff.len() <= reset.len() {
                    diff
                } else {
                    reset
                }
            }
            None => reset,
        };
        out.extend_from_slice(b"\x1b[");
        // Each parameter was pushed with a leading ';'.
        out.extend_from_slice(&params[1..]);
        out.push(b'm');
        self.sgr = Some(*style);
    }
}

/// Writes one cell's grapheme, which the grid gives `cols` columns.
/// Returns how many columns the terminal advances, and whether the cursor
/// position afterward is certain.
fn write_text(text: &str, cols: usize, out: &mut Vec<u8>) -> (usize, bool) {
    let bytes = text.as_bytes();
    if let [b @ 0x20..=0x7e] = bytes {
        out.push(*b);
        return (1, true);
    }
    if text.chars().any(is_control) {
        // Never send control characters; redisplay should have made them
        // visible (`^X`) already.
        out.push(b'?');
        return (1, true);
    }
    match text.width() {
        0 => {
            // A lone combining mark or other zero-width text would merge
            // into the previous cell. Put it on a space instead.
            out.push(b' ');
            out.extend_from_slice(bytes);
            (1, false)
        }
        w if w > cols => {
            // A wide character without room for it in the grid would push
            // the rest of the row over, or wrap at the last column.
            out.push(b'?');
            (1, true)
        }
        w => {
            out.extend_from_slice(bytes);
            // Terminals disagree about the width of emoji sequences, flags
            // and the like, so position the cursor again after them.
            let single = text.chars().nth(1).is_none();
            (w, single)
        }
    }
}

fn is_control(c: char) -> bool {
    c < ' ' || ('\x7f'..='\u{9f}').contains(&c)
}

/// Fast FNV-1a 64-bit hash over a row's cells for vertical scroll detection.
fn row_hash(row: &[Cell]) -> u64 {
    use std::hash::{Hash, Hasher};
    struct Fnv(u64);
    impl Hasher for Fnv {
        fn finish(&self) -> u64 {
            self.0
        }
        fn write(&mut self, bytes: &[u8]) {
            for &b in bytes {
                self.0 ^= u64::from(b);
                self.0 = self.0.wrapping_mul(0x0000_0100_0000_01B3);
            }
        }
    }
    let mut h = Fnv(0xcbf2_9ce4_8422_2325);
    for c in row {
        c.text.as_bytes().hash(&mut h);
        c.style.bold.hash(&mut h);
        c.style.dim.hash(&mut h);
        c.style.italic.hash(&mut h);
        c.style.inverse.hash(&mut h);
        c.style.strike.hash(&mut h);
        (c.style.underline as u8).hash(&mut h);
        for color in [c.style.fg, c.style.bg, c.style.underline_color] {
            match color {
                None => 0u8.hash(&mut h),
                Some(Color::Indexed(i)) => {
                    1u8.hash(&mut h);
                    i.hash(&mut h);
                }
                Some(Color::Rgb(r, g, b)) => {
                    2u8.hash(&mut h);
                    [r, g, b].hash(&mut h);
                }
            }
        }
    }
    h.finish()
}

/// Appends the SGR parameters that change `from` to `to`, each preceded by
/// `;`.
fn sgr_params(from: &Style, to: &Style, p: &mut Vec<u8>) {
    // Bold and dim share one "normal intensity" reset (22).
    if (from.bold && !to.bold) || (from.dim && !to.dim) {
        p.extend_from_slice(b";22");
        if to.bold {
            p.extend_from_slice(b";1");
        }
        if to.dim {
            p.extend_from_slice(b";2");
        }
    } else {
        if to.bold && !from.bold {
            p.extend_from_slice(b";1");
        }
        if to.dim && !from.dim {
            p.extend_from_slice(b";2");
        }
    }
    if from.italic != to.italic {
        p.extend_from_slice(if to.italic { b";3" } else { b";23" });
    }
    if from.underline != to.underline {
        // Styled underlines use the `4:N` subparameter form (kitty, VTE,
        // WezTerm, foot, iTerm2). A terminal without it shows a plain
        // underline or nothing, rather than reading N as another attribute.
        p.extend_from_slice(match to.underline {
            UnderlineStyle::None => b";24",
            UnderlineStyle::Single => b";4",
            UnderlineStyle::Double => b";4:2",
            UnderlineStyle::Curly => b";4:3",
            UnderlineStyle::Dotted => b";4:4",
            UnderlineStyle::Dashed => b";4:5",
        });
    }
    if from.inverse != to.inverse {
        p.extend_from_slice(if to.inverse { b";7" } else { b";27" });
    }
    if from.strike != to.strike {
        p.extend_from_slice(if to.strike { b";9" } else { b";29" });
    }
    if from.fg != to.fg {
        push_color(p, to.fg, 30, 90, 38);
    }
    if from.bg != to.bg {
        push_color(p, to.bg, 40, 100, 48);
    }
    if from.underline_color != to.underline_color {
        // Colons, as in ITU T.416: with semicolons, a terminal that doesn't
        // know SGR 58 would read the color's numbers as more attributes.
        match to.underline_color {
            None => p.extend_from_slice(b";59"),
            Some(Color::Indexed(n)) => {
                p.extend_from_slice(b";58:5:");
                push_num(p, n.into());
            }
            Some(Color::Rgb(r, g, b)) => {
                p.extend_from_slice(b";58:2::");
                push_num(p, r.into());
                p.push(b':');
                push_num(p, g.into());
                p.push(b':');
                push_num(p, b.into());
            }
        }
    }
}

/// Appends a foreground or background color: `base + 9` for the default,
/// `base + n` for the 8 ANSI colors, `bright + n - 8` for their bright
/// versions, and the `extended` (38 or 48) forms otherwise.
fn push_color(p: &mut Vec<u8>, color: Option<Color>, base: u32, bright: u32, extended: u32) {
    p.push(b';');
    match color {
        None => push_num(p, base + 9),
        Some(Color::Indexed(n)) if n < 8 => push_num(p, base + u32::from(n)),
        Some(Color::Indexed(n)) if n < 16 => push_num(p, bright + u32::from(n) - 8),
        Some(Color::Indexed(n)) => {
            push_num(p, extended);
            p.extend_from_slice(b";5;");
            push_num(p, n.into());
        }
        Some(Color::Rgb(r, g, b)) => {
            push_num(p, extended);
            p.extend_from_slice(b";2;");
            push_num(p, r.into());
            p.push(b';');
            push_num(p, g.into());
            p.push(b';');
            push_num(p, b.into());
        }
    }
}

fn push_num(out: &mut Vec<u8>, mut n: u32) {
    let mut buf = [0u8; 10];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.extend_from_slice(&buf[i..]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sgr(from: Style, to: Style) -> String {
        let mut r = Renderer::new(false);
        r.sgr = Some(from);
        let mut out = Vec::new();
        r.set_style(&to, &mut out);
        String::from_utf8(out).unwrap()
    }

    fn fg(c: Color) -> Style {
        Style {
            fg: Some(c),
            ..Style::default()
        }
    }

    fn bg(c: Color) -> Style {
        Style {
            bg: Some(c),
            ..Style::default()
        }
    }

    #[test]
    fn colors() {
        let d = Style::default();
        assert_eq!(sgr(d, fg(Color::Indexed(1))), "\x1b[31m");
        assert_eq!(sgr(d, fg(Color::Indexed(9))), "\x1b[91m");
        assert_eq!(sgr(d, fg(Color::Indexed(200))), "\x1b[38;5;200m");
        assert_eq!(sgr(d, fg(Color::Rgb(1, 2, 3))), "\x1b[38;2;1;2;3m");
        assert_eq!(sgr(d, bg(Color::Indexed(0))), "\x1b[40m");
        assert_eq!(sgr(d, bg(Color::Indexed(15))), "\x1b[107m");
        assert_eq!(sgr(d, bg(Color::Indexed(16))), "\x1b[48;5;16m");
        assert_eq!(sgr(d, bg(Color::Rgb(255, 0, 10))), "\x1b[48;2;255;0;10m");
        assert_eq!(
            sgr(fg(Color::Indexed(1)), fg(Color::Indexed(2))),
            "\x1b[32m"
        );
        // Back to the default: a reset is shorter than 39.
        assert_eq!(sgr(fg(Color::Indexed(1)), d), "\x1b[0m");
    }

    #[test]
    fn attributes() {
        let d = Style::default();
        let bold = Style { bold: true, ..d };
        let dim = Style { dim: true, ..d };
        let both = Style {
            bold: true,
            dim: true,
            ..d
        };
        assert_eq!(sgr(d, bold), "\x1b[1m");
        assert_eq!(sgr(bold, both), "\x1b[2m");
        assert_eq!(sgr(both, dim), "\x1b[0;2m");
        assert_eq!(sgr(bold, d), "\x1b[0m");
        let red = |s: Style| Style {
            fg: Some(Color::Indexed(1)),
            ..s
        };
        assert_eq!(sgr(red(bold), red(dim)), "\x1b[22;2m");
        assert_eq!(sgr(red(both), red(bold)), "\x1b[22;1m");
        let fancy = Style {
            bold: true,
            italic: true,
            inverse: true,
            strike: true,
            fg: Some(Color::Rgb(10, 20, 30)),
            ..d
        };
        assert_eq!(sgr(d, fancy), "\x1b[1;3;7;9;38;2;10;20;30m");
        // Resetting is shorter than undoing each attribute.
        assert_eq!(sgr(fancy, d), "\x1b[0m");
        assert_eq!(
            sgr(fancy, bold),
            "\x1b[0;1m",
            "reset and set is shorter than the diff"
        );
    }

    #[test]
    fn underlines() {
        let d = Style::default();
        let ul = |underline| Style { underline, ..d };
        assert_eq!(sgr(d, ul(UnderlineStyle::Single)), "\x1b[4m");
        assert_eq!(sgr(d, ul(UnderlineStyle::Double)), "\x1b[4:2m");
        assert_eq!(sgr(d, ul(UnderlineStyle::Curly)), "\x1b[4:3m");
        assert_eq!(sgr(d, ul(UnderlineStyle::Dotted)), "\x1b[4:4m");
        assert_eq!(sgr(d, ul(UnderlineStyle::Dashed)), "\x1b[4:5m");
        assert_eq!(
            sgr(ul(UnderlineStyle::Curly), ul(UnderlineStyle::Single)),
            "\x1b[4m"
        );
        let red = Style {
            fg: Some(Color::Indexed(1)),
            ..d
        };
        let red_curly = Style {
            underline: UnderlineStyle::Curly,
            ..red
        };
        assert_eq!(sgr(red_curly, red), "\x1b[24m");
        let colored = Style {
            underline: UnderlineStyle::Curly,
            underline_color: Some(Color::Rgb(255, 0, 0)),
            ..d
        };
        assert_eq!(sgr(d, colored), "\x1b[4:3;58:2::255:0:0m");
        let indexed = Style {
            underline_color: Some(Color::Indexed(196)),
            ..colored
        };
        assert_eq!(sgr(colored, indexed), "\x1b[58:5:196m");
        assert_eq!(sgr(colored, ul(UnderlineStyle::Curly)), "\x1b[59m");
    }

    fn render(r: &mut Renderer, grid: &Grid, full: bool) -> String {
        let mut out = Vec::new();
        r.render(grid, full, &mut out);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn diffs() {
        let mut r = Renderer::new(false);
        let mut g = Grid::new(10, 3);
        g.put_str(0, 0, 10, "hello", Style::default());
        g.cursor = Some((5, 0));
        assert_eq!(
            render(&mut r, &g, false),
            "\x1b[?25l\x1b[0m\x1b[2J\x1b[1;1Hhello\x1b[?25h"
        );
        // Nothing changed, nothing written.
        assert_eq!(render(&mut r, &g, false), "");
        // One cell, then the cursor back where it was.
        g.put_str(1, 0, 10, "a", Style::default());
        assert_eq!(
            render(&mut r, &g, false),
            "\x1b[?25l\x1b[2Ga\x1b[3C\x1b[?25h"
        );
        // The cursor alone moves, with no hiding.
        g.cursor = Some((0, 2));
        assert_eq!(render(&mut r, &g, false), "\x1b[3;1H");
        g.cursor = None;
        assert_eq!(render(&mut r, &g, false), "\x1b[?25l");
        // A span from the first to the last change, then a forced repaint.
        g.put_str(0, 1, 10, "x", Style::default());
        g.put_str(3, 1, 10, "y", Style::default());
        assert_eq!(render(&mut r, &g, false), "\x1b[2;1Hx  y");
        assert_eq!(
            render(&mut r, &g, true),
            "\x1b[0m\x1b[2J\x1b[1;1Hhallo\x1b[2;1Hx  y"
        );
    }

    #[test]
    fn synchronized_frames() {
        let mut r = Renderer::new(true);
        let mut g = Grid::new(4, 1);
        g.put_str(0, 0, 4, "ab", Style::default());
        g.cursor = Some((2, 0));
        assert_eq!(
            render(&mut r, &g, false),
            "\x1b[?2026h\x1b[0m\x1b[2J\x1b[1;1Hab\x1b[?25h\x1b[?2026l"
        );
        assert_eq!(render(&mut r, &g, false), "");
    }

    #[test]
    fn erases_trailing_blanks() {
        let mut r = Renderer::new(true);
        let mut g = Grid::new(20, 1);
        g.put_str(0, 0, 20, "a long line of text", Style::default());
        render(&mut r, &g, false);
        let mut g2 = Grid::new(20, 1);
        g2.put_str(0, 0, 20, "a long", Style::default());
        assert_eq!(
            render(&mut r, &g2, false),
            "\x1b[?2026h\x1b[8G\x1b[K\x1b[?2026l"
        );
    }

    #[test]
    fn unsafe_text() {
        let mut out = Vec::new();
        assert_eq!(write_text("\x1b", 1, &mut out), (1, true));
        assert_eq!(write_text("\u{9b}", 1, &mut out), (1, true));
        assert_eq!(write_text("中", 1, &mut out), (1, true));
        assert_eq!(write_text("\u{301}", 1, &mut out), (1, false));
        assert_eq!(write_text("中", 2, &mut out), (2, true));
        assert_eq!(write_text("e\u{301}", 1, &mut out), (1, false));
        assert_eq!(String::from_utf8(out).unwrap(), "??? \u{301}中e\u{301}");
    }
}
