//! The screen grid that redisplay produces and the terminal layer draws
//! (design §13.8).

use compact_str::CompactString;
use unicode_width::UnicodeWidthStr;

/// A terminal color, already approximated to what the terminal supports.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Color {
    /// A 24-bit color, for truecolor terminals.
    Rgb(u8, u8, u8),
    /// An xterm palette index: 0-7 ANSI, 8-15 bright, 16-255 the 256-color
    /// cube and grays.
    Indexed(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum UnderlineStyle {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// Fully resolved display attributes of a cell. `None` colors mean the
/// terminal's default foreground or background.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Style {
    pub fg: Option<Color>,
    pub bg: Option<Color>,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: UnderlineStyle,
    pub underline_color: Option<Color>,
    pub inverse: bool,
    pub strike: bool,
}

/// One screen cell. `text` is one grapheme cluster, or empty for the second
/// cell of a wide character.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Cell {
    pub text: CompactString,
    pub style: Style,
}

impl Default for Cell {
    fn default() -> Cell {
        Cell {
            text: CompactString::const_new(" "),
            style: Style::default(),
        }
    }
}

impl Cell {
    pub fn is_continuation(&self) -> bool {
        self.text.is_empty()
    }
}

/// A full screen of cells plus the cursor position as `(col, row)`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Grid {
    pub width: u16,
    pub height: u16,
    pub cells: Vec<Cell>,
    pub cursor: Option<(u16, u16)>,
}

impl Grid {
    pub fn new(width: u16, height: u16) -> Grid {
        Grid {
            width,
            height,
            cells: vec![Cell::default(); width as usize * height as usize],
            cursor: None,
        }
    }

    /// The top left `width` by `height` cells: what a frame of that size
    /// shows of a larger screen, with blanks where the screen is smaller.
    /// A wide character cut in half at the right edge becomes a space.
    pub fn crop(&self, width: u16, height: u16) -> Grid {
        let mut g = Grid::new(width, height);
        for row in 0..height.min(self.height) {
            for col in 0..width.min(self.width) {
                let cut = col + 1 == width
                    && col + 1 < self.width
                    && self.cell(col + 1, row).is_continuation();
                if !cut {
                    *g.cell_mut(col, row) = self.cell(col, row).clone();
                }
            }
        }
        g.cursor = self
            .cursor
            .filter(|&(col, row)| col < width && row < height);
        g
    }

    pub fn cell(&self, col: u16, row: u16) -> &Cell {
        &self.cells[row as usize * self.width as usize + col as usize]
    }

    pub fn cell_mut(&mut self, col: u16, row: u16) -> &mut Cell {
        &mut self.cells[row as usize * self.width as usize + col as usize]
    }

    pub fn row(&self, row: u16) -> &[Cell] {
        let w = self.width as usize;
        &self.cells[row as usize * w..(row as usize + 1) * w]
    }

    /// Writes `s` starting at `(col, row)`, one cell per grapheme (two for
    /// wide ones), clipping at `limit` (exclusive). Returns the column after
    /// the last cell written.
    pub fn put_str(&mut self, mut col: u16, row: u16, limit: u16, s: &str, style: Style) -> u16 {
        use unicode_segmentation::UnicodeSegmentation;
        let limit = limit.min(self.width);
        for g in s.graphemes(true) {
            let w = g.width().max(1) as u16;
            if col + w > limit {
                break;
            }
            *self.cell_mut(col, row) = Cell {
                text: g.into(),
                style,
            };
            for i in 1..w {
                *self.cell_mut(col + i, row) = Cell {
                    text: CompactString::default(),
                    style,
                };
            }
            col += w;
        }
        col
    }

    /// Fills `cols` of `row` with `c`.
    pub fn fill(&mut self, cols: std::ops::Range<u16>, row: u16, c: &str, style: Style) {
        for col in cols {
            *self.cell_mut(col, row) = Cell {
                text: c.into(),
                style,
            };
        }
    }

    /// The text of one row, with wide characters' second cells dropped.
    pub fn row_text(&self, row: u16) -> String {
        let mut s = String::new();
        for cell in self.row(row) {
            s.push_str(&cell.text);
        }
        s
    }

    /// The grid as text, one line per row with trailing spaces removed, as
    /// used in snapshots and the terminal oracle.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for row in 0..self.height {
            out.push_str(self.row_text(row).trim_end());
            out.push('\n');
        }
        out
    }
}
