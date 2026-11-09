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

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    let c = CmdFlags::CHANGES;
    vec![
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
            "markdown-ts-renumber-list",
            markdown_ts_renumber_list,
            c,
            "&optional START",
            "Renumber the ordered list at point.\nNumbers are assigned sequentially starting from the first item's\nnumber.  With a prefix argument START, start numbering from that\nvalue instead.  Does nothing for unordered lists."
        ),
    ]
}

/// The current buffer's block tree, brought up to date; `None` outside
/// Markdown or before a parse.
fn tree(ed: &mut Editor) -> Option<Tree> {
    if ed.cur().mode.lang() != Some(noel_syntax::Lang::Markdown) {
        return None;
    }
    ed.update_syntax();
    let buf = ed.cur();
    buf.syntax.as_ref()?.tree_for(&buf.text).cloned()
}

/// The leaf at `pos`, as `treesit-node-at` finds it: down through the
/// first child that ends past `pos`; or if that is a leaf after `pos`, a
/// node ending at `pos` if there is one; past all the text, the last leaf.
fn node_at(tree: &Tree, pos: usize) -> Option<Node<'_>> {
    let root = tree.root_node();
    let descend = |p: usize| {
        let mut node = root;
        while let Some(next) = node.first_child_for_byte(p) {
            node = next;
        }
        node
    };
    let node = descend(pos);
    if node.id() == root.id() {
        let mut node = root;
        while let Some(last) = node.child(node.child_count().checked_sub(1)? as _) {
            node = last;
        }
        return Some(node);
    }
    if node.start_byte() <= pos {
        return Some(node);
    }
    let before = descend(pos.saturating_sub(1));
    Some(if before.end_byte() == pos {
        before
    } else {
        node
    })
}

/// `n` or its nearest ancestor of kind `kind`.
fn up_to<'t>(n: Node<'t>, kind: &str) -> Option<Node<'t>> {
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
fn indentation_pos(ed: &Editor, pos: usize) -> usize {
    let t = &ed.cur().text;
    let bol = t.bol(pos);
    crate::commands::motion::skip_whitespace(t, bol, t.eol(bol))
}

fn indentation_col(ed: &Editor, pos: usize) -> usize {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    crate::commands::edit::current_indentation(&ed.cur().text, ed.cur().text.bol(pos), tw)
}

fn column(ed: &Editor, pos: usize) -> usize {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    crate::display::layout::current_column(&ed.cur().text, pos, tw)
}

/// The innermost list item that holds the start of point's line text, or
/// in a block quote, the text after its `>`s (`markdown-ts--list-item-at-point`).
fn list_item_at<'t>(ed: &Editor, tree: &'t Tree) -> Option<Node<'t>> {
    let containing = |pos: usize| {
        let n = up_to(node_at(tree, pos)?, "list_item")?;
        (n.start_byte() <= pos && pos < n.end_byte()).then_some(n)
    };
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
fn keeping_point(ed: &mut Editor, f: impl FnOnce(&mut Editor) -> CmdResult) -> CmdResult {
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
fn quote_prefix(ed: &Editor, pos: usize) -> String {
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
fn item_text_column(ed: &Editor, item: Node) -> usize {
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
pub fn markdown_ts_newline(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let Some(tree) = tree(ed) else {
        return ed.insert("\n");
    };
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
    ed.insert("\n")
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
    let Some(tree) = tree(ed) else {
        return markdown_ts_newline(ed, arg);
    };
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
    promote_or_demote(ed, -1)
}

/// `markdown-ts-demote` (`M-<right>`).
pub fn markdown_ts_demote(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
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
    move_subtree(ed, true)
}

/// `markdown-ts-move-subtree-down` (`M-<down>`).
pub fn markdown_ts_move_subtree_down(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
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
pub fn markdown_ts_toggle_checkbox(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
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
