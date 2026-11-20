//! Feeds the renderer's output into the `vt100` terminal emulator and checks
//! that the emulated screen shows the grid: after full repaints, after long
//! runs of incremental diffs, with wide characters, styles and resizes.

use noel_core::{Cell, Color, Grid, Style, UnderlineStyle};
use noel_tty::Renderer;
use unicode_width::UnicodeWidthStr;

/// A small deterministic PRNG (xorshift64*), so failures reproduce.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// Graphemes to draw with: narrow, wide (2 columns), and blank.
const TEXT: &[&str] = &[
    "a", "b", "x", "Z", "-", " ", " ", " ", "é", "λ", "中", "あ", "🙂", "語",
];

/// Styles to draw with. vt100 can't show bold and dim at once, so no style
/// has both.
fn styles() -> Vec<Style> {
    let d = Style::default();
    vec![
        d,
        d,
        Style {
            bold: true,
            fg: Some(Color::Indexed(1)),
            ..d
        },
        Style {
            dim: true,
            bg: Some(Color::Indexed(200)),
            ..d
        },
        Style {
            italic: true,
            underline: UnderlineStyle::Single,
            fg: Some(Color::Indexed(12)),
            ..d
        },
        Style {
            inverse: true,
            fg: Some(Color::Rgb(10, 200, 30)),
            bg: Some(Color::Rgb(0, 0, 0)),
            ..d
        },
        Style {
            underline: UnderlineStyle::Curly,
            underline_color: Some(Color::Rgb(255, 0, 0)),
            ..d
        },
        Style {
            strike: true,
            bg: Some(Color::Indexed(4)),
            ..d
        },
        Style {
            bold: true,
            underline: UnderlineStyle::Double,
            underline_color: Some(Color::Indexed(100)),
            fg: Some(Color::Indexed(255)),
            ..d
        },
        Style {
            bg: Some(Color::Indexed(9)),
            ..d
        },
        // Near neighbors of the bold red style, so that turning bold off
        // is cheaper as a diff than as a reset.
        Style {
            fg: Some(Color::Indexed(1)),
            ..d
        },
        Style {
            dim: true,
            fg: Some(Color::Indexed(1)),
            ..d
        },
    ]
}

/// Repairs what random edits break: a wide character must be followed by
/// exactly one continuation cell, and a continuation must follow a wide
/// character.
fn make_well_formed(grid: &mut Grid) {
    for row in 0..grid.height {
        let mut col = 0;
        while col < grid.width {
            let cell = grid.cell(col, row).clone();
            let wide = cell.text.width() == 2;
            let next_is_cont = col + 1 < grid.width && grid.cell(col + 1, row).is_continuation();
            if cell.is_continuation() || (wide && !next_is_cont) {
                grid.cell_mut(col, row).text = " ".into();
                col += 1;
            } else if wide {
                col += 2;
            } else {
                col += 1;
            }
        }
    }
}

fn random_text(rng: &mut Rng, max: usize) -> String {
    (0..1 + rng.below(max)).map(|_| *rng.pick(TEXT)).collect()
}

/// Changes a few random things about `grid`.
fn mutate(rng: &mut Rng, grid: &mut Grid, styles: &[Style]) {
    let (w, h) = (grid.width, grid.height);
    for _ in 0..1 + rng.below(6) {
        let row = rng.below(h as usize) as u16;
        let col = rng.below(w as usize) as u16;
        match rng.below(6) {
            0 | 1 => {
                let text = random_text(rng, 8);
                grid.put_str(col, row, w, &text, *rng.pick(styles));
            }
            2 => {
                // Blank the rest of a row, as when a line gets shorter.
                grid.fill(col..w, row, " ", Style::default());
            }
            3 => {
                // Restyle a run, keeping the text.
                let style = *rng.pick(styles);
                let end = (col + 1 + rng.below(10) as u16).min(w);
                for c in col..end {
                    grid.cell_mut(c, row).style = style;
                }
            }
            4 => {
                // Overwrite one cell, maybe half of a wide character.
                *grid.cell_mut(col, row) = Cell {
                    text: (*rng.pick(&["q", " ", "ü"])).into(),
                    style: *rng.pick(styles),
                };
            }
            _ => {
                grid.cursor = if rng.chance(80) {
                    Some((col, row))
                } else {
                    None
                };
            }
        }
    }
    make_well_formed(grid);
}

fn random_grid(rng: &mut Rng, w: u16, h: u16, styles: &[Style]) -> Grid {
    let mut grid = Grid::new(w, h);
    for row in 0..h {
        let mut col = rng.below(w as usize) as u16 / 2;
        while col < w {
            let text = random_text(rng, 12);
            col = grid.put_str(col, row, w, &text, *rng.pick(styles)) + rng.below(4) as u16;
        }
    }
    grid.cursor = rng
        .chance(85)
        .then(|| (rng.below(w as usize) as u16, rng.below(h as usize) as u16));
    make_well_formed(&mut grid);
    grid
}

fn vt_color(color: Option<Color>) -> vt100::Color {
    match color {
        None => vt100::Color::Default,
        Some(Color::Indexed(n)) => vt100::Color::Idx(n),
        Some(Color::Rgb(r, g, b)) => vt100::Color::Rgb(r, g, b),
    }
}

/// Checks that the emulated screen shows `grid`, cell by cell.
fn assert_screen(parser: &vt100::Parser, grid: &Grid, context: &str) {
    let screen = parser.screen();
    assert_eq!(screen.size(), (grid.height, grid.width), "{context}: size");
    for row in 0..grid.height {
        for col in 0..grid.width {
            let cell = grid.cell(col, row);
            let vt = screen.cell(row, col).unwrap();
            // Formatting the message is slow, so only do it on failure.
            let check = |ok: bool, what: &str| {
                assert!(
                    ok,
                    "{context}: {what} at ({col}, {row}): expected {cell:?}, got {vt:?} in\n{}\n\
                     screen:\n{}",
                    grid.to_text(),
                    screen.contents()
                );
            };
            if cell.is_continuation() {
                check(vt.is_wide_continuation(), "continuation");
                continue;
            }
            let text = if vt.has_contents() {
                vt.contents()
            } else {
                " "
            };
            check(text == cell.text.as_str(), "text");
            let wide = col + 1 < grid.width && grid.cell(col + 1, row).is_continuation();
            check(vt.is_wide() == wide, "wide");
            let s = &cell.style;
            check(vt.fgcolor() == vt_color(s.fg), "fg");
            check(vt.bgcolor() == vt_color(s.bg), "bg");
            check(vt.bold() == s.bold, "bold");
            check(vt.dim() == s.dim, "dim");
            check(vt.italic() == s.italic, "italic");
            check(vt.inverse() == s.inverse, "inverse");
            // vt100 only knows plain underlines; `4:N` styles are invisible
            // to it.
            match s.underline {
                UnderlineStyle::None => check(!vt.underline(), "no underline"),
                UnderlineStyle::Single => check(vt.underline(), "underline"),
                _ => {}
            }
        }
    }
    match grid.cursor {
        Some((col, row)) => {
            assert!(!screen.hide_cursor(), "{context}: cursor shown");
            assert_eq!(screen.cursor_position(), (row, col), "{context}: cursor");
        }
        None => assert!(screen.hide_cursor(), "{context}: cursor hidden"),
    }
}

fn draw(renderer: &mut Renderer, parser: &mut vt100::Parser, grid: &Grid, full: bool) {
    let mut out = Vec::new();
    renderer.render(grid, full, &mut out);
    parser.process(&out);
}

#[test]
fn full_repaints() {
    let styles = styles();
    for seed in 0..100 {
        let mut rng = Rng::new(seed);
        let (w, h) = (1 + rng.below(40) as u16, 1 + rng.below(12) as u16);
        let grid = random_grid(&mut rng, w, h, &styles);
        let mut parser = vt100::Parser::new(h, w, 0);
        let mut renderer = Renderer::new(rng.chance(50));
        draw(&mut renderer, &mut parser, &grid, false);
        assert_screen(&parser, &grid, &format!("seed {seed}"));
    }
}

#[test]
fn incremental_diffs() {
    let styles = styles();
    for seed in 0..300 {
        let mut rng = Rng::new(1000 + seed);
        let (mut w, mut h) = (1 + rng.below(40) as u16, 1 + rng.below(12) as u16);
        let mut grid = random_grid(&mut rng, w, h, &styles);
        let mut parser = vt100::Parser::new(h, w, 0);
        // Start from a screen with junk on it, as a real terminal might.
        // (Without wrapping: vt100 panics when a 1-row screen scrolls.)
        if w >= 4 {
            parser.process(format!("\x1b[31mjunk\x1b[{h};1H\x1b[44mx\x1b[0m").as_bytes());
        }
        let mut renderer = Renderer::new(rng.chance(50));
        draw(&mut renderer, &mut parser, &grid, false);
        for frame in 0..40 {
            let context = format!("seed {seed} frame {frame}");
            let full = match rng.below(40) {
                0 => {
                    // A resize: the terminal changes size and the next
                    // grid has the new size.
                    w = 1 + rng.below(40) as u16;
                    h = 1 + rng.below(12) as u16;
                    parser.screen_mut().set_size(h, w);
                    grid = random_grid(&mut rng, w, h, &styles);
                    false
                }
                1 => {
                    grid = random_grid(&mut rng, w, h, &styles);
                    false
                }
                2 => true,
                _ => {
                    mutate(&mut rng, &mut grid, &styles);
                    false
                }
            };
            draw(&mut renderer, &mut parser, &grid, full);
            assert_screen(&parser, &grid, &context);
        }
    }
}

#[test]
fn wide_characters() {
    let d = Style::default();
    let red = Style {
        fg: Some(Color::Indexed(1)),
        ..d
    };
    let mut renderer = Renderer::new(false);
    let mut parser = vt100::Parser::new(2, 6, 0);
    let mut grid = Grid::new(6, 2);
    let steps: &[&dyn Fn(&mut Grid)] = &[
        &|g| {
            g.put_str(0, 0, 6, "a中b語", d);
        },
        // A narrow character over the right half of a wide one.
        &|g| {
            *g.cell_mut(2, 0) = Cell {
                text: "x".into(),
                style: d,
            };
            *g.cell_mut(1, 0) = Cell {
                text: " ".into(),
                style: d,
            };
        },
        // A wide character over two narrow ones, shifted by one column.
        &|g| {
            g.put_str(2, 0, 6, "中", d);
        },
        // The same wide character in another color.
        &|g| {
            g.put_str(2, 0, 6, "中", red);
        },
        // A wide character in the last two columns, then replaced by
        // narrow ones.
        &|g| {
            g.put_str(4, 0, 6, "あ", red);
        },
        &|g| {
            g.put_str(4, 0, 6, "zz", d);
        },
        // Wide characters in a different row and the cursor on one.
        &|g| {
            g.put_str(0, 1, 6, "語語語", d);
            g.cursor = Some((2, 1));
        },
        &|g| {
            g.put_str(1, 1, 6, "ab", d);
            make_well_formed(g);
        },
    ];
    for (i, step) in steps.iter().enumerate() {
        step(&mut grid);
        draw(&mut renderer, &mut parser, &grid, false);
        assert_screen(&parser, &grid, &format!("step {i}"));
    }
}

#[test]
fn malformed_grids_do_not_break_later_frames() {
    let d = Style::default();
    let mut renderer = Renderer::new(true);
    let mut parser = vt100::Parser::new(2, 4, 0);
    let mut bad = Grid::new(4, 2);
    // A continuation with no wide character, a wide character with no
    // continuation (in the last column, too), and control characters.
    bad.cell_mut(0, 0).text = "".into();
    bad.cell_mut(1, 0).text = "中".into();
    bad.cell_mut(3, 0).text = "語".into();
    bad.cell_mut(0, 1).text = "\x1b".into();
    bad.cell_mut(1, 1).text = "\u{301}".into();
    let mut out = Vec::new();
    renderer.render(&bad, false, &mut out);
    parser.process(&out);
    assert_eq!(parser.screen().contents(), " ? ?\n? \u{301}");
    let mut good = Grid::new(4, 2);
    good.put_str(0, 0, 4, "ok", d);
    good.cursor = Some((1, 1));
    draw(&mut renderer, &mut parser, &good, true);
    assert_screen(&parser, &good, "after a malformed grid");
}

#[test]
fn scroll_region_moves_rows_with_decstbm_and_saves_bytes() {
    let d = Style::default();
    let mode = Style {
        fg: Some(Color::Indexed(7)),
        bg: Some(Color::Indexed(236)),
        ..d
    };
    let accent = Style {
        fg: Some(Color::Indexed(12)),
        bold: true,
        ..d
    };

    let build = |top_offset: usize, bot_offset: usize| {
        let mut g = Grid::new(80, 24);
        // Top window: rows 0..11, mode line on row 11.
        for r in 0..11u16 {
            let line = format!(
                "top line {:02}: 漢字 some long line content with padding for scrolling {:02}",
                top_offset + r as usize,
                top_offset + r as usize
            );
            g.put_str(0, r, 80, &line, if r % 2 == 0 { d } else { accent });
        }
        g.fill(0..80, 11, "-", mode);
        g.put_str(
            0,
            11,
            80,
            "-UU-:--- F1  top.rs        All L1     (Rust) ",
            mode,
        );
        // Bottom window: rows 12..22, mode line on row 22, echo on row 23.
        for r in 0..10u16 {
            let line = format!(
                "bot line {:02}: another long line of code in the second split window {:02}",
                bot_offset + r as usize,
                bot_offset + r as usize
            );
            g.put_str(0, 12 + r, 80, &line, d);
        }
        g.fill(0..80, 22, "-", mode);
        g.put_str(
            0,
            22,
            80,
            "-UU-:--- F1  bot.rs        All L1     (Rust) ",
            mode,
        );
        g.cursor = Some((4, 5));
        g
    };

    let mut renderer = Renderer::new(true);
    let mut parser = vt100::Parser::new(24, 80, 0);

    // Initial full frame.
    let g0 = build(0, 100);
    draw(&mut renderer, &mut parser, &g0, false);
    assert_screen(&parser, &g0, "initial");

    // Scroll top window UP by 2 lines (bottom window stays put).
    let g1 = build(2, 100);
    let mut out = Vec::new();
    renderer.render(&g1, false, &mut out);
    let s = String::from_utf8_lossy(&out);
    assert!(
        s.contains("\x1b[1;11r\x1b[2S\x1b[r"),
        "expected DECSTBM + SU for top window, got: {s:?}"
    );
    assert!(
        out.len() < 350,
        "scroll up should emit far fewer bytes than repainting 11 rows (got {} bytes)",
        out.len()
    );
    parser.process(&out);
    assert_screen(&parser, &g1, "after top scroll up");

    // Scroll bottom window DOWN by 3 lines (top window stays put).
    let g2 = build(2, 97);
    out.clear();
    renderer.render(&g2, false, &mut out);
    let s = String::from_utf8_lossy(&out);
    assert!(
        s.contains("\x1b[13;22r\x1b[3T\x1b[r"),
        "expected DECSTBM + SD for bottom window, got: {s:?}"
    );
    assert!(
        out.len() < 400,
        "scroll down should emit far fewer bytes than repainting 10 rows (got {} bytes)",
        out.len()
    );
    parser.process(&out);
    assert_screen(&parser, &g2, "after bottom scroll down");

    // Scroll both windows in opposite directions on the same frame.
    let g3 = build(1, 99);
    out.clear();
    renderer.render(&g3, false, &mut out);
    parser.process(&out);
    assert_screen(&parser, &g3, "after simultaneous opposite scrolls");
}
