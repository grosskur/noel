//! Redisplay: editor state to a [`Grid`] (design §13.3).

pub mod layout;
pub mod modeline;

use crate::editor::Editor;
use crate::face::Face;
use crate::grid::{Cell, Grid, Style};
use crate::settings::s;
use crate::window::{Rect, RowInfo, WindowId};
use layout::{GlyphKind, Params, Row};

/// Layout parameters for window `w` with a text area `width` wide.
pub fn params(ed: &Editor, w: WindowId, width: usize) -> Params {
    let b = ed.win(w).buffer;
    let tw = ed.get_in::<s::TabWidth>(b).max(1) as usize;
    let total_width = ed.tree.rect(w).map_or(width, |r| r.w as usize);
    let partial = ed.get::<s::TruncatePartialWidthWindows>() as usize;
    let truncate = ed.get_in::<s::TruncateLines>(b)
        || (partial > 0 && total_width < partial && total_width < ed.tree.width as usize);
    let markup = crate::commands::outline::displays(ed.buf(b));
    let (displays, hint_faces) = crate::lsp::decorations::with_hints(ed, b, markup);
    Params {
        width,
        tab_width: tw,
        truncate,
        word_wrap: ed.get_in::<s::WordWrap>(b),
        hscroll: if truncate { ed.win(w).hscroll } else { 0 },
        long_line: ed.get::<s::LongLineThreshold>().max(0) as usize,
        folds: if ed.buf(b).folds.is_empty() {
            std::sync::Arc::from([])
        } else {
            crate::commands::outline::hidden(ed.buf(b)).into()
        },
        displays,
        hint_faces,
    }
}

/// The text area of window `w`: width (without the divider) and height
/// (without the mode line and header line).
pub fn text_area(ed: &Editor, w: WindowId) -> (usize, usize) {
    if w == ed.mini_window {
        return (ed.tree.width as usize, ed.mini_height as usize);
    }
    let Some(r) = ed.tree.rect(w) else {
        return (ed.tree.width as usize, 1);
    };
    let divider = if r.x + r.w < ed.tree.width { 1 } else { 0 };
    let header = if ed.buf(ed.win(w).buffer).header_line.is_some() {
        1
    } else {
        0
    };
    let margin = margin_width(ed, w);
    (
        (r.w as usize).saturating_sub(divider + margin).max(1),
        (r.h as usize).saturating_sub(1 + header).max(1),
    )
}

/// The width of window `w`'s left margin: flymake's indicators take one
/// column on a terminal (design §27.5).
pub fn margin_width(ed: &Editor, w: WindowId) -> usize {
    if w == ed.mini_window {
        return 0;
    }
    let Some(r) = ed.tree.rect(w) else { return 0 };
    let m = crate::lsp::flymake::margin_width(ed, ed.win(w).buffer);
    if (r.w as usize) > m + 2 { m } else { 0 }
}

/// Makes sure window `w` shows its point, moving the window start the
/// way `scroll-conservatively` above 100 does: by the fewest rows
/// possible, recentering only if point is very far away (design §13.6).
pub fn keep_point_visible(ed: &mut Editor, w: WindowId) {
    adjust_window(ed, w);
}

/// When point is already visible, the rows used to decide scrolling
/// are exactly those redisplay needs. Only reuse them within this frame.
fn adjust_window(ed: &mut Editor, w: WindowId) -> Option<(Params, Vec<Row>)> {
    let (width, height) = text_area(ed, w);
    let p = params(ed, w, width);
    let b = ed.win(w).buffer;
    let pt = ed.window_point(w);
    let text = &ed.buf(b).text;
    // An unselected window keeps its first character when a resize
    // changes line breaks. Selecting it aligns the row to the new width.
    // Hidden text can make a saved start inaccessible in either window.
    let mut start = ed.window_start(w);
    if w == ed.selected || !p.folds.is_empty() || !p.displays.is_empty() {
        start = layout::row_start_of(text, start, &p);
    }
    let rows = layout::rows_from(text, start, height, &p);
    let visible = point_row(&rows, pt, text.point_max()).is_some();
    if ed.win(w).force_start {
        ed.win_mut(w).force_start = false;
        ed.set_window_start(w, start);
        if !visible {
            // Point must move into the window instead.
            let target = if pt < start {
                rows.first().map_or(start, |r| r.start)
            } else {
                rows.last().map_or(start, |r| r.start)
            };
            ed.set_window_point(w, target);
        }
        return Some((p, rows));
    }
    if w == ed.selected {
        auto_hscroll(ed, w, &p, pt);
    }
    if visible {
        ed.set_window_start(w, start);
        return (p.hscroll == ed.win(w).hscroll).then_some((p, rows));
    }
    let text = &ed.buf(b).text;
    let conservative = ed.get::<s::ScrollConservatively>() as usize;
    let margin = (ed.get::<s::ScrollMargin>() as usize).min(height.saturating_sub(1) / 2);
    let pt_row = layout::row_start_of(text, pt, &p);
    let line_distance = text.line_of(pt).abs_diff(text.line_of(start));
    if pt < start {
        start = if line_distance > conservative.max(1) && conservative <= 100
            || line_distance > conservative
        {
            layout::rows_back(text, pt_row, height / 2, &p).0
        } else {
            layout::rows_back(text, pt_row, margin, &p).0
        };
    } else {
        // Below: scroll just enough, if that's at most
        // `scroll-conservatively` lines (any number past 100), else
        // recenter.
        let just = layout::rows_back(text, pt_row, height.saturating_sub(1 + margin), &p).0;
        let amount = text.line_of(just).saturating_sub(text.line_of(start));
        start = if amount > conservative && conservative <= 100 {
            layout::rows_back(text, pt_row, height / 2, &p).0
        } else {
            just
        };
    }
    ed.set_window_start(w, start);
    None
}

/// Scrolls a truncating window horizontally to keep point visible
/// (`auto-hscroll-mode`).
fn auto_hscroll(ed: &mut Editor, w: WindowId, p: &Params, pt: usize) {
    if !p.truncate {
        if ed.win(w).hscroll != 0 {
            ed.win_mut(w).hscroll = 0;
        }
        return;
    }
    let b = ed.win(w).buffer;
    let text = &ed.buf(b).text;
    let col = layout::current_column(text, pt, p.tab_width);
    let hs = ed.win(w).hscroll;
    let margin = ed.get::<s::HscrollMargin>() as usize;
    let avail = p.width.saturating_sub(1);
    let step = ed.get::<s::HscrollStep>() as usize;
    let new = if col < hs + if hs > 0 { margin.min(col) } else { 0 }
        || col >= hs + avail.saturating_sub(margin)
    {
        if col < avail.saturating_sub(margin) {
            0
        } else if step == 0 {
            // Center point horizontally, as hscroll-step 0 does, except
            // that at the end of a line Emacs leaves 4 columns after it.
            let at_eol = ed.buf(b).text.line_limit(pt) == pt;
            if at_eol {
                col.saturating_sub(p.width.saturating_sub(4))
            } else {
                col.saturating_sub(avail / 2)
            }
        } else {
            // Point `hscroll-margin` columns from the right edge.
            col.saturating_sub(avail.saturating_sub(margin))
        }
    } else {
        hs
    };
    ed.win_mut(w).hscroll = new;
}

/// Whether the rows reach the end of the buffer: the last character is
/// shown (Emacs's `window_end_pos` test for `All` and `Bot`).
pub fn end_visible(rows: &[Row], len: usize) -> bool {
    rows.last()
        .is_some_and(|r| r.eol == Some(len) || (r.eol.is_some() && r.end >= len))
}

/// The index of the row that shows `pt`.
pub fn point_row(rows: &[Row], pt: usize, len: usize) -> Option<usize> {
    let _ = len;
    layout::row_index_of(rows, pt)
}

/// Renders the frame.
pub fn render(ed: &mut Editor) -> Grid {
    #[cfg(debug_assertions)]
    if ed.debug_redisplay_panics > 0 {
        ed.debug_redisplay_panics -= 1;
        panic!("deliberate panic");
    }
    let (cols, rows) = ed.frontend.size();
    // The echo area's size decides the windows' sizes, so it comes first.
    let echo = echo_area_lines(ed, cols as usize);
    // The minibuffer window grows to fit (`resize-mini-windows`), up to a
    // quarter of the frame.
    let n = echo.0.len().min((rows as usize / 4).max(1)) as u16;
    // Whether the frame is the size it was, so only the echo area changes.
    let same_frame = ed.tree.width == cols
        && ed
            .last_grid
            .as_ref()
            .is_some_and(|g| g.width == cols && g.height == rows);
    if n != ed.mini_height && (n > ed.mini_height || ed.mini.is_none()) {
        ed.mini_height = n.max(1);
    }
    let want_h = rows.saturating_sub(ed.mini_height).max(1);
    if ed.tree.width != cols || ed.tree.height != want_h {
        let min = ed.min_size();
        if same_frame {
            ed.tree.set_height_for_echo_area(want_h, min);
        } else {
            ed.tree.set_size(cols.max(1), want_h, min);
        }
    }
    let leaves = ed.tree.rects();
    // Windows a frame is too small for reach past its edges, or into the
    // echo area's rows (`Node::resize`). They are drawn whole, and the
    // frame shows what fits, as a terminal shows what fits of Emacs's.
    // A window smaller than its own parts (a margin, a column of text and
    // a divider; a header line, a row of text and a mode line) draws
    // those past its rectangle too.
    let above = ed.tree.height.min(rows);
    let (all_cols, all_rows) = leaves.iter().fold((cols, above), |(c, r), (_, rect)| {
        (c.max(rect.x + rect.w.max(3)), r.max(rect.y + rect.h.max(3)))
    });
    let fit = (all_cols, all_rows) == (cols, above);
    let mut grid = if fit {
        Grid::new(cols, rows)
    } else {
        Grid::new(all_cols, all_rows)
    };
    let layouts: Vec<_> = leaves.iter().map(|&(w, _)| adjust_window(ed, w)).collect();
    let mut cursor = None;
    for (&(w, rect), layout) in leaves.iter().zip(layouts) {
        if let Some(c) = draw_window(ed, &mut grid, w, rect, layout) {
            cursor = Some(c);
        }
    }
    if !fit {
        grid = grid.crop(cols, above).crop(cols, rows);
        cursor = cursor.filter(|&(col, row)| col < cols && row < above);
    }
    let mini_cursor = draw_echo_area(&mut grid, echo, ed.mini_height);
    if ed.in_minibuffer() {
        cursor = mini_cursor;
    }
    grid.cursor = cursor;
    grid
}

/// Draws one window; returns the cursor position if it's selected.
fn draw_window(
    ed: &mut Editor,
    grid: &mut Grid,
    w: WindowId,
    rect: Rect,
    layout: Option<(Params, Vec<Row>)>,
) -> Option<(u16, u16)> {
    let (width, height) = text_area(ed, w);
    let margin = margin_width(ed, w);
    // The text starts after the margin.
    let tx = rect.x + margin as u16;
    let selected = w == ed.selected;
    let b = ed.win(w).buffer;
    let start = ed.window_start(w);
    let pt = ed.window_point(w);
    let (p, rows) = layout.unwrap_or_else(|| {
        let p = params(ed, w, width);
        let rows = layout::rows_from(&ed.buf(b).text, start, height, &p);
        (p, rows)
    });
    // Faces over ranges of text, lowest priority first.
    let visible = start..rows.last().map_or(start, |r| r.end);
    // A language server's layers (design §27): semantic tokens over the
    // syntax, then diagnostics.
    let tokens: Vec<(std::ops::Range<usize>, Face)> =
        crate::lsp::decorations::token_faces(ed, b, visible.clone())
            .into_iter()
            .map(|(r, fs)| {
                let f = fs
                    .iter()
                    .rev()
                    .fold(Face::default(), |f, n| f.merge(&ed.faces.face(n)));
                (r, f)
            })
            .collect();
    let diags: Vec<(std::ops::Range<usize>, Face)> =
        crate::lsp::flymake::faces(ed, b, visible.clone())
            .into_iter()
            .map(|(r, f)| (r, ed.faces.face(f)))
            .collect();
    // Syntax highlighting: sorted, non-overlapping spans, the lowest
    // layer. Reuses this window's cached resolved face spans when the buffer
    // tick, syntax tree generation, query generation, mode, markup visibility
    // and visible range haven't changed.
    let has_syntax = ed.buf(b).syntax.is_some();
    if let Some(st) = ed.buf(b).syntax.as_ref() {
        let text_tick = ed.buf(b).text.tick();
        let syntax_gen = st.generation();
        let query_gen = noel_syntax::query_generation();
        let lang = st.lang();
        let hide_markup = ed.buf(b).hide_markup;
        let fontify_colors = match lang {
            noel_syntax::Lang::Css | noel_syntax::Lang::Scss => ed.get_in::<s::CssFontifyColors>(b),
            lang if lang.is_page() => ed.get_in::<s::MhtmlTsModeCssFontifyColors>(b),
            _ => false,
        };
        let treesit = ed.buf(b).mode.treesit();
        let dark = ed.faces.dark;
        // The same number of overrides can resolve to different faces
        // after a configuration change. Track the actual snapshot.
        let face_overrides = std::sync::Arc::clone(&ed.faces.overrides);
        let cached = ed.win(w).highlight_cache.as_ref().is_some_and(|c| {
            c.buffer == b
                && c.text_tick == text_tick
                && c.syntax_gen == syntax_gen
                && c.query_gen == query_gen
                && c.lang == lang
                && c.hide_markup == hide_markup
                && c.fontify_colors == fontify_colors
                && c.treesit == treesit
                && c.dark == dark
                && std::sync::Arc::ptr_eq(&c.face_overrides, &face_overrides)
                && c.range == visible
        });
        if !cached {
            let text = &ed.buf(b).text;
            let raw = if hide_markup {
                noel_syntax::markdown::highlight_markup(st, text, visible.clone(), true)
            } else {
                noel_syntax::highlight(st, text, visible.clone())
            };
            let mut spans: Vec<(std::ops::Range<usize>, Face)> = raw
                .into_iter()
                .map(|sp| {
                    // A line comment's face covers its newline, as the
                    // author's syntax-table modes fontify it, so the cell
                    // after the comment shows it too. Tree-sitter modes'
                    // queries say where their faces end.
                    let mut r = sp.range;
                    if !treesit
                        && sp.face.starts_with("font-lock-comment")
                        && text.char_at(r.end) == Some('\n')
                    {
                        r.end += 1;
                    }
                    let face = sp
                        .under
                        .iter()
                        .rev()
                        .fold(Face::default(), |f, u| f.merge(&ed.faces.face(u)))
                        .merge(&ed.faces.face(sp.face));
                    (r, face)
                })
                .collect();
            // A CSS color is shown on itself, in place of its face, as
            // css-mode puts a face of the two colors over font-lock's.
            if fontify_colors {
                let swatches = noel_syntax::color_swatches(st, text, visible.clone())
                    .into_iter()
                    .map(|sw| {
                        let face = Face {
                            bg: Some(sw.bg),
                            fg: Some(sw.fg),
                            ..Face::default()
                        };
                        (sw.range, face)
                    })
                    .collect();
                spans = noel_syntax::overlay(spans, swatches);
            }
            ed.win_mut(w).highlight_cache = Some(crate::window::HighlightCache {
                buffer: b,
                text_tick,
                syntax_gen,
                query_gen,
                lang,
                hide_markup,
                fontify_colors,
                treesit,
                dark,
                face_overrides,
                range: visible.clone(),
                spans: spans.into(),
            });
        }
    } else {
        ed.win_mut(w).highlight_cache = None;
    }
    let syntax_spans: std::sync::Arc<[(std::ops::Range<usize>, Face)]> = if has_syntax {
        ed.win(w).highlight_cache.as_ref().map_or_else(
            || std::sync::Arc::from([]),
            |c| std::sync::Arc::clone(&c.spans),
        )
    } else {
        std::sync::Arc::from([])
    };
    let syntax_face = |pos: usize| -> Option<&Face> {
        let i = syntax_spans.partition_point(|(r, _)| r.end <= pos);
        syntax_spans
            .get(i)
            .filter(|(r, _)| r.start <= pos)
            .map(|(_, f)| f)
    };
    // show-paren-mode: the brackets at point in the selected window, once
    // `show-paren-delay` has passed.
    let mut extra_names = Vec::new();
    if w == ed.selected
        && b == ed.current
        && ed.get::<s::ShowParenMode>()
        && !ed.buf(b).mode.is_special()
        && ed.paren_due.is_some_and(|t| std::time::Instant::now() >= t)
        && let Some(m) = ed.structure().paren_match(pt)
    {
        let face = if m.mismatch {
            "show-paren-mismatch"
        } else {
            "show-paren-match"
        };
        extra_names.push((m.here, face));
        if let Some(there) = m.there {
            extra_names.push((there, face));
        }
    }
    // hi-lock's faces, over syntax highlighting, and over the region and
    // text properties too if they are overlays'.
    let hi: Vec<(std::ops::Range<usize>, Face, bool)> =
        crate::commands::hilock::faces(ed, w, visible.clone())
            .into_iter()
            .map(|(r, f, overlay)| (r, ed.faces.face(f), overlay))
            .collect();
    let hi_at = |pos: usize, overlay: bool| {
        hi.iter()
            .filter(move |(r, _, o)| *o == overlay && r.start <= pos && pos < r.end)
            .map(|(_, f, _)| f)
    };
    for r in crate::lsp::eldoc::highlights(ed, b) {
        if r.end > visible.start && r.start < visible.end {
            extra_names.push((r, "eglot-highlight-symbol-face"));
        }
    }
    if let Some(m) = &ed.mini
        && m.completions_window.is_some_and(|(cw, _)| cw == w)
        && let Some(range) = m.candidate_ranges.iter().find(|r| r.contains(&pt))
    {
        extra_names.push((range.clone(), "completions-highlight"));
    }
    extra_names.extend(ed.isearch_faces(w, visible.clone()));
    extra_names.extend(ed.replace_faces(w, visible));
    extra_names.extend(crate::compile::nav::highlight_faces(ed, w));
    let extra: Vec<(std::ops::Range<usize>, Face)> = extra_names
        .into_iter()
        .map(|(r, f)| (r, ed.faces.face(f)))
        .collect();
    let faces = &ed.faces;
    let header_rows = if ed.buf(b).header_line.is_some() {
        1
    } else {
        0
    };
    let text = &ed.buf(b).text;
    let active = selected
        || (ed.in_minibuffer() && ed.mini.as_ref().is_some_and(|m| m.selected_window == w));
    let region = if active && ed.get::<s::TransientMarkMode>() {
        ed.buf(b).region()
    } else {
        None
    };
    let rectangle = region
        .as_ref()
        .filter(|_| ed.buf(b).rectangle_mark)
        .map(|r| crate::commands::rectangle::Rectangle::new(ed.buf(b), r.clone(), p.tab_width));
    let region_face = faces.face("region");
    let escape = faces.face("escape-glyph");
    let nobreak = faces.face("nobreak-space");
    let glyphless = faces.face("glyphless-char");
    let len = text.point_max();
    let mut cursor = None;

    if let Some(h) = &ed.buf(b).header_line {
        let style = faces.style("header-line");
        grid.fill(rect.x..rect.x + width as u16, rect.y, " ", style);
        grid.put_str(rect.x, rect.y, rect.x + width as u16, h, style);
    }
    let arrow = ed.buf(b).compilation.as_ref().and_then(|c| c.arrow);
    let colors = ed.buf(b).compilation.as_ref();
    for (i, row) in rows.iter().enumerate() {
        let columns = rectangle
            .as_ref()
            .map(|r| r.columns(text, row.start, row.line_col + p.hscroll));
        let y = rect.y + header_rows + i as u16;
        if margin > 0 {
            let mut style = faces.style("default");
            let mut text = " ";
            if !row.continuation
                && let Some((mark, face)) =
                    crate::lsp::flymake::margin_mark(ed, b, row.start..row.end)
            {
                text = mark;
                style = faces.style(face);
            }
            for k in 0..margin {
                *grid.cell_mut(rect.x + k as u16, y) = Cell {
                    text: if k == 0 { text.into() } else { " ".into() },
                    style,
                };
            }
        }
        for g in &row.glyphs {
            if let GlyphKind::Hint(f) = g.kind {
                // An inlay hint is in its own face, over nothing.
                let style = faces.style(f);
                for (k, c) in g.cells.iter().enumerate() {
                    if (g.col + k) < width {
                        *grid.cell_mut(tx + (g.col + k) as u16, y) = Cell {
                            text: c.clone(),
                            style,
                        };
                    }
                }
                continue;
            }
            let mut face = match g.kind {
                GlyphKind::Escape => escape.clone(),
                GlyphKind::Nobreak | GlyphKind::NobreakHyphen => nobreak.clone(),
                GlyphKind::Glyphless => glyphless.clone(),
                _ => Face::default(),
            };
            // An ellipsis is in the face of the character before it, as in
            // Emacs, which leaves the hidden text's own faces out.
            let at = if g.kind == GlyphKind::Ellipsis {
                g.pos.saturating_sub(1)
            } else {
                g.pos
            };
            if let Some(f) = syntax_face(at) {
                face = f.merge(&face);
            }
            for (r, f) in &tokens {
                if r.start <= at && at < r.end {
                    face = face.merge(f);
                }
            }
            for (r, f) in &diags {
                if r.start <= g.pos && g.pos < r.end.max(r.start + 1) {
                    face = face.merge(f);
                }
            }
            for f in hi_at(at, false) {
                face = face.merge(f);
            }
            if columns.is_none()
                && let Some(r) = &region
                && g.pos >= r.start
                && g.pos < r.end
            {
                face = face.merge(&region_face);
            }
            if let Some(c) = &colors
                && let Some(a) = c.color_at(g.pos)
            {
                face = face.merge(&a.face(faces));
            }
            for f in ed.buf(b).prop_faces_at(g.pos).iter().rev() {
                face = face.merge(&faces.face(f));
            }
            for f in hi_at(g.pos, true) {
                face = face.merge(f);
            }
            for (r, f) in &extra {
                if g.pos >= r.start && g.pos < r.end {
                    face = face.merge(f);
                }
            }
            let style = faces.to_style(&face);
            for (k, c) in g.cells.iter().enumerate() {
                let x = tx + (g.col + k) as u16;
                if (g.col + k) < width {
                    let style = if columns.as_ref().is_some_and(|r| r.contains(&(g.col + k))) {
                        faces.to_style(&face.merge(&region_face))
                    } else {
                        style
                    };
                    *grid.cell_mut(x, y) = Cell {
                        text: c.clone(),
                        style,
                    };
                }
            }
        }
        // Region highlighting past the end of a fully selected line.
        if columns.is_none()
            && let (Some(r), Some(eol)) = (&region, row.eol)
            && eol >= r.start
            && eol < r.end
            && eol < len
            && region_face.extend == Some(true)
        {
            let style = faces.to_style(&region_face);
            grid.fill(tx + row.end_col as u16..tx + width as u16, y, " ", style);
        } else if let Some(eol) = row.eol
            && eol < len
            && row.end_col < width
        {
            // A face on the newline shows on the one cell after the line,
            // as Emacs draws the newline.
            let mut face = syntax_face(eol).cloned().unwrap_or_default();
            for f in ed.buf(b).prop_faces_at(eol).iter().rev() {
                face = face.merge(&faces.face(f));
            }
            for (r, f) in &extra {
                if eol >= r.start && eol < r.end {
                    face = face.merge(f);
                }
            }
            if face.extend == Some(true) {
                // A face that extends fills the rest of the row (`:extend`).
                grid.fill(
                    tx + row.end_col as u16..tx + width as u16,
                    y,
                    " ",
                    faces.to_style(&face),
                );
            } else if face != Face::default() {
                let x = tx + row.end_col as u16;
                *grid.cell_mut(x, y) = Cell {
                    text: " ".into(),
                    style: faces.to_style(&face),
                };
            }
        }
        if let Some(r) = columns
            && row.eol.is_some()
            && r.end > row.end_col
        {
            let left = r.start.max(row.end_col).min(width);
            grid.fill(
                tx + left as u16..tx + r.end.min(width) as u16,
                y,
                " ",
                faces.to_style(&region_face),
            );
        }
        if row.continued && !row.word_wrapped {
            let x0 = tx + row.end_col as u16;
            // A wide character that didn't fit leaves continuation glyphs
            // in the gap, as Emacs shows. The end of a long line's layout
            // segment leaves the gap blank.
            if !row.segment_end {
                for x in x0..tx + width as u16 - 1 {
                    grid.cell_mut(x, y).text = "\\".into();
                }
            }
            grid.cell_mut(tx + width as u16 - 1, y).text = "\\".into();
        }
        if row.truncated_right {
            let x0 = tx + row.end_col as u16;
            for x in x0..tx + width as u16 - 1 {
                grid.cell_mut(x, y).text = "$".into();
            }
            grid.cell_mut(tx + width as u16 - 1, y).text = "$".into();
        }
        // The empty line after a final newline has no text to cut off.
        if row.truncated_left && !(row.start == len && row.glyphs.is_empty()) {
            grid.cell_mut(tx, y).text = "$".into();
        }
        // The overlay arrow: on a terminal, `=>` over the first columns of
        // the current compilation message's line.
        if arrow == Some(row.start) && width >= 2 {
            let style = faces.style("default");
            for (i, c) in ["=", ">"].into_iter().enumerate() {
                let cell = grid.cell_mut(tx + i as u16, y);
                cell.text = c.into();
                cell.style = style;
            }
        }
        if selected && cursor.is_none() && point_row(std::slice::from_ref(row), pt, len).is_some() {
            let col = if row.truncated_left || p.truncate {
                let c = layout::col_in_row(row, pt);
                if c == row.end_col && row.eol == Some(pt) {
                    // Point after the last visible column of a truncated line.
                    c.min(width - 1)
                } else {
                    c
                }
            } else {
                layout::col_in_row(row, pt)
            };
            let col = if row.eol == Some(pt) {
                ed.buf(b).rectangle_column.map_or(col, |v| {
                    col + v.saturating_sub(layout::current_column(text, pt, p.tab_width))
                })
            } else {
                col
            };
            cursor = Some((tx + col.min(width - 1) as u16, y));
        }
    }
    let end_visible = end_visible(&rows, len);
    let infos: Vec<RowInfo> = rows
        .iter()
        .map(|r| RowInfo {
            start: r.start,
            end: r.end,
            continued: r.continued,
            continuation: r.continuation,
        })
        .collect();
    let percent = modeline::percent(ed, w, start, end_visible);
    {
        let win = ed.win_mut(w);
        win.rows = infos;
        win.text_width = width as u16;
        win.text_height = height as u16;
    }

    // The divider runs down the window's right edge, mode line row
    // included.
    let has_divider = rect.x + rect.w < ed.tree.width;
    if has_divider {
        let style = ed.faces.style("vertical-border");
        let x = rect.x + rect.w - 1;
        for y in rect.y..rect.y + rect.h {
            *grid.cell_mut(x, y) = Cell {
                text: "|".into(),
                style,
            };
        }
    }
    let (text_line, part_faces) = modeline::mode_line(ed, w, &percent);
    let face = if selected || ed.mini.as_ref().is_some_and(|m| m.selected_window == w) {
        "mode-line"
    } else {
        "mode-line-inactive"
    };
    let style = ed.faces.style(face);
    let y = rect.y + rect.h - 1;
    let ml_width = if has_divider { rect.w - 1 } else { rect.w };
    grid.fill(rect.x..rect.x + ml_width, y, "-", style);
    grid.put_str(rect.x, y, rect.x + ml_width, &text_line, style);
    let base = ed.faces.face(face);
    for (cols, part) in part_faces {
        let style = ed.faces.to_style(&base.merge(&ed.faces.face(part)));
        for col in cols {
            let x = rect.x + col as u16;
            if x < rect.x + ml_width {
                grid.cell_mut(x, y).style = style;
            }
        }
    }
    cursor
}

/// Draws the minibuffer or the echo area on the last rows; returns the
/// cursor position when the minibuffer is being edited.
/// An echo area row: text and its style, one grapheme per span.
type EchoLine = Vec<(String, Style)>;

/// The rows the echo area shows, `width` columns wide, and the cursor's
/// column and row among them when the minibuffer is selected.
fn echo_area_lines(ed: &Editor, width: usize) -> (Vec<EchoLine>, Option<(usize, usize)>) {
    use unicode_segmentation::UnicodeSegmentation;

    let mut cursor = None;
    // What to show: the minibuffer contents when it's active and no
    // echo-area message covers it.
    let mut lines: Vec<EchoLine> = Vec::new();
    if let Some(mini) = &ed.mini
        && (ed.echo.message.is_none() || ed.in_minibuffer())
    {
        let prompt_style = ed.faces.style("minibuffer-prompt");
        let b = ed.buf(ed.minibuffer);
        let contents = b.contents();
        let pt = b.point();
        let mut spans: Vec<(String, Style, Option<usize>)> = Vec::new();
        for (i, g) in mini.prompt.grapheme_indices(true) {
            let style = mini
                .prompt_faces
                .iter()
                .find(|(r, _)| r.contains(&i))
                .map_or(prompt_style, |(_, f)| ed.faces.style(f));
            spans.push((g.to_string(), style, None));
        }
        let shadow_end = mini.shadow_end.unwrap_or(0);
        let shadow = ed.faces.style("file-name-shadow");
        for (i, g) in contents.grapheme_indices(true) {
            let style = if i < shadow_end {
                shadow
            } else {
                Style::default()
            };
            let shown = match g {
                "\n" => "^J".to_string(),
                "\t" => "^I".to_string(),
                g if g.chars().all(|c| c.is_control()) => {
                    format!("^{}", ((g.as_bytes()[0] & 0x1f) + b'@') as char)
                }
                g => g.to_string(),
            };
            spans.push((shown, style, Some(i)));
        }
        let cursor_index = if let Some(pos) = mini.prompt_point {
            mini.prompt[..pos].graphemes(true).count()
        } else {
            spans
                .iter()
                .position(|(_, _, p)| *p == Some(pt))
                .unwrap_or(spans.len())
        };
        let base = lines.len();
        if let Some((m, _)) = &ed.echo.minibuffer_message {
            let style = if ed.echo.minibuffer_error {
                prompt_style
            } else {
                Style::default()
            };
            for g in m.graphemes(true) {
                spans.push((g.to_string(), style, None));
            }
        }
        // Wrap into rows of `width - 1` columns plus `\`, or after a space
        // with `word-wrap`.
        let items: Vec<(String, Style)> = spans.iter().map(|(t, s, _)| (t.clone(), *s)).collect();
        let word_wrap = ed.get_in::<s::WordWrap>(ed.minibuffer);
        let rows = wrap_echo(&items, width, word_wrap);
        let mut cur = None;
        for (r, (_, idx)) in rows.iter().enumerate() {
            if let Some(k) = idx.iter().position(|&i| i == cursor_index) {
                let col = idx[..k]
                    .iter()
                    .map(|&i| unicode_width::UnicodeWidthStr::width(items[i].0.as_str()).max(1))
                    .sum();
                cur = Some((col, base + r));
            }
        }
        let mut rows: Vec<EchoLine> = rows.into_iter().map(|(row, _)| row).collect();
        if cur.is_none() {
            let last = rows.last().map_or(0, |r| {
                r.iter()
                    .map(|(t, _)| unicode_width::UnicodeWidthStr::width(t.as_str()).max(1))
                    .sum()
            });
            if last >= width.saturating_sub(1) && width > 1 {
                if let Some(r) = rows.last_mut() {
                    r.push(("\\".into(), Style::default()));
                }
                rows.push(Vec::new());
                cur = Some((0, base + rows.len() - 1));
            } else {
                cur = Some((last, base + rows.len().saturating_sub(1)));
            }
        }
        lines.extend(rows);
        if ed.in_minibuffer() {
            cursor = cur;
        }
    } else if let Some(k) = &ed.echo.keystrokes {
        lines.push(vec![(k.clone(), Style::default())]);
    } else if let Some(m) = ed
        .echo
        .temp_message
        .as_ref()
        .map(|(m, _)| m)
        .or(ed.echo.message.as_ref())
    {
        // Long lines continue like a window's, with `\` in the last column.
        // Parts of isearch's prompt have faces.
        let faces: &[(std::ops::Range<usize>, &str)] = match &ed.echo.message_faces {
            Some((text, f)) if text == m => f,
            _ => &[],
        };
        let mut offset = 0;
        let word_wrap = ed.get::<s::WordWrap>();
        for line in m.split('\n') {
            let mut row = Vec::new();
            for (i, g) in line.grapheme_indices(true) {
                let at = offset + i;
                let mut style = faces
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(&at))
                    .map_or(Style::default(), |(_, f)| ed.faces.style(f));
                // isearch shows control characters in its string as `^X`.
                let shown = match g.chars().next() {
                    Some(c) if !faces.is_empty() && (c < ' ' || c == '\u{7f}') => {
                        style = ed.faces.style("escape-glyph");
                        crate::isearch::char_description(g)
                    }
                    _ => g.to_string(),
                };
                row.push((shown, style));
            }
            lines.extend(
                wrap_echo(&row, width, word_wrap)
                    .into_iter()
                    .map(|(r, _)| r),
            );
            offset += line.len() + 1;
        }
    }
    if lines.is_empty() {
        lines.push(Vec::new());
    }
    (lines, cursor)
}

/// `items`, an echo area line's graphemes, in rows of `width - 1`
/// columns and a `\`, or with `word_wrap` ending after the last space
/// that fits, without one; each row with the indices of its items.
fn wrap_echo(
    items: &[(String, Style)],
    width: usize,
    word_wrap: bool,
) -> Vec<(EchoLine, Vec<usize>)> {
    let avail = width.saturating_sub(1);
    let w = |i: usize| unicode_width::UnicodeWidthStr::width(items[i].0.as_str()).max(1);
    let mut rows = Vec::new();
    let mut idx: Vec<usize> = Vec::new();
    let mut col = 0;
    for i in 0..items.len() {
        if col + w(i) > avail && !idx.is_empty() {
            let space = idx.iter().rposition(|&j| items[j].0 == " ");
            match space.filter(|_| word_wrap) {
                Some(k) if k + 1 < idx.len() || items[i].0 != " " => {
                    let rest = idx.split_off(k + 1);
                    let row = idx.iter().map(|&j| items[j].clone()).collect();
                    rows.push((row, std::mem::replace(&mut idx, rest)));
                }
                _ => {
                    let mut row: EchoLine = idx.iter().map(|&j| items[j].clone()).collect();
                    row.push(("\\".into(), Style::default()));
                    rows.push((row, std::mem::take(&mut idx)));
                }
            }
            col = idx.iter().map(|&j| w(j)).sum();
        }
        idx.push(i);
        col += w(i);
    }
    let row = idx.iter().map(|&j| items[j].clone()).collect();
    rows.push((row, idx));
    rows
}

/// Draws the last `n` rows of the echo area at the bottom of the frame;
/// returns the minibuffer cursor position.
fn draw_echo_area(
    grid: &mut Grid,
    (lines, cursor): (Vec<EchoLine>, Option<(usize, usize)>),
    n: u16,
) -> Option<(u16, u16)> {
    let width = grid.width as usize;
    let skip = lines.len().saturating_sub(n as usize);
    let top = grid.height.saturating_sub(n);
    for (i, line) in lines.iter().skip(skip).enumerate() {
        let y = top + i as u16;
        let mut x = 0u16;
        for (text, style) in line {
            x = grid.put_str(x, y, grid.width, text, *style);
        }
    }
    cursor.map(|(c, r)| {
        (
            c.min(width.saturating_sub(1)) as u16,
            top + (r.saturating_sub(skip)) as u16,
        )
    })
}
