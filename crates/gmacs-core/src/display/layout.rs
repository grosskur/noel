//! Laying out buffer text into screen rows (design §13.3, §13.4).
//!
//! Layout is shared by redisplay and by commands that move by screen lines
//! (`C-n`, `C-v`, `M-r`). Rows are produced forward from a row start;
//! columns for tab stops count from the start of the logical line, as
//! Emacs's `continuation_lines_width` does.

use compact_str::CompactString;
use gmacs_text::Text;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Layout parameters for a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// Text columns, including the column used for `\` or `$`.
    pub width: usize,
    pub tab_width: usize,
    /// Truncate long lines instead of continuing them.
    pub truncate: bool,
    /// Horizontal scroll in columns (truncation only).
    pub hscroll: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphKind {
    /// Ordinary text.
    Text,
    /// A tab, shown as spaces.
    Tab,
    /// `^X` or `\NNN`, in the `escape-glyph` face.
    Escape,
    /// A no-break space, in `nobreak-space`.
    Nobreak,
    /// A soft or non-breaking hyphen, in `nobreak-hyphen`.
    NobreakHyphen,
    /// A format-control character, shown as a thin space.
    Glyphless,
}

/// One displayed character (grapheme cluster) of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub pos: usize,
    pub end: usize,
    /// Screen column within the row's text area.
    pub col: usize,
    /// Columns occupied on screen (may be clipped by truncation).
    pub width: usize,
    /// What to draw, one string per cell: a grapheme for text, `^`, `A`
    /// for escapes, spaces for tabs.
    pub cells: Vec<CompactString>,
    pub kind: GlyphKind,
}

/// One screen row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub start: usize,
    /// Start of the next row: after the newline that ends this row, or the
    /// first character of the continuation.
    pub end: usize,
    pub glyphs: Vec<Glyph>,
    /// Ends with a `\` continuation glyph.
    pub continued: bool,
    /// The row starts in the middle of a logical line.
    pub continuation: bool,
    /// Truncated on the right (`$` in the last column).
    pub truncated_right: bool,
    /// Truncated on the left by hscroll (`$` in the first column).
    pub truncated_left: bool,
    /// Position of the newline ending this row, or the buffer end, if the
    /// row is the last of its logical line. The cursor can sit there.
    pub eol: Option<usize>,
    /// Logical column at the start of the row.
    pub line_col: usize,
    /// Column after the last glyph (where the cursor goes at `eol`).
    pub end_col: usize,
    /// Cells of the row's last glyph that didn't fit and continue on the
    /// next row (`^A` split as `^` and `A`), which skips this many cells
    /// of that glyph.
    pub next_skip: usize,
}

/// How a character displays: kind, cells and logical width.
fn glyph_for(g: &str, col: usize, tab_width: usize) -> (GlyphKind, Vec<CompactString>) {
    let mut chars = g.chars();
    let c = chars.next().unwrap_or(' ');
    let single = chars.as_str().is_empty();
    if single {
        match c {
            '\t' => {
                let w = tab_width - col % tab_width;
                return (GlyphKind::Tab, vec![CompactString::const_new(" "); w]);
            }
            '\u{0}'..='\u{1f}' | '\u{7f}' => {
                let ch = if c == '\u{7f}' {
                    '?'
                } else {
                    (c as u8 + b'@') as char
                };
                return (GlyphKind::Escape, vec!["^".into(), ch.to_string().into()]);
            }
            '\u{80}'..='\u{9f}' => {
                let s = format!("\\{:03o}", c as u32);
                return (
                    GlyphKind::Escape,
                    s.chars().map(|c| c.to_string().into()).collect(),
                );
            }
            '\u{a0}' => return (GlyphKind::Nobreak, vec!["\u{a0}".into()]),
            '\u{ad}' | '\u{2010}' | '\u{2011}' => {
                return (GlyphKind::NobreakHyphen, vec!["-".into()]);
            }
            _ => {}
        }
    }
    if is_format_control(c) && single {
        return (GlyphKind::Glyphless, vec![" ".into()]);
    }
    let w = g.width();
    if w == 0 {
        // A lone combining mark or other zero-width character: give it a
        // cell so the cursor can be on it.
        return (GlyphKind::Text, vec![g.into()]);
    }
    let mut cells: Vec<CompactString> = vec![g.into()];
    for _ in 1..w.min(2) {
        cells.push(CompactString::default());
    }
    (GlyphKind::Text, cells)
}

/// Unicode format-control characters (general category Cf) that Emacs
/// shows as thin spaces by default.
fn is_format_control(c: char) -> bool {
    matches!(c,
        '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}'
        | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{61c}' | '\u{180e}')
}

/// Display width of a character at logical column `col` (for
/// `current-column` and friends).
pub fn char_columns(g: &str, col: usize, tab_width: usize) -> usize {
    glyph_for(g, col, tab_width).1.len()
}

/// Iterates the graphemes of `text` from `pos` to `limit`, reading the
/// rope in bounded slices so huge lines aren't copied whole.
pub struct Graphemes<'a> {
    text: &'a Text,
    pos: usize,
    limit: usize,
    buf: String,
    buf_start: usize,
    offset: usize,
}

impl<'a> Graphemes<'a> {
    pub fn new(text: &'a Text, pos: usize, limit: usize) -> Graphemes<'a> {
        Graphemes {
            text,
            pos,
            limit,
            buf: String::new(),
            buf_start: pos,
            offset: 0,
        }
    }

    fn refill(&mut self) {
        const CHUNK: usize = 4096;
        let mut end = (self.pos + CHUNK).min(self.limit);
        end = self.text.rope().floor_char_boundary(end);
        if end <= self.pos {
            end = self.text.next_char_pos(self.pos).min(self.limit);
        }
        self.buf = self.text.slice_string(self.pos..end);
        self.buf_start = self.pos;
        self.offset = 0;
    }
}

impl Iterator for Graphemes<'_> {
    /// `(position, grapheme)`.
    type Item = (usize, CompactString);

    fn next(&mut self) -> Option<(usize, CompactString)> {
        if self.pos >= self.limit {
            return None;
        }
        if self.offset >= self.buf.len() {
            self.refill();
        }
        let rest = &self.buf[self.offset..];
        let g = rest.graphemes(true).next()?;
        // A grapheme reaching the end of a slice that isn't the end of the
        // text may continue in the next slice: take the rope's view.
        let at = self.pos;
        let (g, len) = if self.offset + g.len() == self.buf.len()
            && self.buf_start + self.buf.len() < self.limit
        {
            let end = self.text.next_grapheme(at).min(self.limit);
            (
                CompactString::from(self.text.slice_string(at..end)),
                end - at,
            )
        } else {
            (CompactString::from(g), g.len())
        };
        // Emacs composes emoji sequences, but shows a format character
        // such as ZWJ after other text as its own glyph.
        let (g, len) = split_format_chars(g, len);
        self.pos += len;
        self.offset = self.pos - self.buf_start;
        Some((at, g))
    }
}

/// Splits a cluster before a format-control character unless the
/// cluster starts with an emoji.
fn split_format_chars(g: CompactString, len: usize) -> (CompactString, usize) {
    let mut chars = g.char_indices();
    let Some((_, first)) = chars.next() else {
        return (g, len);
    };
    if is_emoji(first) {
        return (g, len);
    }
    for (i, c) in chars {
        if is_format_control(c) {
            return (CompactString::from(&g[..i]), i);
        }
    }
    (g, len)
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x2600..=0x27bf | 0x1f000..=0x1faff)
}

/// Lays out one row starting at `start`, which is at logical column
/// `line_col` of its line.
pub fn layout_row(text: &Text, start: usize, line_col: usize, p: &Params) -> Row {
    layout_row_skip(text, start, line_col, 0, p)
}

/// Like [`layout_row`], skipping the first `skip` cells of the first glyph
/// (shown at the end of the previous row).
pub fn layout_row_skip(text: &Text, start: usize, line_col: usize, skip: usize, p: &Params) -> Row {
    let eol_pos = text.eol(start);
    let mut row = Row {
        start,
        end: start,
        glyphs: Vec::new(),
        continued: false,
        continuation: line_col > 0 && !p.truncate,
        truncated_right: false,
        truncated_left: false,
        eol: None,
        line_col,
        end_col: 0,
        next_skip: 0,
    };
    let width = p.width.max(1);
    // On a terminal the last column is reserved for `\` or `$`.
    let avail = width.saturating_sub(1).max(1);
    if p.truncate {
        return layout_truncated(text, start, eol_pos, p, row);
    }
    let mut col = 0;
    let mut lcol = line_col;
    let mut first = true;
    for (pos, g) in Graphemes::new(text, start, eol_pos) {
        let (kind, mut cells) = glyph_for(&g, lcol, p.tab_width);
        let mut skipped = 0;
        if first && skip > 0 && kind == GlyphKind::Escape {
            skipped = skip.min(cells.len());
            cells.drain(..skipped);
        }
        first = false;
        let w = cells.len();
        if col + w > avail {
            // An escape like `^A` is split: the cells that fit end this row
            // and the rest start the next, which begins at the same
            // character.
            if kind == GlyphKind::Escape && col < avail {
                let fit = avail - col;
                row.glyphs.push(Glyph {
                    pos,
                    end: pos + g.len(),
                    col,
                    width: fit,
                    cells: cells[..fit].to_vec(),
                    kind,
                });
                col += fit;
                row.continued = true;
                row.end = pos;
                row.end_col = col;
                row.next_skip = skipped + fit;
                return row;
            }
            // A tab that crosses the edge fills the row and its remaining
            // spaces continue on the next row, which starts at the same
            // tab; anything else moves to the next row whole.
            if kind == GlyphKind::Tab && col < avail {
                let fit = avail - col;
                row.glyphs.push(Glyph {
                    pos,
                    end: pos + g.len(),
                    col,
                    width: fit,
                    cells: cells[..fit].to_vec(),
                    kind,
                });
                col += fit;
            }
            row.continued = true;
            row.end = pos;
            row.end_col = col;
            if row.glyphs.is_empty() {
                // A glyph wider than the whole row: show it anyway.
                let end = pos + g.len();
                row.glyphs.push(Glyph {
                    pos,
                    end,
                    col: 0,
                    width: w.min(avail),
                    cells: cells[..w.min(avail)].to_vec(),
                    kind,
                });
                row.end = end;
                row.end_col = w.min(avail);
            }
            return row;
        }
        row.glyphs.push(Glyph {
            pos,
            end: pos + g.len(),
            col,
            width: w,
            cells,
            kind,
        });
        col += w;
        lcol += w;
    }
    // The line fits. Its newline (or the buffer end) is the last position.
    row.eol = Some(eol_pos);
    row.end = if eol_pos < text.len() {
        eol_pos + 1
    } else {
        eol_pos
    };
    row.end_col = col;
    row
}

fn layout_truncated(text: &Text, start: usize, eol_pos: usize, p: &Params, mut row: Row) -> Row {
    let width = p.width.max(1);
    let avail = width.saturating_sub(1).max(1);
    let first_visible = p.hscroll;
    let left_margin = if p.hscroll > 0 { 1 } else { 0 };
    let mut lcol = row.line_col;
    let mut last_col = left_margin;
    for (pos, g) in Graphemes::new(text, start, eol_pos) {
        let (kind, cells) = glyph_for(&g, lcol, p.tab_width);
        let w = cells.len();
        let lstart = lcol;
        lcol += w;
        if lcol <= first_visible + left_margin && p.hscroll > 0 {
            continue;
        }
        let scol = lstart as isize - first_visible as isize;
        if scol + w as isize > avail as isize {
            row.truncated_right = true;
            // A tab or escape starting before the edge shows the cells
            // that fit; a wide character that doesn't fit isn't shown, and
            // its columns show `$` like the edge.
            if scol < avail as isize && scol >= left_margin as isize && kind != GlyphKind::Text {
                let fit = avail - scol as usize;
                row.glyphs.push(Glyph {
                    pos,
                    end: pos + g.len(),
                    col: scol as usize,
                    width: fit,
                    cells: cells[..fit.min(cells.len())].to_vec(),
                    kind,
                });
            }
            break;
        }
        if scol < left_margin as isize {
            // Partly scrolled off the left.
            continue;
        }
        row.glyphs.push(Glyph {
            pos,
            end: pos + g.len(),
            col: scol as usize,
            width: w,
            cells,
            kind,
        });
        last_col = scol as usize + w;
    }
    row.truncated_left = p.hscroll > 0;
    row.eol = Some(eol_pos);
    row.end = if eol_pos < text.len() {
        eol_pos + 1
    } else {
        eol_pos
    };
    // After truncation, the columns up to the edge show `$`.
    row.end_col = if row.truncated_right {
        row.glyphs
            .last()
            .map_or(left_margin, |g| g.col + g.width)
            .max(left_margin)
    } else {
        last_col
    };
    row
}

/// All rows of the logical line starting at `bol`.
pub fn line_rows(text: &Text, bol: usize, p: &Params) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut pos = bol;
    let mut lcol = 0;
    let mut skip = 0;
    loop {
        let row = layout_row_skip(text, pos, lcol, skip, p);
        skip = row.next_skip;
        let done = row.eol.is_some();
        lcol = next_line_col(&row);
        pos = row.end;
        rows.push(row);
        if done || rows.len() > 1_000_000 {
            break;
        }
    }
    rows
}

/// The logical column and skipped cells at row start `start`.
fn row_state_at(text: &Text, start: usize, p: &Params) -> (usize, usize) {
    if p.truncate || text.bol(start) == start {
        return (0, 0);
    }
    let rows = line_rows(text, text.bol(start), p);
    let mut prev_skip = 0;
    for r in &rows {
        if r.start == start {
            return (r.line_col, prev_skip);
        }
        prev_skip = r.next_skip;
    }
    (line_col_at(text, start, p), 0)
}

/// The logical column of row start `start`, found by laying out its line.
pub fn line_col_at(text: &Text, start: usize, p: &Params) -> usize {
    if p.truncate {
        return 0;
    }
    let bol = text.bol(start);
    if bol == start {
        return 0;
    }
    for r in line_rows(text, bol, p) {
        if r.start == start {
            return r.line_col;
        }
        if r.start > start {
            break;
        }
    }
    0
}

/// The start of the screen row containing `pos`.
pub fn row_start_of(text: &Text, pos: usize, p: &Params) -> usize {
    let bol = text.bol(pos);
    if p.truncate {
        return bol;
    }
    let rows = line_rows(text, bol, p);
    row_index_of(&rows, pos).map_or(bol, |i| rows[i].start)
}

/// Index of the row in `rows` (one logical line) that shows `pos`.
pub fn row_index_of(rows: &[Row], pos: usize) -> Option<usize> {
    // A continued row ends where the next begins, so its end belongs to
    // the next row; the last row of a line also shows its newline.
    rows.iter()
        .position(|r| (pos >= r.start && pos < r.end) || r.eol == Some(pos))
}

/// Lays out `n` rows forward from row start `start`.
pub fn rows_from(text: &Text, start: usize, n: usize, p: &Params) -> Vec<Row> {
    let mut out = Vec::with_capacity(n);
    let mut pos = start;
    let (mut lcol, mut skip) = row_state_at(text, start, p);
    while out.len() < n {
        let row = layout_row_skip(text, pos, lcol, skip, p);
        skip = row.next_skip;
        let at_end = row.eol == Some(text.len());
        if row.eol.is_some() {
            lcol = 0;
        } else {
            lcol = next_line_col(&row);
        }
        pos = row.end;
        out.push(row);
        if at_end {
            break;
        }
    }
    out
}

/// Logical column at the start of the row after `row` (a continued row).
/// A tab split across the rows shows its remaining spaces there, as
/// Emacs's `continuation_lines_width` arranges.
fn next_line_col(row: &Row) -> usize {
    row.line_col + row.glyphs.iter().map(|g| g.width).sum::<usize>()
}

/// The row start `n` screen rows before the row starting at `start`
/// (fewer at the buffer start). Returns the new start and how many rows
/// it moved.
pub fn rows_back(text: &Text, start: usize, n: usize, p: &Params) -> (usize, usize) {
    if n == 0 {
        return (start, 0);
    }
    let mut moved = 0;
    let bol = text.bol(start);
    let rows = if p.truncate {
        Vec::new()
    } else {
        line_rows(text, bol, p)
    };
    let mut idx = rows.iter().position(|r| r.start == start).unwrap_or(0);
    let mut cur_rows = rows;
    let mut cur = start;
    loop {
        if idx > 0 {
            let take = idx.min(n - moved);
            idx -= take;
            moved += take;
            cur = cur_rows[idx].start;
            if moved == n {
                return (cur, moved);
            }
        }
        // Go to the previous logical line.
        let line_bol = text.bol(cur);
        if line_bol == 0 {
            return (cur, moved);
        }
        let prev_bol = text.bol(line_bol - 1);
        cur_rows = if p.truncate {
            vec![layout_row(text, prev_bol, 0, p)]
        } else {
            line_rows(text, prev_bol, p)
        };
        idx = cur_rows.len();
        cur = line_bol;
    }
}

/// The screen row containing `pos`, as `(row, index in the line's rows,
/// all rows of the line)`.
pub fn row_of(text: &Text, pos: usize, p: &Params) -> (Row, usize, Vec<Row>) {
    let bol = text.bol(pos);
    let rows = if p.truncate {
        vec![layout_row(text, bol, 0, p)]
    } else {
        line_rows(text, bol, p)
    };
    let i = row_index_of(&rows, pos).unwrap_or(rows.len() - 1);
    (rows[i].clone(), i, rows)
}

/// The screen column of `pos` within its row.
pub fn col_in_row(row: &Row, pos: usize) -> usize {
    for g in &row.glyphs {
        if g.pos == pos {
            return g.col;
        }
        if g.pos > pos {
            return g.col;
        }
    }
    row.end_col
}

/// The position in `row` closest to screen column `col`, without going past
/// the row (`vertical-motion` to a goal column).
pub fn pos_at_col(row: &Row, col: usize) -> usize {
    for g in &row.glyphs {
        if col < g.col + g.width {
            return g.pos;
        }
    }
    match row.eol {
        Some(e) => e,
        // A continued row: the last position on it.
        None => row.glyphs.last().map_or(row.start, |g| g.pos),
    }
}

/// Moves `n` screen rows from `pos` (`vertical-motion`), landing at screen
/// column `goal`. Returns the position and the rows actually moved (with
/// the sign of `n`).
pub fn vertical_motion(text: &Text, pos: usize, n: i64, goal: usize, p: &Params) -> (usize, i64) {
    let (_, mut idx, mut rows) = row_of(text, pos, p);
    let mut moved = 0i64;
    if n > 0 {
        while moved < n {
            if idx + 1 < rows.len() {
                idx += 1;
            } else {
                let last = &rows[rows.len() - 1];
                let Some(e) = last.eol else { break };
                if e >= text.len() {
                    break;
                }
                let bol = e + 1;
                rows = if p.truncate {
                    vec![layout_row(text, bol, 0, p)]
                } else {
                    line_rows(text, bol, p)
                };
                idx = 0;
            }
            moved += 1;
        }
    } else {
        while moved > n {
            if idx > 0 {
                idx -= 1;
            } else {
                let bol = rows[0].start;
                if bol == 0 {
                    break;
                }
                let prev = text.bol(bol - 1);
                rows = if p.truncate {
                    vec![layout_row(text, prev, 0, p)]
                } else {
                    line_rows(text, prev, p)
                };
                idx = rows.len() - 1;
            }
            moved -= 1;
        }
    }
    (pos_at_col(&rows[idx], goal), moved)
}

/// Display column of `pos` from the start of its logical line
/// (`current-column`).
pub fn current_column(text: &Text, pos: usize, tab_width: usize) -> usize {
    let bol = text.bol(pos);
    let mut col = 0;
    for (_, g) in Graphemes::new(text, bol, pos) {
        col += char_columns(&g, col, tab_width);
    }
    col
}

/// The position on the line starting at `bol` at display column `col`, or
/// the line end if it's shorter. Returns the position and the column
/// reached (`move-to-column`).
pub fn move_to_column(text: &Text, bol: usize, col: usize, tab_width: usize) -> (usize, usize) {
    let eol = text.eol(bol);
    let mut c = 0;
    for (pos, g) in Graphemes::new(text, bol, eol) {
        if c >= col {
            return (pos, c);
        }
        let w = char_columns(&g, c, tab_width);
        if c + w > col {
            // Emacs moves past a character that straddles the column.
            return (pos + g.len(), c + w);
        }
        c += w;
    }
    (eol, c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(width: usize) -> Params {
        Params {
            width,
            tab_width: 4,
            truncate: false,
            hscroll: 0,
        }
    }

    fn row_text(r: &Row) -> String {
        let mut s = String::new();
        for g in &r.glyphs {
            for c in &g.cells {
                s.push_str(c);
            }
        }
        s
    }

    #[test]
    fn continuation_reserves_last_column() {
        let t = Text::from_str("abcdefghij\nxy");
        let rows = line_rows(&t, 0, &p(6));
        assert_eq!(rows.len(), 2);
        assert_eq!(row_text(&rows[0]), "abcde");
        assert!(rows[0].continued);
        assert_eq!(row_text(&rows[1]), "fghij");
        assert_eq!(rows[1].eol, Some(10));
        assert_eq!(rows[1].end, 11);
        // Exactly width-1 characters fit without continuing.
        let t = Text::from_str("abcde\n");
        assert_eq!(line_rows(&t, 0, &p(6)).len(), 1);
    }

    #[test]
    fn glyphs() {
        let t = Text::from_str("a\tb\x01\u{85}\u{a0}中");
        let r = layout_row(&t, 0, 0, &p(40));
        assert_eq!(row_text(&r), "a   b^A\\205\u{a0}中");
        assert_eq!(current_column(&t, t.len(), 4), 14);
    }

    #[test]
    fn wide_char_moves_to_next_row() {
        let t = Text::from_str("abcd中");
        let rows = line_rows(&t, 0, &p(6));
        assert_eq!(row_text(&rows[0]), "abcd");
        assert!(rows[0].continued);
        assert_eq!(row_text(&rows[1]), "中");
    }

    #[test]
    fn truncation() {
        let t = Text::from_str("abcdefghij\n");
        let mut q = p(6);
        q.truncate = true;
        let r = layout_row(&t, 0, 0, &q);
        assert_eq!(row_text(&r), "abcde");
        assert!(r.truncated_right);
        q.hscroll = 3;
        let r = layout_row(&t, 0, 0, &q);
        assert_eq!(row_text(&r), "efgh");
        assert_eq!(r.glyphs[0].col, 1);
    }

    #[test]
    fn motion() {
        let t = Text::from_str("abcdefghij\nxy\n\nlong line here");
        let q = p(6);
        let (pos, n) = vertical_motion(&t, 1, 1, 1, &q);
        assert_eq!((pos, n), (6, 1));
        let (pos, n) = vertical_motion(&t, 6, 1, 4, &q);
        assert_eq!((pos, n), (13, 1));
        let (pos, n) = vertical_motion(&t, 13, -2, 1, &q);
        assert_eq!((pos, n), (1, -2));
        let (start, moved) = rows_back(&t, 14, 3, &q);
        assert_eq!((start, moved), (0, 3));
        assert_eq!(row_start_of(&t, 7, &q), 5);
        assert_eq!(move_to_column(&t, 0, 3, 4), (3, 3));
    }
}
