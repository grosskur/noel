//! markdown-ts-mode's editing commands (design §15.4): `RET` continuing a
//! list item or block quote, `M-RET` starting a new item, `M-<left>` and
//! `M-<right>` promoting and demoting headings and list items, `M-<up>`
//! and `M-<down>` moving a section or item past its sibling, `C-c C-c`
//! toggling a task's checkbox and `C-c C-r` renumbering an ordered list.
//!
//! They work on the block grammar's tree, finding the node at a position
//! as Emacs's `treesit-node-at` does, which on the empty line after a
//! heading finds the heading.
//! Edits keep point as `save-excursion` does, before text inserted there.

use std::ops::Range;

use noel_syntax::{Node, Tree};
use noel_text::Insertion;

use crate::buffer::Mode;
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    let c = CmdFlags::CHANGES;
    vec![
        cmd!(
            "markdown-ts-mode",
            editing_mode,
            CmdFlags::NONE,
            "",
            "Set the major mode for editing Markdown."
        ),
        cmd!(
            "markdown-ts-view-mode",
            view_mode,
            CmdFlags::NONE,
            "",
            "View Markdown read-only with markup hidden.  Use n and p to move between headings."
        ),
        cmd!(
            "markdown-ts--code-block-xref-find-definitions",
            block_definition,
            CmdFlags::NONE,
            "",
            "Find the definition of the symbol in the language of this code block."
        ),
        cmd!(
            "markdown-ts-newline",
            markdown_ts_newline,
            c,
            "",
            "Insert a newline, continuing the current context.\nInside a list item, the new line is indented to the item's text\ncolumn so the paragraph continues.  A second RET on a blank\ncontinuation line removes the indentation, dropping point to\ncolumn 0 so the tree-sitter grammar ends the list.\nInside a block quote, the new line includes the quote prefix.\nOtherwise, insert a plain newline."
        ),
        cmd!(
            "markdown-ts-insert-list-item",
            markdown_ts_insert_list_item,
            c,
            "",
            "Insert a new list item, splitting text at point.\nText after point moves to the new item.  At the beginning of a line,\nan empty item is inserted above and the current content is pushed down.\nInside a block quote, the new line includes the quote prefix.\nFor ordered lists, the number is incremented.\nWhen not inside a list, fall back to `markdown-ts-newline'."
        ),
        cmd!(
            "markdown-ts-promote",
            markdown_ts_promote,
            c,
            "",
            "Promote the heading or list item at point.\nFor headings, decrease the level (e.g., ## to #).\nFor list items, decrease nesting (dedent).\nWith `transient-mark-mode' on and mark active, promote all\nheadings in the region."
        ),
        cmd!(
            "markdown-ts-demote",
            markdown_ts_demote,
            c,
            "",
            "Demote the heading or list item at point.\nFor headings, increase the level (e.g., # to ##).\nFor list items, increase nesting (indent).\nWith `transient-mark-mode' on and mark active, demote all headings\nin the region."
        ),
        cmd!(
            "markdown-ts-move-subtree-up",
            markdown_ts_move_subtree_up,
            c,
            "",
            "Move the current section or list item up past the previous sibling."
        ),
        cmd!(
            "markdown-ts-move-subtree-down",
            markdown_ts_move_subtree_down,
            c,
            "",
            "Move the current section or list item down past the next sibling."
        ),
        cmd!(
            "markdown-ts-toggle-checkbox",
            markdown_ts_toggle_checkbox,
            c,
            "",
            "Toggle the task list checkbox on the current line.\nSwitches between `[ ]' and `[x]'."
        ),
        cmd!(
            "markdown-ts-emphasize",
            markdown_ts_emphasize,
            c,
            "&optional CHAR",
            "Insert or change emphasis on text.\nIf there is an active region, wrap it with emphasis markers.\nIf there is no region, insert marker pairs and place point between\nthem.  CHAR selects the emphasis type:\n\n  b   **bold**       B  __bold__\n  i   *italic*       I  _italic_\n  a   ***bold+italic***\n  s   ~~strikethrough~~\n  c   `code`\n  SPC remove emphasis at point or region"
        ),
        cmd!(
            "markdown-ts-remove-emphasis",
            markdown_ts_remove_emphasis,
            c,
            "",
            "Remove emphasis around point or region.\nWith an active region, strip the outermost emphasis markers from\nthe selected text.  Without a region, find the emphasis node at\npoint using tree-sitter and remove its markers."
        ),
        cmd!(
            "markdown-ts-insert-structure",
            markdown_ts_insert_structure,
            c,
            "&optional CHAR",
            "Insert a block structure.\nIf there is an active region, wrap it.  Otherwise, insert an empty\nblock and place point inside.  CHAR selects the structure type:\n\n  `  fenced code block (```)\n  ~  tilde fenced code block (~~~)\n  q  block quote (> )\n  d  horizontal divider/rule (---)\n  t  table"
        ),
        cmd!(
            "markdown-ts-move-to-next-code-block",
            markdown_ts_move_to_next_code_block,
            CmdFlags::NONE,
            "ARG",
            "Move point to the start of the next code block.\nWith the prefix argument ARG, remain within the current code block."
        ),
        cmd!(
            "markdown-ts-move-to-previous-code-block",
            markdown_ts_move_to_previous_code_block,
            CmdFlags::NONE,
            "ARG",
            "Move point to the start of the previous code block.\nWith the prefix argument ARG, remain within the current code block."
        ),
        cmd!(
            "markdown-ts-toggle-hide-markup",
            markdown_ts_toggle_hide_markup,
            CmdFlags::NONE,
            "",
            "Toggle hiding of Markdown markup delimiters in the current buffer."
        ),
        cmd!(
            "markdown-ts-toggle-inline-images",
            markdown_ts_toggle_inline_images,
            CmdFlags::NONE,
            "",
            "Toggle display of inline images in the current buffer."
        ),
        cmd!(
            "markdown-ts--code-block-newline",
            markdown_ts_code_block_newline,
            c,
            "&optional ARG INTERACTIVE",
            "Insert a newline, and move to left margin of the new line."
        ),
        cmd!(
            "markdown-ts--code-block-fill-paragraph",
            markdown_ts_code_block_fill_paragraph,
            c,
            "&optional JUSTIFY",
            "Refill or reindent the markdown content that contains point."
        ),
        cmd!(
            "markdown-ts-renumber-list",
            markdown_ts_renumber_list,
            c,
            "&optional START",
            "Renumber the ordered list at point.\nNumbers are assigned sequentially starting from the first item's\nnumber.  With a prefix argument START, start numbering from that\nvalue instead.  Does nothing for unordered lists."
        ),
    ]
}

fn markdown_mode(ed: &mut Editor, view: bool) -> CmdResult {
    let old = ed.cur().mode.lang();
    if view && ed.cur().text.char_before(ed.text_len()) != Some('\n') {
        ed.check_supersession(ed.current)?;
        ed.cur_mut().with_writable(|t| {
            let pt = t.point();
            t.insert(t.point_max(), "\n").expect("writable");
            t.set_point(pt);
        });
    }
    super::imenu::forget(ed, ed.current);
    let buf = ed.cur_mut();
    super::outline::clear(buf);
    buf.mode = if view {
        Mode::MarkdownView
    } else {
        Mode::Lang(noel_syntax::Lang::Markdown)
    };
    buf.hide_markup = view;
    buf.inline_images = view;
    *buf.markup_cache.borrow_mut() = None;
    if view {
        buf.text.set_read_only(true);
    }
    if old != buf.mode.lang() {
        crate::lsp::file_or_mode_changed(ed, ed.current);
    }
    ed.needs_redisplay = true;
    Ok(())
}

fn editing_mode(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    markdown_mode(ed, false)
}

fn view_mode(ed: &mut Editor, _: PrefixArg) -> CmdResult {
    markdown_mode(ed, true)
}

/// The current buffer's block tree, brought up to date; `None` outside
/// Markdown or before a parse.
pub(crate) fn tree(ed: &mut Editor) -> Option<Tree> {
    if ed.cur().mode.lang() != Some(noel_syntax::Lang::Markdown) {
        return None;
    }
    ed.update_syntax();
    let buf = ed.cur();
    buf.syntax.as_ref()?.tree_for(&buf.text).cloned()
}

/// The leaf at `pos`, as `treesit-node-at` finds it.
pub(super) fn node_at(tree: &Tree, pos: usize) -> Option<Node<'_>> {
    Some(noel_syntax::markdown::node_at(tree.root_node(), pos))
}

/// `n` or its nearest ancestor of kind `kind`.
pub(crate) fn up_to<'t>(n: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut n = Some(n);
    while let Some(x) = n {
        if x.kind() == kind {
            return Some(x);
        }
        n = x.parent();
    }
    None
}

/// The first non-blank position of `pos`'s line (`back-to-indentation`).
pub(super) fn indentation_pos(ed: &Editor, pos: usize) -> usize {
    let t = &ed.cur().text;
    let bol = t.bol(pos);
    crate::commands::motion::skip_whitespace(t, bol, t.eol(bol))
}

fn indentation_col(ed: &Editor, pos: usize) -> usize {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    crate::commands::edit::current_indentation(&ed.cur().text, ed.cur().text.bol(pos), tw)
}

pub(crate) fn column(ed: &Editor, pos: usize) -> usize {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    crate::display::layout::current_column(&ed.cur().text, pos, tw)
}

/// The innermost list item above the node at `pos`, if it holds `pos`
/// (`markdown-ts--node-containing`). On the blank line after an item
/// that node is the item, which nothing above it holds.
pub(super) fn item_containing(tree: &Tree, pos: usize) -> Option<Node<'_>> {
    let n = up_to(node_at(tree, pos)?.parent()?, "list_item")?;
    (n.start_byte() <= pos && pos < n.end_byte()).then_some(n)
}

/// The innermost list item that holds the start of point's line text, or
/// in a block quote, the text after its `>`s (`markdown-ts--list-item-at-point`).
pub(super) fn list_item_at<'t>(ed: &Editor, tree: &'t Tree) -> Option<Node<'t>> {
    let containing = |pos: usize| item_containing(tree, pos);
    let pos = indentation_pos(ed, ed.point());
    let t = &ed.cur().text;
    let mut content = t.bol(ed.point());
    while matches!(t.char_at(content), Some('>' | ' ' | '\t')) {
        content += 1;
    }
    containing(pos).or_else(|| (content > pos).then(|| containing(content)).flatten())
}

/// The ATX heading at `pos`.
fn heading_at(tree: &Tree, pos: usize) -> Option<Node<'_>> {
    up_to(node_at(tree, pos)?, "atx_heading")
}

/// Runs `f`, then puts point back where a marker at point that stays
/// before inserted text would be, as `save-excursion` does.
pub(crate) fn keeping_point(
    ed: &mut Editor,
    f: impl FnOnce(&mut Editor) -> CmdResult,
) -> CmdResult {
    let pt = ed.point();
    let m = ed.cur_mut().text.add_marker(pt, Insertion::StayBefore);
    let r = f(ed);
    let p = ed.cur().text.marker_pos(m);
    ed.cur_mut().text.remove_marker(m);
    ed.set_point(p);
    r
}

/// Replaces `range` by deleting it and inserting `s` at its start, so that
/// positions in it end up before the new text.
fn swap_text(ed: &mut Editor, range: Range<usize>, s: &str) -> CmdResult {
    ed.replace(range.clone(), "")?;
    ed.insert_at(range.start, s)
}

/// Whether `pos`'s line is all `>`, blanks and tabs.
fn blank_quote_line(ed: &Editor, pos: usize) -> bool {
    let t = &ed.cur().text;
    let bol = t.bol(pos);
    t.slice_string(bol..t.eol(bol))
        .chars()
        .all(|c| matches!(c, '>' | ' ' | '\t'))
}

/// The `>`s that start `pos`'s line and the blanks after them
/// (`markdown-ts--block-quote-prefix`).
pub(super) fn quote_prefix(ed: &Editor, pos: usize) -> String {
    let t = &ed.cur().text;
    let bol = t.bol(pos);
    let line = t.slice_string(bol..t.eol(bol));
    let Some(last) = line
        .char_indices()
        .take_while(|(_, c)| matches!(c, '>' | ' ' | '\t'))
        .filter(|(_, c)| *c == '>')
        .last()
        .map(|(i, _)| i)
    else {
        return "> ".to_string();
    };
    let end = line[last + 1..]
        .find(|c: char| c != ' ' && c != '\t')
        .map_or(line.len(), |i| last + 1 + i);
    line[..end].to_string()
}

/// How many `>`s start `pos`'s line.
fn quote_depth(ed: &Editor, pos: usize) -> usize {
    let t = &ed.cur().text;
    let bol = t.bol(pos);
    t.slice_string(bol..t.eol(bol))
        .chars()
        .take_while(|c| matches!(c, '>' | ' ' | '\t'))
        .filter(|&c| c == '>')
        .count()
}

/// Whether point's line is in a block quote and starts with `>`.
fn in_quote(ed: &Editor, tree: &Tree) -> bool {
    let pos = indentation_pos(ed, ed.point());
    let line = ed.cur().text.bol(pos);
    node_at(tree, pos)
        .and_then(|n| up_to(n, "block_quote"))
        .is_some()
        && ed.cur().text.char_at(indentation_pos(ed, line)) == Some('>')
}

/// The column of a list item's text: of its first paragraph, or the width
/// of its marker.
pub(super) fn item_text_column(ed: &Editor, item: Node) -> usize {
    match first_descendant(item, "paragraph") {
        Some(p) => column(ed, p.start_byte()),
        None => item.child(0).map_or(0, |m| m.end_byte() - m.start_byte()),
    }
}

fn first_descendant<'t>(n: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut c = n.walk();
    for child in n.children(&mut c) {
        if child.kind() == kind {
            return Some(child);
        }
        if let Some(d) = first_descendant(child, kind) {
            return Some(d);
        }
    }
    None
}

/// Deletes the blanks around point (`delete-horizontal-space`).
fn delete_blanks(ed: &mut Editor) -> CmdResult {
    crate::commands::edit::delete_horizontal_space(ed, PrefixArg::None)
}

/// `markdown-ts-newline` (`RET`).
pub fn markdown_ts_newline(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if crate::commands::mdtable::in_table(ed) {
        return crate::commands::mdtable::next_row(ed, false, !arg.is_none());
    }
    let Some(tree) = tree(ed) else {
        return ed.insert("\n");
    };
    // In a code block's code, markdown-ts-code-block-in-context-mode's RET.
    if code_block_at(&code_blocks(&tree), ed.point()).is_some() {
        return ed.insert("\n");
    }
    let pt = ed.point();
    let quote = in_quote(ed, &tree);
    let blank = blank_quote_line(ed, pt);
    let t = &ed.cur().text;
    let (bol, eol) = (t.bol(pt), t.eol(pt));
    if let Some(item) = list_item_at(ed, &tree) {
        let col = item_text_column(ed, item);
        let prefix = if quote {
            quote_prefix(ed, pt)
        } else {
            String::new()
        };
        let indent = col.saturating_sub(prefix.chars().count());
        if blank {
            // A second RET leaves the list, at column 0.
            ed.replace(bol..eol, "")?;
            return ed.insert("\n");
        }
        if column(ed, pt) <= col {
            return ed.insert("\n");
        }
        delete_blanks(ed)?;
        return ed.insert(&format!("\n{prefix}{}", " ".repeat(indent)));
    }
    if quote {
        if blank {
            ed.replace(bol..eol, "")?;
            return ed.insert("\n");
        }
        let prefix = quote_prefix(ed, pt);
        delete_blanks(ed)?;
        return ed.insert(&format!("\n{prefix}"));
    }
    // A line of blanks left by a RET in a list is cleared.
    let line = ed.cur().text.slice_string(bol..eol);
    if !line.is_empty() && line.chars().all(|c| c == ' ' || c == '\t') {
        ed.replace(bol..eol, "")?;
    }
    // In prose the command uses ordinary newline's undo grouping.
    crate::commands::edit::newline(ed, 1, false)
}

/// The marker a new item after `item` gets: its own, or the next number,
/// at the indentation of the line it starts on.
fn new_marker(ed: &Editor, item: Node) -> String {
    let Some(marker) = item.child(0) else {
        return "- ".to_string();
    };
    let prefix = " ".repeat(indentation_col(ed, item.start_byte()));
    let number = || {
        let text = ed.cur().text.slice_string(marker.byte_range());
        text.trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse::<u64>()
            .unwrap_or(0)
            + 1
    };
    match marker.kind() {
        "list_marker_plus" => format!("{prefix}+ "),
        "list_marker_star" => format!("{prefix}* "),
        "list_marker_dot" => format!("{prefix}{}. ", number()),
        "list_marker_parenthesis" => format!("{prefix}{}) ", number()),
        _ => format!("{prefix}- "),
    }
}

/// [`new_marker`], or where point's line has a list marker of its own
/// that isn't the item's, the one after that.
fn new_marker_for_line(ed: &Editor, item: Node) -> String {
    let t = &ed.cur().text;
    let pt = ed.point();
    let on_line = item
        .child(0)
        .is_some_and(|m| t.line_of(m.start_byte()) == t.line_of(pt));
    if on_line {
        return new_marker(ed, item);
    }
    let line = t.slice_string(t.bol(pt)..t.eol(pt));
    let rest = line.trim_start_matches([' ', '\t']);
    let indent = &line[..line.len() - rest.len()];
    let b = rest.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'-' | b'*' | b'+') && b[1] == b' ' {
        return format!("{indent}{}", &rest[..2]);
    }
    let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0
        && b.len() > digits + 1
        && matches!(b[digits], b'.' | b')')
        && b[digits + 1] == b' '
    {
        let n: u64 = rest[..digits].parse().unwrap_or(0);
        return format!("{indent}{}{}", n + 1, &rest[digits..digits + 2]);
    }
    new_marker(ed, item)
}

/// `markdown-ts-insert-list-item` (`M-RET`).
pub fn markdown_ts_insert_list_item(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if crate::commands::mdtable::in_table(ed) {
        return crate::commands::mdtable::insert_row(ed, false, !arg.is_none());
    }
    let Some(tree) = tree(ed) else {
        return markdown_ts_newline(ed, arg);
    };
    if code_block_at(&code_blocks(&tree), ed.point()).is_some() {
        return ed.insert("\n");
    }
    let pt = ed.point();
    let quote = in_quote(ed, &tree);
    let prefix = if quote {
        quote_prefix(ed, pt)
    } else {
        String::new()
    };
    let item = list_item_at(ed, &tree).filter(|item| {
        !quote
            || item
                .child(0)
                .is_some_and(|m| quote_depth(ed, pt) >= quote_depth(ed, m.start_byte()))
    });
    let Some(item) = item else {
        return markdown_ts_newline(ed, arg);
    };
    let marker = new_marker_for_line(ed, item);
    let t = &ed.cur().text;
    let (bol, eol) = (t.bol(pt), t.eol(pt));
    if column(ed, pt) <= indentation_col(ed, pt) {
        // An empty item above, this line's pushed down.
        ed.insert_at(bol, &format!("{prefix}{marker}\n"))?;
        let at = indentation_pos(ed, bol + prefix.len() + marker.len() + 1);
        ed.set_point(at);
        return Ok(());
    }
    let rest = ed.cur().text.slice_string(pt..eol);
    let tail =
        (!rest.trim_start_matches([' ', '\t']).is_empty()).then(|| rest.trim_start().to_string());
    if tail.is_some() {
        ed.replace(pt..eol, "")?;
    }
    delete_blanks(ed)?;
    ed.insert(&format!("\n{prefix}{marker}"))?;
    if let Some(tail) = tail {
        let at = ed.point();
        ed.insert_at(at, &tail)?;
        ed.set_point(at);
    }
    Ok(())
}

fn region_active(ed: &Editor) -> bool {
    ed.get::<s::TransientMarkMode>() && ed.cur().mark_active
}

/// `markdown-ts-promote` (`M-<left>`).
pub fn markdown_ts_promote(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if crate::commands::mdtable::in_table(ed) {
        return crate::commands::mdtable::move_column(ed, true);
    }
    promote_or_demote(ed, -1)
}

/// `markdown-ts-demote` (`M-<right>`).
pub fn markdown_ts_demote(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if crate::commands::mdtable::in_table(ed) {
        return crate::commands::mdtable::move_column(ed, false);
    }
    promote_or_demote(ed, 1)
}

fn promote_or_demote(ed: &mut Editor, delta: i64) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    if region_active(ed) {
        // Every line from the region's start up to its end as it was.
        let r = ed.cur().region().unwrap_or(0..0);
        return keeping_point(ed, |ed| {
            let mut pos = ed.cur().text.bol(r.start);
            while pos < r.end {
                if let Some(tree) = self::tree(ed)
                    && heading_at(&tree, pos).is_some()
                {
                    ed.set_point(pos);
                    keeping_point(ed, |ed| change_heading(ed, &tree, delta))?;
                    pos = ed.point();
                }
                let t = &ed.cur().text;
                let next = t.eol(pos) + 1;
                if next > t.len() {
                    break;
                }
                pos = next;
            }
            Ok(())
        });
    }
    if let Some(item) = list_item_at(ed, &tree) {
        return change_item(ed, item, delta > 0);
    }
    keeping_point(ed, |ed| change_heading(ed, &tree, delta))
}

/// Changes the level of the heading at point by `delta`, and the closing
/// `#`s after it too.
fn change_heading(ed: &mut Editor, tree: &Tree, delta: i64) -> CmdResult {
    let Some(heading) = heading_at(tree, ed.point()) else {
        return Ok(());
    };
    let Some(marker) = heading.child(0) else {
        return Ok(());
    };
    let (open_beg, open_end) = (marker.start_byte(), marker.end_byte());
    let level = (open_end - open_beg) as i64;
    let new = level + delta;
    if !(1..=6).contains(&new) {
        return Ok(());
    }
    let hashes = "#".repeat(new as usize);
    let t = &ed.cur().text;
    let line_end = t.eol(open_end);
    let mut end = line_end;
    while end > open_end && matches!(t.char_before(end), Some(' ' | '\t')) {
        end -= 1;
    }
    let mut beg = end;
    while beg > open_end && t.char_before(beg) == Some('#') {
        beg -= 1;
    }
    let closer = (beg < end && beg > open_end && matches!(t.char_before(beg), Some(' ' | '\t')))
        .then_some(beg..end);
    if let Some(c) = closer {
        swap_text(ed, c, &hashes)?;
    }
    swap_text(ed, open_beg..open_end, &hashes)
}

/// Indents or dedents a list item and what it holds: under the item
/// before, by its marker's width, or out to its parent item's column.
fn change_item(ed: &mut Editor, item: Node, demote: bool) -> CmdResult {
    let t = &ed.cur().text;
    let beg = t.bol(item.start_byte());
    let end = if t.bol(item.end_byte()) == item.end_byte() {
        item.end_byte()
    } else {
        t.bol(item.end_byte())
    };
    let Some(marker) = item.child(0) else {
        return Ok(());
    };
    if matches!(marker.kind(), "list_marker_dot" | "list_marker_parenthesis") {
        return Err(CmdError::user(
            "Ordered list items cannot be nested (grammar limitation)",
        ));
    }
    let delta = if demote {
        if item.prev_sibling().is_none() {
            return Ok(());
        }
        (marker.end_byte() - marker.start_byte()) as i64
    } else {
        let Some(grand) = item.parent().and_then(|l| l.parent()) else {
            return Ok(());
        };
        let col = indentation_col(ed, beg);
        if grand.kind() != "list_item" || col == 0 {
            return Ok(());
        }
        indentation_col(ed, grand.start_byte()) as i64 - col as i64
    };
    keeping_point(ed, |ed| {
        crate::commands::edit::indent_rigidly_by(ed, beg, end, delta)
    })
}

/// `markdown-ts-move-subtree-up` (`M-<up>`).
pub fn markdown_ts_move_subtree_up(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if crate::commands::mdtable::in_table(ed) {
        return crate::commands::mdtable::move_row(ed, false);
    }
    move_subtree(ed, true)
}

/// `markdown-ts-move-subtree-down` (`M-<down>`).
pub fn markdown_ts_move_subtree_down(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if crate::commands::mdtable::in_table(ed) {
        return crate::commands::mdtable::move_row(ed, true);
    }
    move_subtree(ed, false)
}

/// Swaps the list item or section at point with the one before or after
/// it, keeping the blank lines between them and after the second where
/// they were. Point goes to the same line of the moved one, at its start.
fn move_subtree(ed: &mut Editor, up: bool) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let item = list_item_at(ed, &tree);
    let (node, kind) = match item {
        Some(i) => (i, "list_item"),
        None => match node_at(&tree, pt).and_then(|n| up_to(n, "section")) {
            Some(s) => (s, "section"),
            None => return Ok(()),
        },
    };
    let sibling = if up {
        node.prev_sibling()
    } else {
        node.next_sibling()
    };
    let Some(sibling) = sibling.filter(|s| s.kind() == kind) else {
        return Ok(());
    };
    let (first, second) = if up { (sibling, node) } else { (node, sibling) };
    let t = &ed.cur().text;
    let start_of = |n: Node| {
        if kind == "list_item" {
            t.bol(n.start_byte())
        } else {
            n.start_byte()
        }
    };
    let (first_start, second_start, second_end) =
        (start_of(first), start_of(second), second.end_byte());
    let folded = |n: Node| {
        kind == "section" && crate::commands::outline::heading_folded(ed.cur(), n.start_byte())
    };
    let (first_folded, second_folded) = (folded(first), folded(second));
    let first_raw = t.slice_string(first_start..second_start);
    let first_text = first_raw.trim_end();
    let separator = &first_raw[first_text.len()..];
    let second_raw = t.slice_string(second_start..second_end);
    let second_text = second_raw.trim_end();
    let trailing = &second_raw[second_text.len()..];
    let line_offset = t.line_of(pt) as i64 - t.line_of(node.start_byte()) as i64;
    let new = format!("{second_text}{separator}{first_text}{trailing}");
    let to = if up {
        first_start
    } else {
        first_start + second_text.len() + separator.len()
    };
    ed.replace(first_start..second_end, &new)?;
    if kind == "section" {
        crate::commands::outline::set_subtree_hidden(ed, first_start, second_folded);
        let next = crate::commands::outline::next_heading_after(ed, first_start);
        crate::commands::outline::set_subtree_hidden(ed, next, first_folded);
    }
    ed.set_point(to);
    if line_offset != 0 {
        crate::commands::motion::forward_line(ed, line_offset);
    }
    Ok(())
}

/// `markdown-ts-toggle-checkbox` (`C-c C-c`).
pub fn markdown_ts_toggle_checkbox(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if crate::commands::mdtable::in_table(ed) {
        return crate::commands::mdtable::align_table_cmd(ed, arg);
    }
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pos = indentation_pos(ed, ed.point());
    let Some(item) = node_at(&tree, pos).and_then(|n| up_to(n, "list_item")) else {
        return Ok(());
    };
    let mut c = item.walk();
    let Some(marker) = item.children(&mut c).find(|n| {
        matches!(
            n.kind(),
            "task_list_marker_checked" | "task_list_marker_unchecked"
        )
    }) else {
        return Ok(());
    };
    let new = if marker.kind() == "task_list_marker_checked" {
        "[ ]"
    } else {
        "[x]"
    };
    let r = marker.byte_range();
    keeping_point(ed, |ed| swap_text(ed, r, new))
}

/// `markdown-ts-renumber-list` (`C-c C-r`): numbers the ordered list's
/// items one after another from its first number, or from the prefix
/// argument, keeping each marker's indentation and `.` or `)`.
pub fn markdown_ts_renumber_list(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let Some(list) = list_item_at(ed, &tree)
        .and_then(|i| i.parent())
        .filter(|l| l.kind() == "list")
    else {
        return Ok(());
    };
    let mut c = list.walk();
    let markers: Vec<Range<usize>> = list
        .children(&mut c)
        .filter(|n| n.kind() == "list_item")
        .filter_map(|n| n.child(0).map(|m| m.byte_range()))
        .collect();
    let Some(first) = markers.first() else {
        return Ok(());
    };
    let ordered = list
        .child(0)
        .and_then(|i| i.child(0))
        .is_some_and(|m| matches!(m.kind(), "list_marker_dot" | "list_marker_parenthesis"));
    if !ordered {
        return Ok(());
    }
    let t = &ed.cur().text;
    let base: i64 = if arg.is_none() {
        t.slice_string(first.clone())
            .trim()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .unwrap_or(0)
    } else {
        arg.count()
    };
    let count = markers.len();
    keeping_point(ed, |ed| {
        for (i, m) in markers.iter().enumerate().rev() {
            let t = &ed.cur().text;
            let bol = t.bol(m.start);
            let full = t.slice_string(bol..m.end);
            let digits_at = full.find(|c: char| c != ' ' && c != '\t').unwrap_or(0);
            let digits = full[digits_at..]
                .chars()
                .take_while(char::is_ascii_digit)
                .count();
            let (indent, suffix) = if digits > 0 {
                (&full[..digits_at], &full[digits_at + digits..])
            } else {
                ("", ". ")
            };
            let new = format!("{indent}{}{suffix}", base + i as i64);
            swap_text(ed, bol..m.end, &new)?;
        }
        Ok(())
    })?;
    ed.message(format!("Renumbered {count} items"));
    Ok(())
}

/// Reads a key for a command's argument, showing `prompt` (`interactive`'s
/// `c`).
fn read_char(ed: &mut Editor, prompt: &str) -> Result<char, CmdError> {
    let k = ed.read_key(Some(prompt))?;
    if k == crate::key::Key::ctrl('g') {
        return Err(CmdError::Quit);
    }
    match k.code {
        crate::key::KeyCode::Char(c) if k.mods.is_empty() => Ok(c),
        _ => Err(CmdError::user("Non-character input-event")),
    }
}

/// The emphasis markers `markdown-ts-emphasize` takes keys for.
const EMPHASIS: [(char, &str); 7] = [
    ('b', "**"),
    ('B', "__"),
    ('i', "*"),
    ('I', "_"),
    ('s', "~~"),
    ('c', "`"),
    ('a', "***"),
];

/// Whether the region is active and not empty (`use-region-p`).
fn use_region(ed: &Editor) -> Option<Range<usize>> {
    region_active(ed)
        .then(|| ed.cur().region())
        .flatten()
        .filter(|r| !r.is_empty())
}

/// The word at or just before `pos` (`bounds-of-thing-at-point 'word`).
fn word_bounds(ed: &Editor, pos: usize) -> Option<Range<usize>> {
    let t = &ed.cur().text;
    let mode = ed.cur().mode;
    let word = |c: Option<char>| {
        c.is_some_and(|c| crate::commands::motion::is_word_char_in(c, mode.word_punct()))
    };
    if !word(t.char_at(pos)) && !word(t.char_before(pos)) {
        return None;
    }
    let mut a = pos;
    while word(t.char_before(a)) {
        a = t.prev_char_pos(a);
    }
    let mut b = pos;
    while word(t.char_at(b)) {
        b = t.next_char_pos(b);
    }
    Some(a..b)
}

/// `markdown-ts-emphasize` (`C-c C-x C-f`).
pub fn markdown_ts_emphasize(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let c = read_char(
        ed,
        "Emphasis [b]old [B]old_ [i]talic [I]talic_ [a]ll [s]trike [c]ode SPC remove:",
    )?;
    if c == ' ' {
        return markdown_ts_remove_emphasis(ed, arg);
    }
    let Some(&(_, marker)) = EMPHASIS.iter().find(|e| e.0 == c) else {
        return Err(CmdError::user(format!("No such emphasis marker: {c}")));
    };
    if let Some(r) = use_region(ed).or_else(|| word_bounds(ed, ed.point())) {
        return keeping_point(ed, |ed| {
            ed.insert_at(r.end, marker)?;
            ed.insert_at(r.start, marker)
        });
    }
    ed.insert(&format!("{marker}{marker}"))?;
    let pt = ed.point();
    ed.set_point(pt - marker.len());
    Ok(())
}

/// `markdown-ts-remove-emphasis`: the outermost markers of the region, or
/// of the emphasis around point.
pub fn markdown_ts_remove_emphasis(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if let Some(r) = use_region(ed) {
        let text = ed.cur().text.slice_string(r.clone());
        let mut markers: Vec<&str> = EMPHASIS.iter().map(|e| e.1).collect();
        markers.sort_by_key(|m| std::cmp::Reverse(m.len()));
        let stripped = markers.iter().find_map(|m| {
            (text.len() >= 2 * m.len() && text.starts_with(m) && text.ends_with(m))
                .then(|| text[m.len()..text.len() - m.len()].to_string())
        });
        if let Some(s) = stripped {
            ed.replace(r.clone(), "")?;
            ed.insert_at(r.start, &s)?;
            ed.set_point(r.start + s.len());
        }
        return Ok(());
    }
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let Some((r, kind)) = noel_syntax::markdown::emphasis_at(&tree, &ed.cur().text, pt) else {
        return Ok(());
    };
    let m = match kind {
        "strong_emphasis" | "strikethrough" => 2,
        _ => 1,
    };
    let text = ed.cur().text.slice_string(r.clone());
    if text.len() < 2 * m {
        return Ok(());
    }
    let inner = &text[m..text.len() - m];
    let offset = pt.saturating_sub(r.start + m);
    ed.replace(r.clone(), inner)?;
    ed.set_point(r.start + offset.min(inner.len()));
    Ok(())
}

/// The fenced code block names `C-c C-, `` ` `` offers: markdown-ts-mode's
/// own short names and the tags of the buffer's fenced blocks.
fn language_candidates(ed: &mut Editor) -> Vec<String> {
    let mut v: Vec<String> = [
        "sh",
        "shell",
        "c#",
        "cpp",
        "el",
        "elisp",
        "golang",
        "gomod",
        "gowork",
        "javascript",
        "md",
        "py",
        "rb",
        "rs",
        "tex",
        "ts",
        "yml",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if let Some(tree) = tree(ed) {
        for b in code_blocks(&tree) {
            if let Some(tag) = b.tag {
                let tag = ed.cur().text.slice_string(tag);
                if !v.contains(&tag) {
                    v.push(tag);
                }
            }
        }
    }
    v
}

/// `markdown-ts-insert-structure` (`C-c C-,`).
pub fn markdown_ts_insert_structure(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let c = read_char(
        ed,
        "Structure [`]back-tick code block [~]tilde code block [q]uote [d]ivider [t]able:",
    )?;
    match c {
        '`' | '~' => {
            let candidates = language_candidates(ed);
            let lang = ed.completing_read(
                "Code block language: ",
                candidates,
                crate::minibuffer::Require::Confirm,
                "",
                crate::minibuffer::HistKind::MarkdownLanguage,
                Vec::new(),
            )?;
            let lang: String = lang.chars().filter(|c| *c != ' ' && *c != '\t').collect();
            let fence = c.to_string().repeat(3);
            if let Some(r) = use_region(ed) {
                return keeping_point(ed, |ed| {
                    let t = &ed.cur().text;
                    let close = if t.bol(r.end) == r.end {
                        format!("{fence}\n")
                    } else {
                        format!("\n{fence}\n")
                    };
                    ed.insert_at(r.end, &close)?;
                    ed.insert_at(r.start, &format!("{fence}{lang}\n"))
                });
            }
            ed.insert(&format!("{fence}{lang}\n\n{fence}"))?;
            crate::commands::motion::forward_line(ed, -1);
            Ok(())
        }
        'q' => {
            if let Some(r) = use_region(ed) {
                return keeping_point(ed, |ed| {
                    let end = ed.cur_mut().text.add_marker(r.end, Insertion::StayBefore);
                    let mut pos = r.start;
                    while pos < ed.cur().text.marker_pos(end) {
                        ed.insert_at(pos, "> ")?;
                        let t = &ed.cur().text;
                        let e = t.eol(pos);
                        if e >= t.len() {
                            break;
                        }
                        pos = e + 1;
                    }
                    ed.cur_mut().text.remove_marker(end);
                    Ok(())
                });
            }
            ed.insert("> ")
        }
        'd' => {
            let t = &ed.cur().text;
            if t.bol(ed.point()) != ed.point() {
                ed.insert("\n")?;
            }
            ed.insert("\n---\n\n")
        }
        't' => crate::commands::mdtable::markdown_ts_table_insert_table(ed, PrefixArg::None),
        c => Err(CmdError::user(format!("No such structure: {c}"))),
    }
}

/// A fenced code block: its opening fence, its tag, its code and its
/// closing fence, if it has one.
struct CodeBlock {
    open: usize,
    tag: Option<Range<usize>>,
    content: Option<Range<usize>>,
    close: Option<usize>,
}

fn code_blocks(tree: &Tree) -> Vec<CodeBlock> {
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        if n.kind() == "fenced_code_block" {
            let mut c = n.walk();
            let children: Vec<Node> = n.children(&mut c).collect();
            let delims: Vec<usize> = children
                .iter()
                .filter(|c| c.kind() == "fenced_code_block_delimiter")
                .map(|c| c.start_byte())
                .collect();
            let tag = children
                .iter()
                .find(|c| c.kind() == "info_string")
                .and_then(|i| first_descendant(*i, "language"))
                .map(|l| l.byte_range());
            let content = children
                .iter()
                .find(|c| c.kind() == "code_fence_content")
                .map(|c| c.byte_range());
            if let Some(&open) = delims.first() {
                out.push(CodeBlock {
                    open,
                    tag,
                    content,
                    close: delims.get(1).copied(),
                });
            }
            continue;
        }
        let mut c = n.walk();
        let children: Vec<Node> = n.children(&mut c).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

/// The code block whose code `pos` is in (`markdown-ts-at-code-block-p`).
fn code_block_at(blocks: &[CodeBlock], pos: usize) -> Option<&CodeBlock> {
    blocks.iter().find(|b| {
        b.content
            .as_ref()
            .is_some_and(|r| r.start <= pos && pos < r.end)
    })
}

fn block_definition(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let blocks = tree(ed).map(|t| code_blocks(&t)).unwrap_or_default();
    if let Some(block) = code_block_at(&blocks, ed.point())
        && let Some(tag) = &block.tag
        && let Some(lang) =
            noel_syntax::markdown::fence_lang(&ed.cur().text.slice_string(tag.clone()))
        && let Some(content) = &block.content
    {
        return crate::lsp::xref::block_definition(ed, lang, content.clone());
    }
    crate::lsp::xref::find_definitions(ed, arg)
}

/// Whether point is in a fenced code block's code.
fn in_code_block(ed: &mut Editor) -> bool {
    let pt = ed.point();
    tree(ed).is_some_and(|t| code_block_at(&code_blocks(&t), pt).is_some())
}

/// `markdown-ts-move-to-next-code-block` (`C-c C-v n`): to the next
/// opening fence, or with a prefix argument, the closing fence of the code
/// block point is in.
pub fn markdown_ts_move_to_next_code_block(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_to_code_block(ed, !arg.is_none(), false)
}

/// `markdown-ts-move-to-previous-code-block` (`C-c C-v p`): to the opening
/// fence before, but not the one of the code block point is in, or with a
/// prefix argument, that one.
pub fn markdown_ts_move_to_previous_code_block(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_to_code_block(ed, !arg.is_none(), true)
}

fn move_to_code_block(ed: &mut Editor, remain: bool, backward: bool) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return Ok(());
    };
    let pt = ed.point();
    let blocks = code_blocks(&tree);
    let here = code_block_at(&blocks, pt);
    let to = if remain {
        here.and_then(|b| if backward { Some(b.open) } else { b.close })
    } else if backward {
        let own = here.map(|b| b.open);
        blocks
            .iter()
            .rev()
            .map(|b| b.open)
            .find(|&o| o < pt && Some(o) != own)
    } else {
        blocks.iter().map(|b| b.open).find(|&o| o > pt)
    };
    if let Some(p) = to {
        ed.set_point(p);
    }
    Ok(())
}

/// `markdown-ts-toggle-inline-images` (`C-c C-x C-v`): which a terminal
/// doesn't show either way.
pub fn markdown_ts_toggle_inline_images(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let on = !ed.cur().inline_images;
    ed.cur_mut().inline_images = on;
    ed.message(format!(
        "Inline images {}",
        if on { "enabled" } else { "disabled" }
    ));
    Ok(())
}

/// `RET`, `C-j` and `M-RET` in a fenced code block's code
/// (`markdown-ts--code-block-newline`): a newline, which the block's
/// language doesn't indent, as in the oracle Emacs.
pub fn markdown_ts_code_block_newline(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if in_code_block(ed) {
        return ed.insert("\n");
    }
    crate::commands::edit::electric_newline_and_maybe_indent(ed, arg)
}

/// `M-q` in a fenced code block's code
/// (`markdown-ts--code-block-fill-paragraph`), which leaves it as it is,
/// as in the oracle Emacs; elsewhere, and with a region wherever point
/// is, `fill-paragraph`.
pub fn markdown_ts_code_block_fill_paragraph(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let region = ed.cur().region().is_some_and(|r| !r.is_empty());
    if !region && in_code_block(ed) {
        return Ok(());
    }
    crate::commands::fill::fill_paragraph(ed, arg)
}

/// `markdown-ts-toggle-hide-markup` (`C-c C-x C-m`).
pub fn markdown_ts_toggle_hide_markup(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.cur_mut();
    b.hide_markup = !b.hide_markup;
    *b.markup_cache.borrow_mut() = None;
    ed.needs_redisplay = true;
    Ok(())
}
