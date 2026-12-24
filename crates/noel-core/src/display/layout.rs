//! Laying out buffer text into screen rows (design §13.3, §13.4).
//!
//! Layout is shared by redisplay and by commands that move by screen lines
//! (`C-n`, `C-v`, `M-r`). Rows are produced forward from a row start;
//! columns for tab stops count from the start of the logical line, as
//! Emacs's `continuation_lines_width` does.
//!
//! A line longer than `long-line-threshold` is laid out in segments of
//! `SEGMENT_ROWS` rows' worth of bytes (design §13.6), each starting a
//! new row at column 0, so finding a row never lays out the whole line.
//! For plain ASCII the segment boundaries fall where the rows would break
//! anyway.
//!
//! Hidden text (an outline fold) is shown as `...` where it starts, and
//! the lines it joins are one: a visible line runs from the start of the
//! line its first character is on to the end of the line its last one is
//! on, past every hidden stretch between. A line with hidden text isn't
//! laid out in segments.

use compact_str::CompactString;
use noel_text::Text;
use smallvec::{SmallVec, smallvec};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Layout parameters for a window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Params {
    /// Text columns, including the column used for `\` or `$`.
    pub width: usize,
    pub tab_width: usize,
    /// Truncate long lines instead of continuing them.
    pub truncate: bool,
    /// Continue long lines after the last space or tab that fits, not
    /// at the last character (`word-wrap`).
    pub word_wrap: bool,
    /// Horizontal scroll in columns (truncation only).
    pub hscroll: usize,
    /// Lines longer than this many bytes are laid out in segments
    /// (`long-line-threshold`); 0 never segments.
    pub long_line: usize,
    /// The buffer's hidden stretches, sorted and apart, each shown as an
    /// ellipsis.
    pub folds: std::sync::Arc<[std::ops::Range<usize>]>,
    /// Text shown in place of other text, sorted and apart, none in a
    /// fold: an empty one hides it (Markdown's hidden markup).
    pub displays: std::sync::Arc<[(std::ops::Range<usize>, CompactString)]>,
    /// The graphemes of display texts that are a language server's inlay
    /// hints (design §27.9): the display's start, the hint's graphemes in
    /// its text, and their face.
    pub hint_faces: std::sync::Arc<[(usize, std::ops::Range<usize>, &'static str)]>,
}

/// The start of the visible line containing `pos`: the start of its line,
/// or of the line before a hidden newline before it.
pub fn vis_bol(text: &Text, pos: usize, p: &Params) -> usize {
    vis_bol_in(text, pos, &joins(p))
}

/// The hidden stretches that can join lines: folds, and display ranges
/// over a newline.
fn joins(p: &Params) -> Vec<std::ops::Range<usize>> {
    let mut v: Vec<std::ops::Range<usize>> = p.folds.to_vec();
    v.extend(
        p.displays
            .iter()
            .map(|(r, _)| r.clone())
            .filter(|r| r.end > r.start),
    );
    v
}

/// [`vis_bol`] with hidden stretches `folds`.
pub fn vis_bol_in(text: &Text, pos: usize, folds: &[std::ops::Range<usize>]) -> usize {
    let mut b = text.line_beginning(pos);
    while b > text.point_min()
        && let Some(f) = folds.iter().find(|f| f.start < b && b <= f.end)
    {
        b = text.line_beginning(f.start);
    }
    b
}

/// The end of the visible line containing `pos`: the end of its line, or
/// of the line a hidden stretch over its newline ends on.
pub fn vis_eol(text: &Text, pos: usize, p: &Params) -> usize {
    vis_eol_in(text, pos, &joins(p))
}

/// [`vis_eol`] with hidden stretches `folds`.
pub fn vis_eol_in(text: &Text, pos: usize, folds: &[std::ops::Range<usize>]) -> usize {
    let mut e = text.line_limit(pos);
    while e < text.point_max()
        && let Some(f) = folds.iter().find(|f| f.start <= e && e < f.end)
    {
        e = text.line_limit(f.end);
    }
    e
}

/// What a hidden stretch shows: `...` for a fold, or a character of the
/// text displayed in place of markup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    Fold,
    Display,
    /// A grapheme of an inlay hint, in this face.
    Hint(&'static str),
}

/// The graphemes of `pos..limit` that show, with each fold as one `...`
/// and each display range as its text: `(position, grapheme, the hidden
/// stretch's end and what it is, if one)`.
struct Visible<'a> {
    text: &'a Text,
    folds: &'a [std::ops::Range<usize>],
    displays: &'a [(std::ops::Range<usize>, CompactString)],
    hint_faces: &'a [(usize, std::ops::Range<usize>, &'static str)],
    limit: usize,
    inner: Graphemes<'a>,
    /// The rest of a display range's text being shown, and its end.
    pending: std::collections::VecDeque<(CompactString, Shown)>,
    pending_at: (usize, usize),
}

impl<'a> Visible<'a> {
    fn new(text: &'a Text, pos: usize, limit: usize, p: &'a Params) -> Self {
        let (folds, displays) = (&p.folds[..], &p.displays[..]);
        // Starting in hidden text, it is the first thing shown.
        let inside = folds.iter().any(|f| f.start <= pos && pos < f.end)
            || displays.iter().any(|(r, _)| r.start <= pos && pos < r.end);
        let cut = if inside {
            pos
        } else {
            Self::cut(folds, displays, pos, limit)
        };
        Visible {
            text,
            folds,
            displays,
            hint_faces: &p.hint_faces[..],
            limit,
            inner: Graphemes::new(text, pos, cut),
            pending: Default::default(),
            pending_at: (0, 0),
        }
    }

    /// Where the graphemes from `pos` stop: the next hidden stretch.
    fn cut(
        folds: &[std::ops::Range<usize>],
        displays: &[(std::ops::Range<usize>, CompactString)],
        pos: usize,
        limit: usize,
    ) -> usize {
        let f = folds.iter().map(|f| f.start).find(|&s| s >= pos);
        let d = displays.iter().map(|d| d.0.start).find(|&s| s >= pos);
        f.into_iter().chain(d).min().unwrap_or(limit).min(limit)
    }

    fn resume(&mut self, end: usize) {
        let cut = Self::cut(self.folds, self.displays, end, self.limit);
        self.inner = Graphemes::new(self.text, end, cut);
    }
}

impl Iterator for Visible<'_> {
    type Item = (usize, CompactString, Option<(usize, Shown)>);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some((g, shown)) = self.pending.pop_front() {
                let (pos, end) = self.pending_at;
                return Some((pos, g, Some((end, shown))));
            }
            if let Some((pos, g)) = self.inner.next() {
                return Some((pos, g, None));
            }
            let pos = self.inner.pos;
            if pos >= self.limit {
                return None;
            }
            if let Some(f) = self.folds.iter().find(|f| f.start <= pos && pos < f.end) {
                let end = f.end.min(self.limit);
                self.resume(end);
                return Some((pos, CompactString::from("..."), Some((end, Shown::Fold))));
            }
            let (r, shown) = self
                .displays
                .iter()
                .find(|(r, _)| r.start <= pos && pos < r.end)?;
            let end = r.end.min(self.limit);
            let start = r.start;
            self.pending = shown
                .graphemes(true)
                .enumerate()
                .map(|(i, g)| {
                    let hint = self
                        .hint_faces
                        .iter()
                        .find(|(s, gs, _)| *s == start && gs.contains(&i))
                        .map(|(_, _, f)| Shown::Hint(f));
                    (CompactString::from(g), hint.unwrap_or(Shown::Display))
                })
                .collect();
            self.pending_at = (pos, end);
            self.resume(end);
        }
    }
}

/// Rows per layout segment of a long line.
const SEGMENT_ROWS: usize = 32;

/// A narrow window can turn a line under the byte threshold into
/// thousands of rows. Limit the work of finding a row there too.
const MAX_UNSEGMENTED_ROWS: usize = 1024;

/// The layout segment of a line containing `pos`: the whole line, or for
/// a long line, the fixed-size piece of it containing `pos`.
fn segment(text: &Text, pos: usize, p: &Params) -> std::ops::Range<usize> {
    let bol = vis_bol(text, pos, p);
    let eol = vis_eol(text, pos, p);
    let columns = p.width.saturating_sub(1).max(1);
    let threshold = p
        .long_line
        .min(columns.saturating_mul(MAX_UNSEGMENTED_ROWS));
    if p.truncate
        || threshold == 0
        || eol - bol <= threshold
        || p.folds.iter().any(|f| f.start < eol && f.end > bol)
        || p.displays.iter().any(|(r, _)| r.start < eol && r.end > bol)
    {
        return bol..eol;
    }
    let n = columns * SEGMENT_ROWS;
    // The line end belongs to the segment of the last character.
    let q = if pos == eol {
        text.prev_char_pos(pos)
    } else {
        pos
    };
    let k = (q - bol) / n;
    // Rounding up to a character boundary keeps every position in the
    // segment its offset puts it in.
    let at = |k: usize| text.rope().ceil_char_boundary((bol + k * n).min(eol));
    at(k)..at(k + 1)
}

/// The start of the layout segment containing `pos`: its line start, or
/// a segment start within a long line.
pub fn segment_start(text: &Text, pos: usize, p: &Params) -> usize {
    segment(text, pos, p).start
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
    /// `...` for hidden text, from `pos` to `end`, in the face of the
    /// character before it.
    Ellipsis,
    /// A character of the text shown in place of `pos..end`, in the face
    /// of the first character it replaces.
    Display,
    /// A character of a language server's inlay hint shown with the
    /// character at `pos`, in this face (design §27.9).
    Hint(&'static str),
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
    pub cells: SmallVec<[CompactString; 1]>,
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
    /// Continued after a space or tab, by `word-wrap`, which shows no `\`.
    pub word_wrapped: bool,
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
    /// The row ends a layout segment of a long line before its end: the
    /// next row starts a segment, at column 0.
    pub segment_end: bool,
}

/// How a character displays: kind, cells and logical width.
fn glyph_for(g: &str, col: usize, tab_width: usize) -> (GlyphKind, SmallVec<[CompactString; 1]>) {
    let mut chars = g.chars();
    let c = chars.next().unwrap_or(' ');
    let single = chars.as_str().is_empty();
    if single {
        match c {
            ' '..='~' => return (GlyphKind::Text, smallvec![g.into()]),
            '\t' => {
                let w = tab_width - col % tab_width;
                return (GlyphKind::Tab, smallvec![CompactString::const_new(" "); w]);
            }
            '\u{0}'..='\u{1f}' | '\u{7f}' => {
                let ch = if c == '\u{7f}' {
                    '?'
                } else {
                    (c as u8 + b'@') as char
                };
                return (
                    GlyphKind::Escape,
                    smallvec!["^".into(), ch.to_string().into()],
                );
            }
            '\u{80}'..='\u{9f}' => {
                let s = format!("\\{:03o}", c as u32);
                return (
                    GlyphKind::Escape,
                    s.chars().map(|c| c.to_string().into()).collect(),
                );
            }
            '\u{a0}' => return (GlyphKind::Nobreak, smallvec!["\u{a0}".into()]),
            '\u{ad}' | '\u{2010}' | '\u{2011}' => {
                return (GlyphKind::NobreakHyphen, smallvec!["-".into()]);
            }
            _ => {}
        }
    }
    if is_format_control(c) && single {
        return (GlyphKind::Glyphless, smallvec![" ".into()]);
    }
    let w = g.width();
    if w == 0 {
        // A lone combining mark or other zero-width character: give it a
        // cell so the cursor can be on it.
        return (GlyphKind::Text, smallvec![g.into()]);
    }
    let mut cells: SmallVec<[CompactString; 1]> = smallvec![g.into()];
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
/// `current-column` and friends): the number of cells [`glyph_for`]
/// gives it.
pub fn char_columns(g: &str, col: usize, tab_width: usize) -> usize {
    let mut chars = g.chars();
    let c = chars.next().unwrap_or(' ');
    if chars.as_str().is_empty() {
        match c {
            '\t' => return tab_width - col % tab_width,
            '\u{0}'..='\u{1f}' | '\u{7f}' => return 2,
            '\u{80}'..='\u{9f}' => return 4,
            '\u{a0}' | '\u{ad}' | '\u{2010}' | '\u{2011}' => return 1,
            _ if is_format_control(c) => return 1,
            _ => {}
        }
    }
    g.width().clamp(1, 2)
}

/// Printable ASCII, which always shows as one column per byte.
fn is_plain(b: u8) -> bool {
    (0x20..0x7f).contains(&b)
}

/// The length of the run of printable ASCII at the start of `b`, checked
/// sixteen bytes at a time.
fn plain_prefix(b: &[u8]) -> usize {
    let mut n = 0;
    for block in b.as_chunks::<16>().0 {
        if !block.iter().fold(true, |ok, &c| ok & is_plain(c)) {
            break;
        }
        n += 16;
    }
    n + b[n..].iter().take_while(|&&c| is_plain(c)).count()
}

/// Iterates the graphemes of `text` from `pos` to `limit`, reading the
/// rope's chunks in place so huge lines aren't copied.
pub struct Graphemes<'a> {
    text: &'a Text,
    pos: usize,
    limit: usize,
    /// The rope chunk containing `pos`, cut off at `limit`.
    chunk: &'a str,
    chunk_start: usize,
}

impl<'a> Graphemes<'a> {
    pub fn new(text: &'a Text, pos: usize, limit: usize) -> Graphemes<'a> {
        Graphemes {
            text,
            pos,
            limit,
            chunk: "",
            chunk_start: pos,
        }
    }

    /// Makes `chunk` the one containing `pos`, which is before `limit`.
    fn load(&mut self) {
        if self.pos >= self.chunk_start && self.pos < self.chunk_start + self.chunk.len() {
            return;
        }
        let (c, start) = self.text.rope().chunk(self.pos);
        let end = (start + c.len()).min(self.limit);
        self.chunk = &c[..end - start];
        self.chunk_start = start;
    }

    /// Skips up to `max` bytes of printable ASCII, returning how many (one
    /// column each). A run's last byte is left for [`Self::next`] when a
    /// non-ASCII character follows, as a combining mark would join it.
    pub fn skip_plain(&mut self, max: usize) -> usize {
        let start = self.pos;
        let end = self.limit.min(start.saturating_add(max));
        if start >= end {
            return 0;
        }
        let mut stop = end;
        let (chunks, mut at) = self.text.rope().chunks_at(start);
        for c in chunks {
            if at >= end {
                break;
            }
            let from = start.max(at) - at;
            let to = (at + c.len()).min(end) - at;
            let run = plain_prefix(&c.as_bytes()[from..to]);
            if from + run < to {
                stop = at + from + run;
                break;
            }
            at += c.len();
        }
        if stop > start && stop < self.limit && !self.text.byte_at(stop).is_some_and(is_plain) {
            stop -= 1;
        }
        self.pos = stop;
        stop - start
    }
}

/// The most bytes of text the display takes for one grapheme cluster.
/// The longest that mean something, an emoji joined of several or a
/// letter under a stack of marks, are a tenth of it.
const CLUSTER_MAX: usize = 512;

impl Iterator for Graphemes<'_> {
    /// `(position, grapheme)`.
    type Item = (usize, CompactString);

    fn next(&mut self) -> Option<(usize, CompactString)> {
        if self.pos >= self.limit {
            return None;
        }
        self.load();
        let offset = self.pos - self.chunk_start;
        // No further than `CLUSTER_MAX` bytes: a cluster can be as long
        // as the text, a letter and thousands of marks or joiners after
        // it, and what follows shows part of it as glyphs of their own,
        // so each of those would look through the rest of it again.
        let rest = &self.chunk[offset..];
        // Two consecutive ASCII bytes establish a cluster boundary
        // after a printable character. At chunk edges or before a
        // possible combining mark use the full grapheme iterator.
        if matches!(rest.as_bytes(), [b' '..=b'~', 0..=127, ..]) {
            let at = self.pos;
            self.pos += 1;
            return Some((at, CompactString::from(&rest[..1])));
        }
        // A format control after a non-emoji is a display boundary
        // even if Unicode would join it to the preceding character.
        // Recognize it before scanning and copying a whole cluster on
        // every step through a run of joiners.
        let mut chars = rest.chars();
        let first = chars.next()?;
        if !is_emoji(first) && chars.next().is_some_and(is_format_control) {
            let at = self.pos;
            self.pos += first.len_utf8();
            return Some((at, CompactString::from(&rest[..first.len_utf8()])));
        }
        let near = &rest[..rest.floor_char_boundary(CLUSTER_MAX)];
        let g = near.graphemes(true).next()?;
        // A grapheme reaching the end of a chunk that isn't the end of the
        // text may continue in the next chunk: take the rope's view.
        let at = self.pos;
        let (g, len) = if g.len() < CLUSTER_MAX
            && offset + g.len() == self.chunk.len()
            && self.chunk_start + self.chunk.len() < self.limit
        {
            let rope = self.text.rope();
            let end = rope.floor_char_boundary((at + CLUSTER_MAX).min(self.limit));
            let end = end.max(self.text.next_char_pos(at).min(self.limit));
            let near = self.text.slice_string(at..end);
            let g = near.graphemes(true).next().unwrap_or(&near);
            (CompactString::from(g), g.len())
        } else {
            (CompactString::from(g), g.len())
        };
        // Emacs composes emoji sequences, but shows a format character
        // such as ZWJ after other text as its own glyph.
        let (g, len) = split_format_chars(g, len);
        self.pos += len;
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
    let seg_end = segment(text, start, p).end;
    let eol_pos = vis_eol(text, start, p);
    let mut row = Row {
        start,
        end: start,
        glyphs: Vec::with_capacity(p.width.min(eol_pos.saturating_sub(start))),
        continued: false,
        word_wrapped: false,
        continuation: line_col > 0 && !p.truncate,
        truncated_right: false,
        truncated_left: false,
        eol: None,
        line_col,
        end_col: 0,
        next_skip: 0,
        segment_end: false,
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
    // Display text (an inlay hint, say) is wrapped across rows as Emacs
    // wraps an overlay string. A row that starts inside some has `skip`
    // of its graphemes shown by the rows before; `shown` counts those of
    // the display text at `shown.0` passed so far.
    let mut starts_in_display = false;
    let mut shown: (usize, usize) = (usize::MAX, 0);
    for (pos, g, hidden) in Visible::new(text, start, seg_end, p) {
        let gend = hidden.map_or(pos + g.len(), |h| h.0);
        let display = matches!(hidden, Some((_, Shown::Display | Shown::Hint(_))));
        if first {
            starts_in_display = display && pos == start;
        }
        if display {
            if shown.0 != pos {
                shown = (pos, 0);
            }
            if starts_in_display && pos == start && shown.1 < skip {
                shown.1 += 1;
                first = false;
                continue;
            }
        }
        let (kind, mut cells) = match hidden {
            Some((_, Shown::Fold)) => (GlyphKind::Ellipsis, smallvec![CompactString::from("."); 3]),
            Some((_, Shown::Display)) => (GlyphKind::Display, glyph_for(&g, lcol, p.tab_width).1),
            Some((_, Shown::Hint(f))) => (GlyphKind::Hint(f), glyph_for(&g, lcol, p.tab_width).1),
            None => glyph_for(&g, lcol, p.tab_width),
        };
        let mut skipped = 0;
        if first && skip > 0 && kind == GlyphKind::Escape && !starts_in_display {
            skipped = skip.min(cells.len());
            cells.drain(..skipped);
        }
        first = false;
        let w = cells.len();
        if col + w > avail && display {
            // Display text crossing the edge goes on in the next row, at
            // the same position, after what this row shows of it. A
            // grapheme wider than the row alone is cut to it.
            if row.glyphs.is_empty() {
                row.glyphs.push(Glyph {
                    pos,
                    end: gend,
                    col: 0,
                    width: w.min(avail),
                    cells: cells[..w.min(avail)].iter().cloned().collect(),
                    kind,
                });
                col = w.min(avail);
                shown.1 += 1;
            }
            row.continued = true;
            row.end = pos;
            row.end_col = col;
            row.next_skip = shown.1;
            return row;
        }
        if display {
            shown.1 += 1;
        }
        if col + w > avail {
            // An escape like `^A` is split: the cells that fit end this row
            // and the rest start the next, which begins at the same
            // character.
            if kind == GlyphKind::Escape && col < avail {
                let fit = avail - col;
                row.glyphs.push(Glyph {
                    pos,
                    end: gend,
                    col,
                    width: fit,
                    cells: cells[..fit].iter().cloned().collect(),
                    kind,
                });
                col += fit;
                row.continued = true;
                row.end = pos;
                row.end_col = col;
                row.next_skip = skipped + fit;
                return row;
            }
            // With `word-wrap`, the row ends after its last space or tab,
            // and what follows moves to the next row.
            if p.word_wrap
                && let Some(i) = row
                    .glyphs
                    .iter()
                    .rposition(|g| g.kind == GlyphKind::Tab || text.char_at(g.pos) == Some(' '))
                && (i + 1 < row.glyphs.len() || !is_blank(&g))
            {
                row.glyphs.truncate(i + 1);
                let last = &row.glyphs[i];
                row.continued = true;
                row.word_wrapped = true;
                row.end = last.end;
                row.end_col = last.col + last.width;
                return row;
            }
            // A tab that crosses the edge fills the row and its remaining
            // spaces continue on the next row, which starts at the same
            // tab; anything else moves to the next row whole.
            if kind == GlyphKind::Tab && col < avail {
                let fit = avail - col;
                row.glyphs.push(Glyph {
                    pos,
                    end: gend,
                    col,
                    width: fit,
                    cells: cells[..fit].iter().cloned().collect(),
                    kind,
                });
                col += fit;
            }
            row.continued = true;
            row.end = pos;
            row.end_col = col;
            if row.glyphs.is_empty() {
                // A glyph wider than the whole row: show it anyway.
                let end = gend;
                row.glyphs.push(Glyph {
                    pos,
                    end,
                    col: 0,
                    width: w.min(avail),
                    cells: cells[..w.min(avail)].iter().cloned().collect(),
                    kind,
                });
                row.end = end;
                row.end_col = w.min(avail);
            }
            return row;
        }
        row.glyphs.push(Glyph {
            pos,
            end: gend,
            col,
            width: w,
            cells,
            kind,
        });
        col += w;
        lcol += w;
    }
    if seg_end < eol_pos {
        // The segment ends; the line continues in the next one.
        row.continued = true;
        row.segment_end = true;
        row.end = seg_end;
        row.end_col = col;
        return row;
    }
    // The line fits. Its newline (or the buffer end) is the last position.
    row.eol = Some(eol_pos);
    row.end = if eol_pos < text.point_max() {
        eol_pos + 1
    } else {
        eol_pos
    };
    row.end_col = col;
    row
}

fn is_blank(g: &str) -> bool {
    g == " " || g == "\t"
}

fn layout_truncated(text: &Text, start: usize, eol_pos: usize, p: &Params, mut row: Row) -> Row {
    let width = p.width.max(1);
    let avail = width.saturating_sub(1).max(1);
    let first_visible = p.hscroll;
    let left_margin = if p.hscroll > 0 { 1 } else { 0 };
    let mut lcol = row.line_col;
    let mut last_col = left_margin;
    for (pos, g, hidden) in Visible::new(text, start, eol_pos, p) {
        let gend = hidden.map_or(pos + g.len(), |h| h.0);
        let (kind, cells) = match hidden {
            Some((_, Shown::Fold)) => (GlyphKind::Ellipsis, smallvec![CompactString::from("."); 3]),
            Some((_, Shown::Display)) => (GlyphKind::Display, glyph_for(&g, lcol, p.tab_width).1),
            Some((_, Shown::Hint(f))) => (GlyphKind::Hint(f), glyph_for(&g, lcol, p.tab_width).1),
            None => glyph_for(&g, lcol, p.tab_width),
        };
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
                    end: gend,
                    col: scol as usize,
                    width: fit,
                    cells: cells[..fit.min(cells.len())].iter().cloned().collect(),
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
            end: gend,
            col: scol as usize,
            width: w,
            cells,
            kind,
        });
        last_col = scol as usize + w;
    }
    row.truncated_left = p.hscroll > 0;
    row.eol = Some(eol_pos);
    row.end = if eol_pos < text.point_max() {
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

/// All rows of the layout segment starting at `start`: a logical line,
/// or a segment of a long one.
pub fn line_rows(text: &Text, start: usize, p: &Params) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut pos = start;
    let mut lcol = 0;
    let mut skip = 0;
    loop {
        let row = layout_row_skip(text, pos, lcol, skip, p);
        skip = row.next_skip;
        let done = row.eol.is_some() || row.segment_end;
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
    let seg = segment_start(text, start, p);
    if p.truncate || seg == start {
        return (0, 0);
    }
    let rows = line_rows(text, seg, p);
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
    let seg = segment_start(text, start, p);
    if seg == start {
        return 0;
    }
    for r in line_rows(text, seg, p) {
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
    let seg = segment_start(text, pos, p);
    if p.truncate {
        return seg;
    }
    let rows = line_rows(text, seg, p);
    row_index_of(&rows, pos).map_or(seg, |i| rows[i].start)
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
    let mut pos = text.clip(start);
    let (mut lcol, mut skip) = row_state_at(text, pos, p);
    while out.len() < n {
        let row = layout_row_skip(text, pos, lcol, skip, p);
        skip = row.next_skip;
        let at_end = row.eol == Some(text.point_max());
        if row.eol.is_some() || row.segment_end {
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
    let seg = segment_start(text, start, p);
    let rows = if p.truncate {
        Vec::new()
    } else {
        line_rows(text, seg, p)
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
        // Go to the previous logical line or segment.
        let seg = segment_start(text, cur, p);
        if seg <= text.point_min() {
            return (cur, moved);
        }
        let prev = segment_start(text, text.prev_char_pos(seg), p);
        cur_rows = if p.truncate {
            vec![layout_row(text, prev, 0, p)]
        } else {
            line_rows(text, prev, p)
        };
        idx = cur_rows.len();
        cur = seg;
    }
}

/// The screen row containing `pos`, as `(row, index in the line's rows,
/// all rows of the line)`.
pub fn row_of(text: &Text, pos: usize, p: &Params) -> (Row, usize, Vec<Row>) {
    let seg = segment_start(text, pos, p);
    let rows = if p.truncate {
        vec![layout_row(text, seg, 0, p)]
    } else {
        line_rows(text, seg, p)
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
                let next = match last.eol {
                    Some(e) if e < text.point_max() => e + 1,
                    None if last.segment_end => last.end,
                    _ => break,
                };
                rows = if p.truncate {
                    vec![layout_row(text, next, 0, p)]
                } else {
                    line_rows(text, next, p)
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
                let first = rows[0].start;
                if first <= text.point_min() {
                    break;
                }
                let prev = segment_start(text, first - 1, p);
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
    let mut col = 0;
    let pos = text.clip(pos);
    let mut it = Graphemes::new(text, text.line_beginning(pos), pos);
    loop {
        col += it.skip_plain(usize::MAX);
        let Some((_, g)) = it.next() else {
            return col;
        };
        col += char_columns(&g, col, tab_width);
    }
}

/// The position on the line starting at `bol` at display column `col`, or
/// the line end if it's shorter. Returns the position and the column
/// reached (`move-to-column`).
pub fn move_to_column(text: &Text, bol: usize, col: usize, tab_width: usize) -> (usize, usize) {
    let bol = text.clip(bol);
    let eol = text.line_limit(bol);
    let mut c = 0;
    let mut it = Graphemes::new(text, bol, eol);
    loop {
        c += it.skip_plain(col.saturating_sub(c));
        if c >= col && it.pos < eol {
            return (it.pos, c);
        }
        let Some((pos, g)) = it.next() else { break };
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

    /// A run of joiners after a letter is one cluster as long as the
    /// run, of which the display shows each joiner as a glyph of its
    /// own. Taking the next glyph looks no further than `CLUSTER_MAX`
    /// bytes for the cluster's end: looking to the end of the run for
    /// each took the run's length squared, and redisplay of 8,700 of
    /// them most of a second. No oracle sees how long a redisplay takes.
    #[test]
    fn a_long_cluster_is_taken_in_pieces() {
        let joiners = "\u{200d}".repeat(20_000);
        let text = Text::from_str(&format!("a{joiners}b\n"));
        let glyphs: Vec<_> = Graphemes::new(&text, 0, text.len()).collect();
        // The letter, each joiner, the letter after them and the newline.
        assert_eq!(glyphs.len(), 20_003);
        assert_eq!(glyphs[1].1.as_str(), "\u{200d}");
        assert_eq!(glyphs[20_001], (1 + 3 * 20_000, "b".into()));
        // A letter under more marks than the display takes for one
        // cluster is shown in pieces, each starting where the last
        // ended.
        let marks = "\u{301}".repeat(1000);
        let text = Text::from_str(&format!("e{marks}\n"));
        let glyphs: Vec<_> = Graphemes::new(&text, 0, text.len()).collect();
        assert!(glyphs.len() > 2 && glyphs.len() < 10, "{}", glyphs.len());
        let mut pos = 0;
        for (at, g) in &glyphs {
            assert_eq!(*at, pos);
            assert!(g.len() <= CLUSTER_MAX);
            pos += g.len();
        }
        assert_eq!(pos, text.len());
        // An ordinary cluster is whole, across the rope's chunks too.
        let family = "👨\u{200d}👩\u{200d}👧";
        let text = Text::from_str(&format!("{}{family}\n", "x".repeat(5000)));
        let glyphs: Vec<_> = Graphemes::new(&text, 4990, text.len()).collect();
        assert_eq!(glyphs[10].1.as_str(), family);
    }

    #[test]
    fn wrapping_joiners_counts_controls_but_keeps_joined_emoji() {
        // Seed 2027921506 inserted 4,243 joiners and repeated the
        // insertion. The batch oracle cannot exercise the repeated
        // row lookups that made redisplay of that line stall.
        let n = 2 * 4243;
        let joiners = "\u{200d}".repeat(n);
        let emoji = "👩\u{200d}💻";
        let text = Text::from_str(&format!("漢{joiners}{emoji}\t!"));
        let p = p(80);
        let after = "漢".len() + joiners.len();
        assert_eq!(current_column(&text, after, p.tab_width), n + 2);
        assert_eq!(move_to_column(&text, 0, n + 2, p.tab_width), (after, n + 2));
        let start = row_start_of(&text, after, &p);
        let rows = rows_from(&text, start, 1, &p);
        let row = &rows[0];
        let i = row.glyphs.iter().position(|g| g.pos == after).unwrap();
        assert_eq!(row.glyphs[i - 1].kind, GlyphKind::Glyphless);
        assert_eq!(row.glyphs[i].cells[0].as_str(), emoji);
        assert_eq!(row.glyphs[i].width, 2);
        assert_eq!(row.glyphs[i + 1].kind, GlyphKind::Tab);
        assert_eq!(row.line_col + row.end_col, n + 7);
    }

    fn p(width: usize) -> Params {
        Params {
            width,
            word_wrap: false,
            tab_width: 4,
            truncate: false,
            hscroll: 0,
            long_line: 0,
            folds: std::sync::Arc::from([]),
            displays: std::sync::Arc::from([]),
            hint_faces: std::sync::Arc::from([]),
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

    /// `# A`, hidden from its end to the end of `b`'s line, as an outline
    /// fold hides a subtree.
    fn folded() -> (Text, Params) {
        let t = Text::from_str("# A\nbody\nb\n# C\n");
        let mut p = p(20);
        let fold: std::ops::Range<usize> = 3..10;
        p.folds = std::iter::once(fold).collect();
        (t, p)
    }

    #[test]
    fn hidden_text_shows_as_an_ellipsis() {
        for truncate in [false, true] {
            let (t, mut p) = folded();
            p.truncate = truncate;
            let rows = rows_from(&t, 0, 3, &p);
            let texts: Vec<String> = rows.iter().map(row_text).collect();
            assert_eq!(texts, ["# A...", "# C", ""], "truncate {truncate}");
            let dots = &rows[0].glyphs[3];
            assert_eq!(
                (dots.kind, dots.pos, dots.end),
                (GlyphKind::Ellipsis, 3, 10)
            );
            // The row ends at the newline after the hidden text.
            assert_eq!((rows[0].eol, rows[0].end), (Some(10), 11));
        }
    }

    #[test]
    fn a_visible_line_spans_its_hidden_text() {
        let (t, p) = folded();
        for pos in [0, 3, 5, 9, 10] {
            assert_eq!(vis_bol(&t, pos, &p), 0, "{pos}");
            assert_eq!(vis_eol(&t, pos, &p), 10, "{pos}");
            assert_eq!(row_start_of(&t, pos, &p), 0, "{pos}");
        }
        assert_eq!(vis_bol(&t, 11, &p), 11);
        // Moving by rows passes over it, both ways.
        assert_eq!(vertical_motion(&t, 1, 1, 1, &p).0, 12);
        assert_eq!(vertical_motion(&t, 12, -1, 1, &p).0, 1);
        assert_eq!(rows_back(&t, 11, 1, &p), (0, 1));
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
    fn char_columns_match_glyphs() {
        for g in [
            "a", "\t", "\x01", "\x7f", "\u{85}", "\u{a0}", "\u{ad}", "\u{2011}", "\u{200b}", "中",
            "e\u{301}", "\u{301}", "👍🏽", "🇨🇦",
        ] {
            for col in 0..5 {
                assert_eq!(
                    char_columns(g, col, 4),
                    glyph_for(g, col, 4).1.len(),
                    "{g:?} at {col}"
                );
            }
        }
    }

    #[test]
    fn columns_across_plain_runs_and_chunks() {
        let mut s = "x".repeat(5000);
        s.push_str("e\u{301}\tz");
        s.push_str(&"y".repeat(3000));
        let t = Text::from_str(&s);
        assert_eq!(current_column(&t, 5000, 4), 5000);
        assert_eq!(current_column(&t, 5000 + 3, 4), 5001);
        assert_eq!(current_column(&t, 5000 + 4, 4), 5004);
        assert_eq!(current_column(&t, t.len(), 4), 8005);
        assert_eq!(move_to_column(&t, 0, 5002, 4), (5004, 5004));
        assert_eq!(move_to_column(&t, 0, 6000, 4), (6000, 6000));
        assert_eq!(move_to_column(&t, 0, 99_999, 4), (t.len(), 8005));
    }

    /// Going back a row from a segment of a long line goes to the
    /// segment before by its last character, which may be more than a
    /// byte: random keys typed 240,402 `é` on a line.
    #[test]
    fn rows_back_crosses_segments_of_wide_characters() {
        let t = Text::from_str(&format!("{}\n", "é".repeat(400)));
        let mut q = p(10);
        q.long_line = 100;
        let second = segment_start(&t, 400, &q);
        assert!(second > 0 && second < 400);
        let (start, moved) = rows_back(&t, second, 1, &q);
        assert_eq!(moved, 1);
        assert!(start < second);
        assert_eq!(rows_from(&t, start, 2, &q)[1].start, second);
    }

    // Fuzz seed 3962741501 resized to 1x1 and then 3x3 with a 42 KB
    // line. The batch oracle has no screen rows to lay out.
    #[test]
    fn a_narrow_window_bounds_layout_below_the_byte_threshold() {
        let text = Text::from_str(&"x".repeat(42_000));
        for width in [1, 3] {
            let mut q = p(width);
            q.long_line = 50_000;
            let columns = width.saturating_sub(1).max(1);
            let start = segment_start(&text, text.len(), &q);
            assert!(text.len() - start <= columns * SEGMENT_ROWS);
            assert_eq!(rows_back(&text, start, 1, &q), (start - columns, 1));
            assert_eq!(rows_from(&text, start - columns, 2, &q)[1].start, start);
        }
    }

    #[test]
    fn long_lines_are_laid_out_in_segments() {
        let mut q = p(11);
        q.long_line = 100;
        let mut s = "x".repeat(2500);
        s.push('\n');
        s.push_str("tail");
        let t = Text::from_str(&s);
        // Segments of 10-column rows break where the rows would anyway.
        let n = 10 * SEGMENT_ROWS;
        assert_eq!(segment_start(&t, n - 1, &q), 0);
        assert_eq!(segment_start(&t, n, &q), n);
        assert_eq!(segment_start(&t, 2500, &q), 2499 / n * n);
        let rows = line_rows(&t, n, &q);
        assert_eq!(rows.len(), SEGMENT_ROWS);
        let last = rows.last().unwrap();
        assert!(last.segment_end && last.continued);
        assert_eq!(last.end, 2 * n);
        assert_eq!(row_start_of(&t, n + 234, &q), n + 230);
        assert_eq!(vertical_motion(&t, n - 5, 1, 3, &q), (n + 3, 1));
        assert_eq!(vertical_motion(&t, n + 3, -1, 3, &q), (n - 7, -1));
        assert_eq!(vertical_motion(&t, 2495, 1, 0, &q), (2501, 1));
        assert_eq!(rows_back(&t, 2 * n, 3, &q), (2 * n - 30, 3));
        assert_eq!(rows_back(&t, 2501, 1, &q), (2490, 1));
        let rows = rows_from(&t, 2 * n - 10, 3, &q);
        assert_eq!(
            rows.iter().map(|r| r.start).collect::<Vec<_>>(),
            [2 * n - 10, 2 * n, 2 * n + 10]
        );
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

    #[test]
    fn display_text_wider_than_the_row_wraps() {
        // `b` shows as a hint and itself, 12 columns, in rows of 4 (the
        // last column is for `\`).
        let t = Text::from_str("ab c\n");
        let mut q = p(5);
        q.displays = std::iter::once((1..2, CompactString::from("0123456789:b"))).collect();
        q.hint_faces = std::iter::once((1, 0..11, "eglot-type-hint-face")).collect();
        let rows = line_rows(&t, 0, &q);
        let texts: Vec<String> = rows.iter().map(row_text).collect();
        assert_eq!(texts, ["a012", "3456", "789:", "b c"]);
        assert_eq!(rows[1].start, 1);
        assert_eq!(rows[3].start, 1);
        // Point on `b` is in the row that shows it.
        assert_eq!(row_start_of(&t, 1, &q), 1);
        assert_eq!(row_index_of(&rows, 1), Some(3));
        let from = rows_from(&t, 0, 4, &q);
        assert_eq!(from.iter().map(row_text).collect::<Vec<_>>(), texts);
        // Rows from the hint's position go on where the line's rows do.
        assert_eq!(row_text(&rows_from(&t, 1, 1, &q)[0]), "3456");
    }
}
