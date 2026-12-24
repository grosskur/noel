//! markdown-ts-mode's filling (design §15.6). `M-q` fills what point is in
//! by itself: a list item's first paragraph, a block quote's paragraph or
//! an HTML comment, each behind the prefix that continues it (blanks to
//! the item's text, the quote's `>`s, blanks to the comment's text). It
//! leaves fenced and indented code and tables alone. Elsewhere, and for
//! each paragraph of a region, it fills as text does, where a list item,
//! and a code block or table, is a paragraph of its own.
//!
//! It works as markdown-ts-mode's does, whose oddities are part of what
//! `M-q` does there. The item, the quote's paragraph or the comment is
//! all of the buffer that the fill sees (`narrow-to-region`): point moves
//! into it, columns on its first line count from its start, and its
//! paragraphs are the lines that start with the prefix, with the line
//! before them (`forward-paragraph` with a fill prefix). So a line that
//! continues an item without its indentation is a paragraph by itself.

use std::ops::Range;

use noel_syntax::{Node, Tree};
use noel_text::Text;

use crate::command::CmdResult;
use crate::commands::fill::{Paragraph, adaptive_prefix, context_prefix, loose_prefix_len, refill};
use crate::commands::markdown::{
    column, indentation_pos, item_containing, item_text_column, list_item_at, node_at,
    quote_prefix, tree,
};
use crate::commands::motion::{Paragraphs, forward_paragraph_in};
use crate::editor::Editor;
use crate::settings::s;

/// The blocks that aren't filled
/// (`markdown-ts--fill-unfillable-block-query`).
const UNFILLABLE: [&str; 3] = ["fenced_code_block", "indented_code_block", "pipe_table"];

/// `n`'s nearest ancestor of one of `kinds` (`treesit-parent-until`).
fn ancestor<'t>(n: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut n = n.parent();
    while let Some(x) = n {
        if kinds.contains(&x.kind()) {
            return Some(x);
        }
        n = x.parent();
    }
    None
}

/// The unfillable block that holds the character at `pos`.
fn unfillable_at(tree: &Tree, pos: usize) -> Option<Node<'_>> {
    let mut n = tree.root_node();
    loop {
        let mut c = n.walk();
        let child = n
            .children(&mut c)
            .find(|c| c.start_byte() <= pos && pos < c.end_byte())?;
        if UNFILLABLE.contains(&child.kind()) {
            return Some(child);
        }
        n = child;
    }
}

fn skip_forward(t: &Text, mut pos: usize, set: &[char]) -> usize {
    while t.char_at(pos).is_some_and(|c| set.contains(&c)) {
        pos += 1;
    }
    pos
}

fn skip_backward(t: &Text, mut pos: usize, set: &[char], limit: usize) -> usize {
    while pos > limit && t.char_before(pos).is_some_and(|c| set.contains(&c)) {
        pos -= 1;
    }
    pos
}

/// The text a fill is narrowed to, and the prefix that its paragraphs'
/// lines after the first start with.
struct Narrowed<'a> {
    t: &'a Text,
    start: usize,
    end: usize,
    prefix: &'a str,
}

impl Narrowed<'_> {
    fn bol(&self, pos: usize) -> usize {
        self.t.bol(pos).max(self.start)
    }

    fn eol(&self, pos: usize) -> usize {
        self.t.eol(pos).min(self.end)
    }

    /// The start of the line after `pos`'s, or the end.
    fn next_line(&self, pos: usize) -> usize {
        match self.t.eol(pos) {
            e if e >= self.end => self.end,
            e => e + 1,
        }
    }

    /// The start of the line before the one that starts at `bol`, or
    /// the start.
    fn prev_line(&self, bol: usize) -> usize {
        match bol {
            b if b <= self.start => self.start,
            b => self.bol(b - 1),
        }
    }

    fn has_prefix(&self, bol: usize) -> bool {
        bol + self.prefix.len() <= self.end && self.t.starts_with_at(bol, self.prefix)
    }

    /// Whether the line at `bol` separates paragraphs: a blank one, or
    /// one with only the prefix.
    fn separates(&self, bol: usize) -> bool {
        let eol = self.eol(bol);
        let blank = |from: usize, form_feed: bool| {
            self.t
                .slice_string(from.min(eol)..eol)
                .chars()
                .all(|c| c == ' ' || c == '\t' || (form_feed && c == '\x0c'))
        };
        blank(bol, true) || (self.has_prefix(bol) && blank(bol + self.prefix.len(), false))
    }

    /// The paragraph at or after `pos`: its first line, the lines after
    /// it that start with the prefix, and those before it that do and the
    /// line before them. `None` with no line of text from `pos`'s on.
    fn paragraph(&self, pos: usize) -> Option<Range<usize>> {
        let mut p = self.bol(pos);
        while p < self.end && self.separates(p) {
            p = self.next_line(p);
        }
        if p >= self.end {
            return None;
        }
        p = self.next_line(p);
        while p < self.end && !self.separates(p) && self.has_prefix(p) {
            p = self.next_line(p);
        }
        let end = p;
        // Back from there: over separators to the paragraph's last line,
        // and over the lines that start with the prefix.
        let mut q = self.bol(self.t.prev_char_pos(end));
        while q > self.start && self.separates(q) {
            q = self.prev_line(q);
        }
        while q > self.start && !self.separates(q) && self.has_prefix(q) {
            q = self.prev_line(q);
        }
        if q == self.start {
            return Some(self.start..end);
        }
        // The line that stopped it is the paragraph's first, unless it
        // separates; an empty line before the paragraph goes with it.
        while q < self.end && self.separates(q) {
            q = self.next_line(q);
        }
        let after_empty = q > self.start && self.bol(q - 1) == q - 1;
        Some(if after_empty { q - 1 } else { q }..end)
    }
}

/// A paragraph to refill, and the newlines after it that go: all that
/// end it but the last, as `fill-region-as-paragraph` leaves one.
struct Fill {
    paragraph: Paragraph,
    newlines: Range<usize>,
}

/// Where the lines with text in `from..to` are, as
/// `fill-region-as-paragraph` takes them: where the first one starts as
/// the fill sees it (not before `start`), where its text is taken from,
/// and the end without its newlines. `None` with no text, or with the
/// ends the wrong way around, which fills nothing.
struct Bounds {
    line: usize,
    from: usize,
    to: usize,
    newlines: Range<usize>,
}

fn bounds(t: &Text, from: usize, end: usize, start: usize) -> Option<Bounds> {
    let mut text = from;
    while text < end && matches!(t.char_at(text), Some(' ' | '\t' | '\n')) {
        text += 1;
    }
    let line = t.bol(text).max(start);
    let from = line.max(from);
    let mut to = end;
    while to > from && t.char_before(to) == Some('\n') {
        to -= 1;
    }
    (to > text).then_some(Bounds {
        line,
        from,
        to,
        newlines: to..end.saturating_sub(1).max(to),
    })
}

/// The paragraph to refill behind `prefix` in `b`. The prefix is taken
/// off the lines after the first, however its blanks are written
/// (`fill-delete-prefix`). The first line keeps what it starts with, the
/// prefix or blanks, and the rest of it is text: a list item's marker is
/// its first word.
fn paragraph(t: &Text, b: Bounds, prefix: &str) -> Fill {
    let Bounds { line, from, to, .. } = b;
    let mut texts = Vec::new();
    let mut first_prefix = String::new();
    let mut bol = from;
    loop {
        let eol = t.eol(bol).min(to);
        let l = t.slice_string(bol..eol);
        let mut skip = loose_prefix_len(&l, prefix);
        if bol == from {
            if skip == 0 {
                skip = l.len() - l.trim_start_matches([' ', '\t']).len();
            }
            first_prefix = t.slice_string(line..from + skip);
        }
        texts.push(bol + skip..eol);
        if eol >= to {
            break;
        }
        bol = eol + 1;
    }
    // A line consisting only of a prefix still needs the space
    // contributed by the joined line break.
    if texts.len() > 1 && texts[0].is_empty() && !first_prefix.trim().is_empty() {
        first_prefix.push(' ');
    }
    Fill {
        paragraph: Paragraph {
            range: line..to,
            texts,
            first_prefix,
            rest_prefix: prefix.to_string(),
            suffix: String::new(),
            docstring: None,
        },
        newlines: b.newlines,
    }
}

impl Fill {
    fn apply(self, ed: &mut Editor) -> CmdResult {
        if !self.newlines.is_empty() {
            ed.replace(self.newlines, "")?;
        }
        refill(ed, self.paragraph)
    }
}

/// Where narrowing to `r` leaves point, and the paragraph to refill
/// there behind `prefix`.
fn narrowed(ed: &Editor, r: Range<usize>, prefix: &str) -> (usize, Option<Fill>) {
    let t = &ed.cur().text;
    let pt = ed.point().clamp(r.start, r.end);
    let n = Narrowed {
        t,
        start: r.start,
        end: r.end,
        prefix,
    };
    let p = n
        .paragraph(pt)
        .and_then(|p| bounds(t, p.start, p.end, r.start))
        .map(|b| paragraph(t, b, prefix));
    (pt, p)
}

/// `markdown-ts--fill-list-item`: the item's own first paragraph, or
/// with none all of it, behind blanks as wide as the column of its text.
fn item(ed: &Editor, item: Node) -> (usize, Option<Fill>) {
    let prefix = " ".repeat(item_text_column(ed, item));
    let mut c = item.walk();
    let end = item
        .children(&mut c)
        .find(|c| c.kind() == "paragraph")
        .map_or(item.end_byte(), |p| p.end_byte());
    narrowed(ed, item.start_byte()..end, &prefix)
}

/// How long a list marker and its blank are at `pos`, as
/// `markdown-ts--fill-block-quote` skips one.
fn list_marker_len(t: &Text, pos: usize) -> usize {
    let digits = skip_forward(t, pos, &['0', '1', '2', '3', '4', '5', '6', '7', '8', '9']) - pos;
    let marker = match t.char_at(pos) {
        Some('-' | '*' | '+') => 1,
        _ if digits > 0 && matches!(t.char_at(pos + digits), Some('.' | ')')) => digits + 1,
        _ => return 0,
    };
    match t.char_at(pos + marker) {
        Some(' ') => marker + 1,
        _ => 0,
    }
}

/// `markdown-ts--fill-block-quote`: the paragraph that the text of
/// point's line is in, behind the line's `>`s, and in a list item blanks
/// to its text too.
fn quote(ed: &Editor, tree: &Tree) -> (usize, Option<Fill>) {
    let t = &ed.cur().text;
    let pt = ed.point();
    let mut content = skip_forward(t, t.bol(pt), &['>', ' ', '\t']);
    content += list_marker_len(t, content);
    let content = t.next_char_pos(content).min(t.len());
    let Some(para) = node_at(tree, content).and_then(|n| ancestor(n, &["paragraph"])) else {
        return (pt, None);
    };
    // Without the `>`s of the blank lines after it, which the grammar
    // gives the paragraph.
    let mut c = para.walk();
    let end = para
        .children(&mut c)
        .filter(|c| c.kind() == "inline")
        .last()
        .map_or(para.end_byte(), |i| i.end_byte());
    let mut prefix = quote_prefix(ed, pt);
    if let Some(item) = ancestor(para, &["list_item"]) {
        let extra = item_text_column(ed, item).saturating_sub(prefix.chars().count());
        prefix.push_str(&" ".repeat(extra));
    }
    narrowed(ed, t.bol(para.start_byte())..end, &prefix)
}

/// `markdown-ts--fill-html-comment`: the HTML block point is in, if it is
/// a comment, behind blanks to the text after its `<!-- `.
fn comment(ed: &Editor, tree: &Tree) -> Option<(usize, Option<Fill>)> {
    const KINDS: [&str; 2] = ["html_block", "comment"];
    let n = node_at(tree, ed.point())?;
    let block = ancestor(n, &KINDS).or_else(|| KINDS.contains(&n.kind()).then_some(n))?;
    if !ed.cur().text.starts_with_at(block.start_byte(), "<!--") {
        return None;
    }
    let prefix = " ".repeat(column(ed, block.start_byte()) + "<!-- ".len());
    Some(narrowed(ed, block.byte_range(), &prefix))
}

/// `markdown-ts--fill-forward-paragraph`, by one paragraph: to the end
/// of the unfillable block at point, forward or backward; past the list
/// item at point or after it, or back to its start; else as text's
/// paragraphs go, by `style`.
fn forward_paragraph(
    ed: &Editor,
    tree: &Tree,
    point: usize,
    forward: bool,
    style: Paragraphs,
) -> usize {
    const WS: [char; 3] = [' ', '\t', '\n'];
    let t = &ed.cur().text;
    // Backward, it goes by the last character before point's blanks.
    let pos = match forward {
        true => point,
        false => t.prev_char_pos(skip_backward(t, point, &WS, 0)),
    };
    if let Some(block) = unfillable_at(tree, pos) {
        return block.end_byte();
    }
    let item = item_containing(tree, indentation_pos(ed, pos))
        .or_else(|| item_containing(tree, skip_forward(t, point, &WS)).filter(|_| forward));
    if let Some(item) = item {
        let target = match forward {
            // After its last line of text: the item's node goes on over
            // the blank lines after it.
            true => {
                let last = skip_backward(t, item.end_byte(), &WS, item.start_byte());
                t.next_char_pos(t.eol(last))
            }
            false => item.start_byte(),
        };
        if (forward && target > point) || (!forward && target < point) {
            return target;
        }
    }
    forward_paragraph_in(t, point, if forward { 1 } else { -1 }, style)
}

/// The fill prefix of the line at `bol` (`markdown-ts--adaptive-fill`):
/// in a list item, blanks as wide as the column of its text; else the
/// blanks and marks it starts with.
fn adaptive(ed: &Editor, tree: &Tree, bol: usize) -> String {
    let t = &ed.cur().text;
    match item_containing(tree, indentation_pos(ed, bol)) {
        Some(item) => " ".repeat(item_text_column(ed, item)),
        None => adaptive_prefix(&t.slice_string(bol..t.eol(bol))).to_string(),
    }
}

/// The paragraph to refill of `from..to`, behind the prefix that its
/// first two lines give (`fill-context-prefix`): none when its second
/// line starts a paragraph, as a blank one does.
fn adaptive_paragraph(ed: &Editor, tree: &Tree, from: usize, to: usize) -> Option<Fill> {
    let t = &ed.cur().text;
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let b = bounds(t, from, to, 0)?;
    let (from, to) = (b.from, b.to);
    let first = adaptive(ed, tree, t.bol(from));
    let second = t.next_char_pos(t.eol(from));
    let prefix = if second >= to || second <= t.eol(from) {
        context_prefix(&first, None, tw)
    } else if matches!(t.char_at(second), Some('\x0c'))
        || t.slice_string(second..t.eol(second))
            .chars()
            .all(|c| c == ' ' || c == '\t')
    {
        String::new()
    } else {
        context_prefix(&first, Some(&adaptive(ed, tree, second)), tw)
    };
    Some(paragraph(t, b, &prefix))
}

/// Where `M-q` leaves point before it fills, and the paragraph it fills
/// (`markdown-ts--fill-paragraph`, and `fill-paragraph` after it).
fn plan(ed: &Editor, tree: &Tree) -> (usize, Option<Fill>) {
    let t = &ed.cur().text;
    let pt = ed.point();
    if unfillable_at(tree, pt).is_some() {
        return (pt, None);
    }
    if let Some(i) = list_item_at(ed, tree) {
        return match ancestor(i, &["block_quote"]) {
            Some(_) => quote(ed, tree),
            None => item(ed, i),
        };
    }
    let in_quote = |pos: usize| node_at(tree, pos).and_then(|n| ancestor(n, &["block_quote"]));
    let blank = t
        .slice_string(t.bol(pt)..t.eol(pt))
        .chars()
        .all(|c| c == ' ' || c == '\t');
    if blank {
        // On a blank line before a list, its first item.
        let next = skip_forward(t, pt, &[' ', '\t', '\n']);
        if let Some(i) = node_at(tree, next).and_then(|n| ancestor(n, &["list_item"])) {
            return item(ed, i);
        }
    } else if in_quote(indentation_pos(ed, pt)).is_some() {
        return quote(ed, tree);
    } else if let Some(filled) = comment(ed, tree) {
        return filled;
    }
    // As text, as in any mode with comments that fills so: a line that
    // starts a comment starts a paragraph, and one that starts this
    // paragraph, before point's line and at the left margin, is left out.
    let end = forward_paragraph(ed, tree, t.bol(pt), true, Paragraphs::HtmlComments);
    let mut start = forward_paragraph(ed, tree, end, false, Paragraphs::HtmlComments);
    if start < pt {
        let eol = t.eol(start);
        let first = match t.char_at(start) {
            Some('\x0c') => start + 2,
            _ if skip_forward(t, start, &[' ', '\t']) == eol => eol + 1,
            _ => start,
        };
        if t.starts_with_at(first, "<!--") {
            start = t.next_char_pos(t.eol(first));
        }
    }
    (pt, adaptive_paragraph(ed, tree, start, end))
}

/// `fill-paragraph` in Markdown; `None` without a tree.
pub(super) fn fill_paragraph(ed: &mut Editor) -> Option<CmdResult> {
    let tree = tree(ed)?;
    let (point, paragraph) = plan(ed, &tree);
    if point != ed.point() {
        ed.set_point(point);
    }
    Some(match paragraph {
        Some(p) => p.apply(ed),
        None => Ok(()),
    })
}

/// `fill-region` in Markdown, each paragraph between `start` and `end`
/// by itself; `None` without a tree.
pub(super) fn fill_region(ed: &mut Editor, start: usize, end: usize) -> Option<CmdResult> {
    let tree = tree(ed)?;
    let mut paragraphs = Vec::new();
    let mut p = ed.cur().text.bol(start);
    while p < end {
        let next = forward_paragraph(ed, &tree, p, true, Paragraphs::Text);
        let to = next.min(end);
        let from = forward_paragraph(ed, &tree, next, false, Paragraphs::Text).max(start);
        if from >= p && from < to {
            paragraphs.extend(adaptive_paragraph(ed, &tree, from, to));
        }
        if to <= p {
            break;
        }
        p = to;
    }
    // From the last one, so that the others stay where they were found.
    for para in paragraphs.into_iter().rev() {
        if let Err(e) = para.apply(ed) {
            return Some(Err(e));
        }
    }
    Some(Ok(()))
}
