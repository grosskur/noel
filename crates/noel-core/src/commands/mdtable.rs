//! markdown-ts-mode's pipe tables (design §15.4), as its
//! `markdown-ts-in-table-mode` keys work on them where point is at a
//! table: moving between cells (`TAB`, `S-TAB`), which realigns the table,
//! and rows (`RET`, `S-RET`), adding one past the last; aligning the table
//! (`C-c C-c`) or a column's delimiter (`C-c C-t a`); inserting, deleting
//! and moving rows (`M-RET`, `M-S-<up>`, `M-S-<down>`, `M-<up>`,
//! `M-<down>`) and columns (`M-S-<right>`, `M-S-<left>`, `M-<left>`,
//! `M-<right>`); transposing it (`C-c C-t t`); and inserting one
//! (`C-c C-, t`).
//!
//! They work on the block grammar's table nodes. A cell runs from its
//! first non-blank character to the pipe after it; the header is the
//! table's first row and the delimiter row its second. Aligning rewrites
//! the table and keeps point on the same text, as Emacs's
//! `replace-region-contents` does by comparing the old text and the new.

use std::ops::Range;

use noel_syntax::{Node, Tree};

use crate::buffer::{BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::markdown::{column, keeping_point, tree, up_to};
use crate::editor::Editor;
use crate::settings::s;

/// `markdown-ts-table-default-column-width`.
const DEFAULT_WIDTH: usize = 5;

pub fn commands() -> Vec<CommandSpec> {
    let c = CmdFlags::CHANGES;
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "markdown-ts-table-next-cell",
            next_cell_cmd,
            c,
            "&optional N",
            "Move to the next cell in the table.\nIf N is negative, move to the previous cell.\nIf not in a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-previous-cell",
            previous_cell_cmd,
            c,
            "",
            "Move to the previous cell in the table.\nIf not in a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-next-row",
            next_row_cmd,
            c,
            "&optional N",
            "Move to the next row in the table.\nIf N is negative, move to the previous row.\nIf point is on the last row of the table, insert a new row below and\nmove into it.  With a prefix argument, clone the final row into the new\none.\nIf not in a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-previous-row",
            previous_row_cmd,
            n,
            "",
            "Move to the previous row in the table.\nIf not in a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-insert-row-below",
            insert_row_below_cmd,
            c,
            "&optional CLONE",
            "Insert a table row below point.\nIf point is in the header, insert below the first row of the table.\nIf CLONE is non-nil, or with a prefix argument, clone the current row.\nIf point is not at a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-insert-row-above",
            insert_row_above_cmd,
            c,
            "&optional CLONE",
            "Insert a table row above point.\nIf point is in the header, insert above the first row of the table.\nIf CLONE is non-nil, or with a prefix argument, clone the current row.\nIf point is not at a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-delete-row",
            delete_row_cmd,
            c,
            "",
            "Delete the table row at point.\nIf point is on the header or delimiter row, do nothing.\nIf point is not at a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-move-row-up",
            move_row_up_cmd,
            c,
            "",
            "Move the row at point up one line.\nIf point is not at a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-move-row-down",
            move_row_down_cmd,
            c,
            "",
            "Move the row at point down one line.\nIf point is not at a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-insert-column-left",
            insert_column_left_cmd,
            c,
            "&optional CLONE",
            "Insert a table column to the left of point's column.\nIf CLONE is non-nil, or with a prefix argument, clone the current\ncolumn, otherwise insert empty cells.\nPoint can be in the table header or body.\nIf point is not at a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-insert-column-right",
            insert_column_right_cmd,
            c,
            "&optional CLONE",
            "Insert a table column to the right of point's column.\nIf CLONE is non-nil, or with a prefix argument, clone the current\ncolumn, otherwise insert empty cells.\nPoint can be in the table header or body.\nIf point is not at a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-delete-column",
            delete_column_cmd,
            c,
            "",
            "Delete the table column at point.\nPoint can be in the table header or body.\nIf point is not at a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-move-column-left",
            move_column_left_cmd,
            c,
            "",
            "Move the table column at point to its left.\nPoint can be in the table header or body.\nIf point is not at a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-move-column-right",
            move_column_right_cmd,
            c,
            "",
            "Move the table column at point to its right.\nPoint can be in the table header or body.\nIf point is not at a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-align-column",
            align_column_cmd,
            c,
            "&optional ALIGN",
            "Alter the table column alignment at point.\nALIGN can be one of the symbols `left', `center', `right' or nil for\nunspecified, or the characters l, c, or r.\nIf point is not at a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-align-table",
            align_table_cmd,
            c,
            "&optional ALIGN-CELLS",
            "Align the Markdown table at point.\nAdjust each column's width to accommodate its widest constituent cell.\nIf not in a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-transpose-table",
            transpose_table_cmd,
            c,
            "",
            "Transpose the rows and columns of the Markdown table at point.\nUse unspecified column alignment in the transposed table.\nIf not in a table, do nothing."
        ),
        cmd!(
            "markdown-ts-table-convert-region",
            convert_csv,
            c,
            "BEG END &optional HEADER-LINE REPLACE FORMAT",
            "Make a Markdown table from the CSV region.  Use C-u for a header, C-u C-u to replace, or C-u C-u C-u for both."
        ),
        cmd!(
            "markdown-ts-table-convert-csv-region",
            convert_csv,
            c,
            "BEG END &optional HEADER-LINE REPLACE",
            "Make a Markdown table from the CSV region.  Use C-u for a header, C-u C-u to replace, or C-u C-u C-u for both."
        ),
        cmd!(
            "markdown-ts-table-convert-tsv-region",
            convert_tsv,
            c,
            "BEG END &optional HEADER-LINE REPLACE",
            "Make a Markdown table from the TSV region.  Use C-u for a header, C-u C-u to replace, or C-u C-u C-u for both."
        ),
        cmd!(
            "markdown-ts-table-export-table",
            export_csv,
            n,
            "&optional DISPLAY FORMAT",
            "Export the table at point to a CSV buffer.  With a prefix argument, display it."
        ),
        cmd!(
            "markdown-ts-table-export-table-csv",
            export_csv,
            n,
            "&optional DISPLAY",
            "Export the table at point to a CSV buffer.  With a prefix argument, display it."
        ),
        cmd!(
            "markdown-ts-table-export-table-tsv",
            export_tsv,
            n,
            "&optional DISPLAY",
            "Export the table at point to a TSV buffer.  With a prefix argument, display it."
        ),
        cmd!(
            "markdown-ts-table-insert-table",
            markdown_ts_table_insert_table,
            c,
            "&optional NROWS NCOLS HEADINGS BODY",
            "Insert a Markdown pipe table, of 3 rows and 3 columns."
        ),
    ]
}

const ROWS: [&str; 3] = [
    "pipe_table_row",
    "pipe_table_delimiter_row",
    "pipe_table_header",
];
const CELLS: [&str; 2] = ["pipe_table_cell", "pipe_table_delimiter_cell"];
const ALIGNS: [&str; 2] = ["pipe_table_align_left", "pipe_table_align_right"];

fn named_at(tree: &Tree, pos: usize) -> Node<'_> {
    noel_syntax::markdown::named_node_at(tree.root_node(), pos)
}

fn named_children(n: Node<'_>) -> Vec<Node<'_>> {
    let mut c = n.walk();
    n.named_children(&mut c).collect()
}

/// The cell `n` is or is in; for a row, its first cell if `left`, else its
/// last (`markdown-ts--table-node-cell`).
fn cell_of(n: Node<'_>, left: bool) -> Option<Node<'_>> {
    let k = n.kind();
    if CELLS.contains(&k) {
        Some(n)
    } else if ALIGNS.contains(&k) {
        n.parent()
    } else if ROWS.contains(&k) {
        let kids = named_children(n);
        if left { kids.first() } else { kids.last() }.copied()
    } else {
        None
    }
}

/// The row `n` is or is in.
fn row_of(n: Node<'_>) -> Option<Node<'_>> {
    if ROWS.contains(&n.kind()) {
        Some(n)
    } else {
        cell_of(n, false)?.parent()
    }
}

fn row_at(tree: &Tree, pos: usize) -> Option<Node<'_>> {
    row_of(named_at(tree, pos))
}

/// `pos`, or the nearest non-blank position on its line if `pos` isn't in
/// a table and that is (`markdown-ts--table-abutting-pos`).
fn abutting(ed: &Editor, tree: &Tree, pos: usize) -> Option<usize> {
    if row_at(tree, pos).is_some() {
        return Some(pos);
    }
    let t = &ed.cur().text;
    let (bol, eol) = (t.bol(pos), t.eol(pos));
    let mut p = pos;
    while p < eol && matches!(t.char_at(p), Some(' ' | '\t')) {
        p += 1;
    }
    if row_at(tree, p).is_some() {
        return Some(p);
    }
    let mut q = pos;
    while q > bol && matches!(t.char_before(q), Some(' ' | '\t')) {
        q -= 1;
    }
    // The character before, which may be more than a byte.
    let before = t.prev_char_pos(q);
    (q != bol && row_at(tree, before).is_some()).then_some(before)
}

/// The table at `pos` (adjusted to abut its text if `abut`) and that
/// position, as `markdown-ts-at-table-p` finds them; `None` on an empty
/// line, off a table, or in a table the grammar couldn't parse, which it
/// says.
fn at_table<'t>(
    ed: &mut Editor,
    tree: &'t Tree,
    pos: usize,
    abut: bool,
) -> Option<(usize, Node<'t>)> {
    let t = &ed.cur().text;
    if t.bol(pos) == t.eol(pos) {
        return None;
    }
    let pos = if abut {
        abutting(ed, tree, pos).unwrap_or(pos)
    } else {
        pos
    };
    let row = row_at(tree, pos)?;
    if row.parent().is_some_and(|p| p.kind() == "ERROR") {
        ed.message("Incorrectly formatted Markdown table (parser error)");
        return None;
    }
    Some((pos, up_to(row, "pipe_table")?))
}

/// Whether point is at a table, where markdown-ts-in-table-mode's keys
/// are on. They are off on a line without a pipe, though the table
/// takes it for a row, as GFM has it of text right after a table:
/// markdown-ts-mode's `RET` there adds a row after the text, and noel's
/// is the `RET` of the text it looks like.
pub fn in_table(ed: &mut Editor) -> bool {
    if ed.cur().mode == Mode::MarkdownView {
        return false;
    }
    let Some(tree) = tree(ed) else {
        return false;
    };
    let pt = ed.point();
    let t = &ed.cur().text;
    let piped = t.slice_string(t.bol(pt)..t.eol(pt)).contains('|');
    piped && at_table(ed, &tree, pt, true).is_some()
}

fn same(a: Node, b: Node) -> bool {
    a.id() == b.id()
}

fn index_in(row: Node, cell: Node) -> Option<usize> {
    named_children(row).iter().position(|c| same(*c, cell))
}

/// The first node of kind `kind` after `n` in the document, or before it
/// if `backward` (`treesit-search-forward`).
fn search<'t>(tree: &'t Tree, n: Node<'t>, kind: &str, backward: bool) -> Option<Node<'t>> {
    let mut all = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(x) = stack.pop() {
        if x.kind() == kind {
            all.push(x);
        }
        let mut c = x.walk();
        let kids: Vec<Node> = x.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
    if backward {
        all.into_iter()
            .rev()
            .find(|x| x.start_byte() < n.start_byte())
    } else {
        all.into_iter().find(|x| x.start_byte() > n.start_byte())
    }
}

fn first_of<'t>(n: Node<'t>, kind: &str) -> Option<Node<'t>> {
    if n.kind() == kind {
        return Some(n);
    }
    let mut c = n.walk();
    let kids: Vec<Node> = n.children(&mut c).collect();
    kids.into_iter().find_map(|k| first_of(k, kind))
}

fn text_of(ed: &Editor, n: Node) -> String {
    ed.cur().text.slice_string(n.byte_range())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Align {
    Left,
    Center,
    Right,
    Unspecified,
}

/// Each column's delimiter cell and alignment.
fn aligners(table: Node<'_>) -> Vec<(Range<usize>, Align)> {
    let Some(delim) = first_of(table, "pipe_table_delimiter_row") else {
        return Vec::new();
    };
    named_children(delim)
        .into_iter()
        .map(|cell| {
            let kids = named_children(cell);
            let align = match (
                kids.first().map(|n| n.kind()),
                kids.last().map(|n| n.kind()),
            ) {
                (Some("pipe_table_align_left"), Some("pipe_table_align_left")) => Align::Left,
                (Some("pipe_table_align_left"), Some("pipe_table_align_right")) => Align::Center,
                (Some("pipe_table_align_right"), Some("pipe_table_align_right")) => Align::Right,
                _ => Align::Unspecified,
            };
            (cell.byte_range(), align)
        })
        .collect()
}

/// A delimiter cell `width` wide for `align`.
fn make_aligner(width: usize, align: Align) -> String {
    match align {
        Align::Left => format!(":{}", "-".repeat(width.saturating_sub(1))),
        Align::Center => format!(":{}:", "-".repeat(width.saturating_sub(2))),
        Align::Right => format!("{}:", "-".repeat(width.saturating_sub(1))),
        Align::Unspecified => "-".repeat(width),
    }
}

/// `text` padded to `width` as `align` has it.
fn align_cell(text: &str, width: usize, align: Align) -> String {
    let len = text.chars().count();
    let pad = |s: &str, w: usize, start: bool| {
        let n = w.saturating_sub(s.chars().count());
        if start {
            format!("{}{s}", " ".repeat(n))
        } else {
            format!("{s}{}", " ".repeat(n))
        }
    };
    match align {
        Align::Center => {
            let text0: String = text.chars().take(width.min(len)).collect();
            let half = " ".repeat((width - width.min(len)) / 2);
            let s = format!("{half}{text0}{half}");
            let s: String = s.chars().take(width).collect();
            pad(&s, width, false)
        }
        Align::Right => pad(text, width, true),
        _ => pad(text, width, false),
    }
}

/// Replaces `range` with `new`, keeping point on the same text, as a
/// character comparison of the two finds it.
fn replace_keeping_point(ed: &mut Editor, range: Range<usize>, new: &str) -> CmdResult {
    let pt = ed.point();
    let old = ed.cur().text.slice_string(range.clone());
    let to = (range.start <= pt && pt <= range.end).then(|| {
        let rel = old[..pt - range.start].chars().count();
        let diff = similar::TextDiff::from_chars(old.as_str(), new);
        let mut mapped = new.chars().count();
        for op in diff.ops() {
            let (o, ol, n) = match *op {
                similar::DiffOp::Equal {
                    old_index,
                    new_index,
                    len,
                } => (old_index, len, new_index),
                similar::DiffOp::Delete {
                    old_index,
                    old_len,
                    new_index,
                } => (old_index, old_len, new_index),
                similar::DiffOp::Replace {
                    old_index,
                    old_len,
                    new_index,
                    ..
                } => (old_index, old_len, new_index),
                similar::DiffOp::Insert { .. } => continue,
            };
            if (o..o + ol).contains(&rel) {
                mapped = match op {
                    similar::DiffOp::Equal { .. } => n + rel - o,
                    _ => n,
                };
                break;
            }
        }
        let bytes: usize = new.chars().take(mapped).map(char::len_utf8).sum();
        range.start + bytes
    });
    ed.replace(range, new)?;
    if let Some(p) = to {
        ed.set_point(p);
    }
    Ok(())
}

/// The trimmed text of each row's first `ncols` cells.
fn cell_texts(ed: &Editor, rows: &[Node], ncols: usize) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| {
            let cells = named_children(*row);
            (0..ncols)
                .map(|y| {
                    cells
                        .get(y)
                        .map_or(String::new(), |c| text_of(ed, *c).trim_end().to_string())
                })
                .collect()
        })
        .collect()
}

/// The table's text realigned (`markdown-ts-table-align-table`): each
/// column as wide as its widest cell, the delimiter row aside, or 5 with
/// none; the cells justified as the delimiter row says.
fn aligned(ed: &Editor, table: Node) -> Option<String> {
    let rows = named_children(table);
    let aligns = aligners(table);
    let ncols = aligns.len();
    let texts = cell_texts(ed, &rows, ncols);
    let mut widths = vec![0usize; ncols];
    for (x, row) in texts.iter().enumerate() {
        if x == 1 {
            continue;
        }
        for (y, t) in row.iter().enumerate() {
            widths[y] = widths[y].max(t.chars().count());
        }
    }
    let mut out = String::new();
    for (x, row) in texts.iter().enumerate() {
        for y in 0..ncols {
            let width = if widths[y] == 0 {
                DEFAULT_WIDTH
            } else {
                widths[y]
            };
            let align = aligns[y].1;
            out.push('|');
            if x == 1 {
                out.push_str(&make_aligner(width, align));
            } else {
                out.push_str(&align_cell(&row[y], width, align));
            }
        }
        out.push_str("|\n");
    }
    if !text_of(ed, table).ends_with('\n') {
        out.pop();
    }
    Some(out)
}

/// `markdown-ts-table-align-table`.
fn align_table(ed: &mut Editor) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let Some((_, table)) = at_table(ed, &tree, pt, true) else {
        return Ok(());
    };
    let Some(new) = aligned(ed, table) else {
        return Ok(());
    };
    if new != text_of(ed, table) {
        replace_keeping_point(ed, table.byte_range(), &new)?;
    }
    Ok(())
}

pub fn align_table_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    align_table(ed)
}

/// `markdown-ts-table-next-cell`, or the previous one if `back`: in the
/// delimiter row, its next cell; from the header's last cell, the first
/// delimiter cell, and back; otherwise the next cell in the table. Then
/// the table is realigned.
pub fn next_cell(ed: &mut Editor, back: bool) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let Some((pos, table)) = at_table(ed, &tree, pt, true) else {
        return Ok(());
    };
    let node = named_at(&tree, pos);
    let Some(cell) = cell_of(node, false) else {
        return Ok(());
    };
    let Some(row) = cell.parent() else {
        return Ok(());
    };
    fn sib(n: Node<'_>, back: bool) -> Option<Node<'_>> {
        if back {
            n.prev_named_sibling()
        } else {
            n.next_named_sibling()
        }
    }
    let delim_row = |r: Option<Node>| r.is_some_and(|r| r.kind() == "pipe_table_delimiter_row");
    let is_cell = node.kind() == "pipe_table_cell";
    let next = if row.kind() == "pipe_table_delimiter_row" && sib(cell, back).is_some() {
        sib(cell, back)
    } else if is_cell
        && back
        && delim_row(row.prev_named_sibling())
        && cell.prev_named_sibling().is_none()
    {
        search(&tree, cell, "pipe_table_delimiter_cell", true)
    } else if is_cell
        && !back
        && delim_row(row.next_named_sibling())
        && cell.next_named_sibling().is_none()
    {
        search(&tree, cell, "pipe_table_delimiter_cell", false)
    } else {
        search(&tree, cell, "pipe_table_cell", back)
    };
    let Some(next) = next else {
        return Ok(());
    };
    if up_to(next, "pipe_table").is_some_and(|t| same(t, table)) {
        ed.set_point(next.start_byte());
    }
    align_table(ed)
}

fn next_cell_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    next_cell(ed, false)
}

fn previous_cell_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    next_cell(ed, true)
}

/// Moves point to `col` on its line (`move-to-column`).
fn move_to_column(ed: &mut Editor, col: usize) {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let bol = t.bol(ed.point());
    let (p, _) = crate::display::layout::move_to_column(t, bol, col, tw);
    ed.set_point(p);
}

/// `markdown-ts-table-next-row`, or the previous one if `back`, at the
/// same column; past the last row, a new one, a copy of it with `clone`.
pub fn next_row(ed: &mut Editor, back: bool, clone: bool) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let Some((pos, _)) = at_table(ed, &tree, pt, true) else {
        return Ok(());
    };
    let Some(row) = row_at(&tree, pos) else {
        return Ok(());
    };
    let col = column(ed, pt);
    let next = if back {
        row.prev_named_sibling()
    } else {
        row.next_named_sibling()
    };
    match next {
        Some(n) => ed.set_point(n.start_byte()),
        None if !back => insert_row(ed, false, clone)?,
        None => {}
    }
    move_to_column(ed, col);
    Ok(())
}

fn next_row_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    next_row(ed, false, !arg.is_none())
}

fn previous_row_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    next_row(ed, true, false)
}

/// The body row at `pos`, or for the header and delimiter rows, the first
/// body row, and whether `pos` was in those
/// (`markdown-ts--table-body-row-near-pos`).
fn body_row_near<'t>(
    ed: &mut Editor,
    tree: &'t Tree,
    pos: usize,
    abut: bool,
) -> Option<(Node<'t>, bool)> {
    let (pos, table) = at_table(ed, tree, pos, abut)?;
    let pos = if abut {
        abutting(ed, tree, pos).unwrap_or(pos)
    } else {
        pos
    };
    let cell = cell_of(named_at(tree, pos), false)?;
    let parent = cell.parent()?;
    let lineage = [cell.kind(), parent.kind()];
    let (row, header) = if lineage.contains(&"pipe_table_header")
        || lineage.contains(&"pipe_table_delimiter_row")
    {
        (search(tree, cell, "pipe_table_row", false)?, true)
    } else if parent.kind() == "pipe_table_row" {
        (parent, false)
    } else {
        return None;
    };
    up_to(row, "pipe_table")
        .filter(|t| same(*t, table))
        .map(|_| (row, header))
}

/// `markdown-ts-table-insert-row`: an empty row (a `.` in its first cell,
/// the cells as wide as the delimiter row's) or with `clone` a copy,
/// below the body row at point, or the first, or above it with `above`,
/// point moving into it at the same column.
pub fn insert_row(ed: &mut Editor, above: bool, clone: bool) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let Some((pos, table)) = at_table(ed, &tree, pt, true) else {
        return Ok(());
    };
    let Some(delim) = first_of(table, "pipe_table_delimiter_row") else {
        return Ok(());
    };
    let widths: Vec<usize> = named_children(delim)
        .iter()
        .map(|c| text_of(ed, *c).chars().count())
        .collect();
    let near = body_row_near(ed, &tree, pos, false);
    let col = column(ed, pt);
    let (row, above, clone) = match near {
        Some((r, _)) => (r, above, clone),
        None => (delim, false, false),
    };
    let text = if clone {
        text_of(ed, row).trim_end_matches('\n').to_string()
    } else {
        let mut s = String::from("|");
        for (x, w) in widths.iter().enumerate() {
            let first = usize::from(x == 0);
            s.push_str(if x == 0 { "." } else { "" });
            s.push_str(&" ".repeat(w.saturating_sub(first)));
            s.push('|');
        }
        s
    };
    let r = row.byte_range();
    keeping_point(ed, |ed| {
        if above {
            ed.insert_at(r.start, &format!("{text}\n"))
        } else {
            ed.insert_at(r.end, &format!("\n{text}"))
        }
    })?;
    if above {
        if col > 0 {
            crate::commands::motion::line_move(ed, -1)?;
        }
    } else {
        crate::commands::motion::line_move(ed, 1)?;
    }
    Ok(())
}

fn insert_row_below_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    insert_row(ed, false, !arg.is_none())
}

fn insert_row_above_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    insert_row(ed, true, !arg.is_none())
}

/// `markdown-ts-table-delete-row`: the body row at point, not the header.
fn delete_row_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let Some((row, false)) = body_row_near(ed, &tree, pt, true) else {
        return Ok(());
    };
    let col = column(ed, pt);
    let end = (row.end_byte() + 1).min(ed.cur().len());
    ed.replace(row.start_byte()..end, "")?;
    move_to_column(ed, col);
    Ok(())
}

/// `markdown-ts-table-move-row`: swaps the body row at point with the one
/// above, not the delimiter row, or below, point going with it.
pub fn move_row(ed: &mut Editor, down: bool) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let Some((pos, _)) = at_table(ed, &tree, pt, true) else {
        return Ok(());
    };
    let Some((row, false)) = body_row_near(ed, &tree, pos, false) else {
        return Ok(());
    };
    let other = if down {
        row.next_named_sibling()
    } else {
        row.prev_named_sibling()
    };
    let Some(other) = other.filter(|o| o.kind() == "pipe_table_row") else {
        return Ok(());
    };
    let pt = if pt >= row.end_byte() {
        ed.cur().text.prev_char_pos(row.end_byte())
    } else {
        pt
    };
    let (a, b) = if down { (row, other) } else { (other, row) };
    let (ta, tb) = (text_of(ed, a), text_of(ed, b));
    let gap = ed.cur().text.slice_string(a.end_byte()..b.start_byte());
    let new = format!("{tb}{gap}{ta}");
    let offset = pt.saturating_sub(row.start_byte());
    let start = a.start_byte();
    ed.replace(start..b.end_byte(), &new)?;
    let moved = if down {
        start + tb.len() + gap.len()
    } else {
        start
    };
    ed.set_point(moved + offset);
    Ok(())
}

fn move_row_up_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    move_row(ed, false)
}

fn move_row_down_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    move_row(ed, true)
}

/// The position of the pipe between `pos`'s line start and `limit`, if
/// any.
fn pipe_before(ed: &Editor, limit: usize) -> Option<usize> {
    let t = &ed.cur().text;
    let bol = t.bol(limit);
    t.slice_string(bol..limit).find('|').map(|i| bol + i)
}

/// `markdown-ts-table-insert-column`: a column of empty cells (5 wide, a
/// `.` in the last row's when inserted first), or with `clone` a copy of
/// point's, to the left of point's column or its right; with `target`, a
/// copy put after that column instead.
fn insert_column(ed: &mut Editor, left: bool, clone: bool, target: Option<usize>) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let Some((pos, table)) = at_table(ed, &tree, pt, true) else {
        return Ok(());
    };
    let Some(delim) = first_of(table, "pipe_table_delimiter_row") else {
        return Ok(());
    };
    let delim0 = named_children(delim).first().map(|c| c.start_byte());
    let delim0_pipe_col = delim0.map(|s| match pipe_before(ed, s) {
        Some(p) => column(ed, p),
        None => column(ed, s),
    });
    let Some(cell) = cell_of(named_at(&tree, pos), false) else {
        return Ok(());
    };
    let Some(point_row) = cell.parent() else {
        return Ok(());
    };
    let Some(col) = index_in(point_row, cell) else {
        return Err(CmdError::user("Could not compute the table column"));
    };
    let clone = clone || target.is_some();
    let empty = " ".repeat(DEFAULT_WIDTH);
    let placeholder = format!(".{}", " ".repeat(DEFAULT_WIDTH - 1));
    let dashes = "-".repeat(DEFAULT_WIDTH);
    let rows = named_children(table);
    let nrows = rows.len();
    // Each row's insertion, worked out before any is made.
    let mut edits: Vec<(usize, String, Option<usize>, bool)> = Vec::new();
    let mut target_pos = None;
    for (x, row) in rows.iter().enumerate() {
        let cols = named_children(*row);
        let Some(source) = cols.get(col).copied() else {
            continue;
        };
        let target_cell = match target {
            Some(t) => match cols.get(t) {
                Some(c) => Some(*c),
                None => continue,
            },
            None => None,
        };
        let beg = if let Some(tc) = target_cell {
            tc.end_byte()
        } else if left && col == 0 {
            pipe_before(ed, source.start_byte())
                .unwrap_or_else(|| ed.cur().text.bol(source.start_byte()))
        } else if left {
            cols[col - 1].end_byte() + 1
        } else {
            source.end_byte()
        };
        let missing = col == 0 && pipe_before(ed, source.start_byte()).is_none();
        let text = if clone {
            let t = &ed.cur().text;
            let mut s = source.start_byte();
            while s > t.bol(s) && matches!(t.char_before(s), Some(' ' | '\t')) {
                s -= 1;
            }
            t.slice_string(s..source.end_byte())
        } else if row.kind() == "pipe_table_delimiter_row" {
            dashes.clone()
        } else {
            empty.clone()
        };
        let m = if missing { "|" } else { "" };
        let mut fix_pipe = None;
        let s = if clone {
            if left && col == 0 {
                format!("|{text}{m}")
            } else if !left && col == 0 {
                if missing {
                    fix_pipe = delim0_pipe_col;
                }
                format!("|{text}")
            } else if left {
                format!("{text}|")
            } else {
                format!("|{text}")
            }
        } else if left && col == 0 && x + 1 == nrows && row.kind() != "pipe_table_delimiter_row" {
            format!("|{placeholder}{m}")
        } else if left && col == 0 {
            format!("|{text}{m}")
        } else if left {
            format!("{text}|")
        } else {
            format!("|{text}")
        };
        if target_pos.is_none() && same(*row, point_row) {
            target_pos = Some(match target_cell {
                Some(tc) => (tc.start_byte(), true),
                None => (if left && col != 0 { beg } else { beg + 1 }, false),
            });
        }
        edits.push((beg, s, fix_pipe, same(*row, point_row)));
    }
    // Made last first, so the positions hold; point goes where the point's
    // row's insertion put it.
    let mut row_edit_at = None;
    for (beg, s, fix, is_point_row) in edits.iter().rev() {
        ed.insert_at(*beg, s)?;
        if let Some(c) = fix {
            let bol = ed.cur().text.bol(*beg);
            let tw = ed.get::<s::TabWidth>().max(1) as usize;
            let (p, _) = crate::display::layout::move_to_column(&ed.cur().text, bol, *c, tw);
            ed.insert_at(p, "|")?;
        }
        if *is_point_row {
            row_edit_at = Some(*beg);
        }
    }
    if let (Some((p, is_target)), Some(at)) = (target_pos, row_edit_at) {
        // Insertions in earlier rows moved it.
        let before: usize = edits.iter().filter(|e| e.0 < at).map(|e| e.1.len()).sum();
        let p = if is_target { p } else { p + before };
        ed.set_point(p.min(ed.cur().len()));
    }
    Ok(())
}

fn insert_column_left_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    insert_column(ed, true, !arg.is_none(), None)
}

fn insert_column_right_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    insert_column(ed, false, !arg.is_none(), None)
}

/// `markdown-ts-table-delete-column`: point's column in every row, with
/// the pipe before it, or the one after for the first column.
fn delete_column(ed: &mut Editor) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let Some((pos, table)) = at_table(ed, &tree, pt, true) else {
        return Ok(());
    };
    let Some(cell) = cell_of(named_at(&tree, pos), false) else {
        return Ok(());
    };
    let Some(row) = cell.parent() else {
        return Ok(());
    };
    let Some(col) = index_in(row, cell) else {
        return Err(CmdError::user("Could not compute the table column"));
    };
    let t = &ed.cur().text;
    let mut cuts = Vec::new();
    for row in named_children(table) {
        let cols = named_children(row);
        let ncols = cols.len();
        let Some(cell) = cols.get(col) else { continue };
        let (cb, ce) = (cell.start_byte(), cell.end_byte());
        let beg = if ncols == 1 {
            t.bol(cb)
        } else if col == 0 {
            pipe_before(ed, cb).unwrap_or(cb)
        } else if col + 1 == ncols {
            let p = cols[col - 1].end_byte();
            match t.slice_string(p..cb).find('|') {
                Some(i) => p + i + 1,
                None => p,
            }
        } else {
            cols[col - 1].end_byte()
        };
        let end = if ncols == 1 || col + 1 == ncols {
            t.eol(ce)
        } else {
            let e = t.eol(ce);
            match t.slice_string(ce..e).find('|') {
                Some(i) => ce + i,
                None => ce,
            }
        };
        cuts.push(beg..end);
    }
    keeping_point(ed, |ed| {
        for r in cuts.into_iter().rev() {
            ed.replace(r, "")?;
        }
        Ok(())
    })
}

fn delete_column_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    delete_column(ed)
}

/// Moves point to the start of `col`'s cell on its row
/// (`markdown-ts-table--goto-column`).
fn goto_column(ed: &mut Editor, col: usize, no_error: bool) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Err(CmdError::user("Not at a table"));
    };
    let pt = ed.point();
    let pos = abutting(ed, &tree, pt).unwrap_or(pt);
    let Some(row) = cell_of(named_at(&tree, pos), false).and_then(|c| c.parent()) else {
        return Err(CmdError::user("Not at a table"));
    };
    match named_children(row).get(col) {
        Some(c) => {
            ed.set_point(c.start_byte());
            Ok(())
        }
        None if no_error => Ok(()),
        None => Err(CmdError::user(format!("Column {col} not found"))),
    }
}

/// `markdown-ts-table-move-column`: point's column past the one to its
/// left or right, by copying it after its neighbor and deleting it.
pub fn move_column(ed: &mut Editor, left: bool) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let Some((pos, table)) = at_table(ed, &tree, pt, true) else {
        return Ok(());
    };
    let node = named_at(&tree, pos);
    let (Some(cell), Some(row)) = (cell_of(node, false), row_of(node)) else {
        return Ok(());
    };
    let nheaders = first_of(table, "pipe_table_header").map_or(0, |h| named_children(h).len());
    let ncols = named_children(row).len();
    let Some(col) = index_in(row, cell) else {
        return Err(CmdError::user("Could not compute the table column"));
    };
    if col >= nheaders {
        ed.message("Ragged/uneven column cannot be moved");
        return Ok(());
    }
    if left && col == 0 {
        ed.message("Leftmost column cannot be moved left");
        return Ok(());
    }
    if !left && col + 1 == ncols {
        ed.message("Rightmost column cannot be moved right");
        return Ok(());
    }
    let (source, target) = if left { (col - 1, col) } else { (col, col + 1) };
    keeping_point(ed, |ed| {
        goto_column(ed, source, false)?;
        insert_column(ed, false, true, Some(target))
    })?;
    goto_column(ed, source, false)?;
    delete_column(ed)?;
    goto_column(ed, if left { source } else { target }, true)
}

fn move_column_left_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    move_column(ed, true)
}

fn move_column_right_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    move_column(ed, false)
}

/// `markdown-ts-table-align-column` (`C-c C-t a`): asks for the alignment
/// of point's column and rewrites its delimiter cell for it, at least 5
/// wide.
fn align_column_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let choice = ed.read_multiple_choice(
        "Align column",
        &[
            ('l', "left", ""),
            ('c', "center", ""),
            ('r', "right", ""),
            ('u', "unspecified", ""),
        ],
    )?;
    let align = match choice {
        Some('l') => Align::Left,
        Some('c') => Align::Center,
        Some('r') => Align::Right,
        _ => Align::Unspecified,
    };
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let Some((pos, table)) = at_table(ed, &tree, pt, true) else {
        return Ok(());
    };
    let Some(cell) = cell_of(named_at(&tree, pos), false) else {
        return Ok(());
    };
    let Some(col) = cell.parent().and_then(|r| index_in(r, cell)) else {
        return Err(CmdError::user("Could not compute the table column"));
    };
    let Some((r, _)) = aligners(table).into_iter().nth(col) else {
        return Ok(());
    };
    let len = ed.cur().text.slice_string(r.clone()).chars().count().max(5);
    let new = make_aligner(len, align);
    keeping_point(ed, |ed| {
        ed.replace(r.clone(), "")?;
        ed.insert_at(r.start, &new)
    })
}

/// `markdown-ts-table-transpose-table` (`C-c C-t t`): rows become columns
/// with unspecified alignment, and the table is realigned.
fn transpose_table_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let Some((_, table)) = at_table(ed, &tree, pt, true) else {
        return Ok(());
    };
    let rows = named_children(table);
    let nrows = rows.len();
    let ncols = aligners(table).len();
    let texts = cell_texts(ed, &rows, ncols);
    let mut out = String::new();
    for x in 0..ncols {
        if x == 1 {
            for _ in 0..nrows.saturating_sub(1) {
                out.push('|');
                out.push_str(&make_aligner(DEFAULT_WIDTH, Align::Unspecified));
            }
            out.push_str("|\n");
        }
        for (y, row) in texts.iter().enumerate() {
            if y != 1 {
                out.push('|');
                out.push_str(&row[x]);
            }
        }
        out.push_str("|\n");
    }
    if !text_of(ed, table).ends_with('\n') {
        out.pop();
    }
    replace_keeping_point(ed, table.byte_range(), &out)?;
    align_table(ed)
}

/// The CSV command works a line at a time. An unquoted empty field
/// is skipped, but a quoted empty field occupies a column.
fn csv_row(mut line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    while !line.is_empty() {
        if let Some(rest) = line.strip_prefix(',') {
            line = rest;
            continue;
        }
        if let Some(rest) = line.strip_prefix('"') {
            let mut quotes = rest.match_indices('"').peekable();
            let mut end = None;
            while let Some((i, _)) = quotes.next() {
                if quotes.next_if(|(j, _)| *j == i + 1).is_none() {
                    end = Some(i);
                    break;
                }
            }
            if let Some(end) = end {
                cells.push(rest[..end].replace("\"\"", "\""));
                line = &rest[end + 1..];
                continue;
            }
        }
        let end = line.find(',').unwrap_or(line.len());
        cells.push(line[..end].replace("\"\"", "\""));
        line = &line[end..];
    }
    cells
}

fn convert_csv(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    convert(ed, arg, false)
}

fn convert_tsv(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    convert(ed, arg, true)
}

fn convert(ed: &mut Editor, arg: PrefixArg, tsv: bool) -> CmdResult {
    let region = ed
        .cur()
        .region()
        .ok_or_else(|| CmdError::user("Wrong type argument: integer-or-marker-p, nil"))?;
    let src = ed.cur().text.slice_string(region.clone());
    let mut rows = src
        .split_terminator('\n')
        .map(|line| {
            if tsv {
                line.split('\t').map(String::from).collect()
            } else {
                csv_row(line)
            }
        })
        .peekable();
    let headings = if matches!(arg, PrefixArg::Raw(4 | 64)) {
        rows.next().unwrap_or_default()
    } else {
        column_names(rows.peek().map_or(0, Vec::len))
    };
    if matches!(arg, PrefixArg::Raw(16 | 64)) {
        ed.set_point(region.start);
        ed.delete_region(region)?;
    } else {
        ed.set_point(region.end);
    }
    insert_table(ed, &headings, rows)
}

fn export_csv(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    export(ed, arg, false)
}

fn export_tsv(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    export(ed, arg, true)
}

fn export(ed: &mut Editor, arg: PrefixArg, tsv: bool) -> CmdResult {
    let Some(tree) = tree(ed) else { return Ok(()) };
    let Some((_, table)) = at_table(ed, &tree, ed.point(), true) else {
        return Ok(());
    };
    let mut out = String::new();
    for row in named_children(table) {
        if row.kind() == "pipe_table_delimiter_row" {
            continue;
        }
        for (i, cell) in named_children(row).into_iter().enumerate() {
            if i > 0 {
                out.push(if tsv { '\t' } else { ',' });
            }
            let raw = text_of(ed, cell);
            let value = raw.trim();
            if tsv {
                out.push_str(&value.replace('\t', " "));
            } else if value.contains([',', '"']) {
                out.push('"');
                out.push_str(&value.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(value);
            }
        }
        out.push('\n');
    }
    let b = ed.get_buffer_create(
        "*markdown-ts-table-export*",
        BufferKind::Special,
        Mode::Special,
    );
    let buf = ed.buf_mut(b);
    buf.mode = Mode::Special;
    buf.text.set_read_only(true);
    buf.set_contents(&out);
    if !arg.is_none() {
        super::windows::display_buffer(ed, b);
    }
    Ok(())
}

/// `markdown-ts-table-insert-table`: 3 rows of 3 columns, named `Column
/// 1` to `Column 3`, after a blank line, each body row with a `.` in its
/// first cell, as the grammar takes a row of empty cells for no row.
pub fn markdown_ts_table_insert_table(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    insert_table(ed, &column_names(3), std::iter::repeat_n(Vec::new(), 3))
}

fn column_names(n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("Column {i}")).collect()
}

fn insert_table(
    ed: &mut Editor,
    headings: &[String],
    rows: impl Iterator<Item = Vec<String>>,
) -> CmdResult {
    let widths: Vec<usize> = headings
        .iter()
        .map(|h| h.chars().count().max(DEFAULT_WIDTH))
        .collect();
    let t = &ed.cur().text;
    let pt = ed.point();
    if t.bol(pt) != pt {
        ed.insert("\n")?;
    }
    let t = &ed.cur().text;
    let pt = ed.point();
    let prev_blank = t.bol(pt) == 0 || {
        let prev = t.bol(pt - 1);
        prev == t.eol(prev)
    };
    if !prev_blank {
        ed.insert("\n")?;
    }
    let mut s = String::from("|");
    for (h, w) in headings.iter().zip(&widths) {
        let w = (*w).max(3);
        s.push_str(h);
        s.push_str(&" ".repeat(w - h.chars().count()));
        s.push('|');
    }
    s.push_str("\n|");
    for w in &widths {
        s.push_str(&make_aligner((*w).max(3), Align::Unspecified));
        s.push('|');
    }
    s.push('\n');
    for row in rows {
        s.push('|');
        for (x, w) in widths.iter().enumerate() {
            let cell = match row.get(x) {
                Some(s) => s.as_str(),
                None if x == 0 => ".",
                None => "",
            };
            s.push_str(cell);
            s.push_str(&" ".repeat(w.saturating_sub(cell.chars().count())));
            s.push('|');
        }
        s.push('\n');
    }
    ed.insert(&s)
}

#[cfg(test)]
mod tests {
    /// A line of text right after a table is a row of it to the grammar,
    /// as GFM has it, and to markdown-ts-in-table-mode, whose `RET` there
    /// adds a row after the text: the oracle's recording of it
    /// (`misc-markdown-table-ret-text-after`) is a known divergence. The
    /// table's keys are off on a line without a pipe, so noel's `RET`
    /// there is a newline, which is checked here.
    #[test]
    fn table_keys_are_off_on_a_line_without_a_pipe() {
        let table = "| Requirement |\n|-------------|\n| Security    |\n";
        let keys = |keys: &str, src: &str| {
            let mut h = crate::testing::Harness::new().file("a.md", src);
            h.type_keys(keys);
            h.text()
        };
        let src = format!("{table}Foo: blah\n");
        assert_eq!(
            keys("M-> C-p C-a RET x", &src),
            format!("{table}\nxFoo: blah\n")
        );
        assert_eq!(
            keys("M-> C-p C-e RET x", &src),
            format!("{table}Foo: blah\nx\n")
        );
        // Nor does `C-c C-c` there align the table around the text.
        assert_eq!(keys("M-> C-p C-c C-c", &src), src);
        // With a pipe, the line is a row to look at, and has the keys.
        let src = format!("{table}Foo | blah\n");
        assert_eq!(
            keys("M-> C-p C-a RET x", &src),
            format!("{table}Foo | blah\nx|.            |\n")
        );
    }
}
