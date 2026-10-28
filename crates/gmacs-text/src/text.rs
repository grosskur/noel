//! The text of a buffer: a rope plus markers, undo, a change log and a
//! modification tick, all updated together by [`Text::replace`] (design
//! §8.2).

use std::collections::VecDeque;
use std::fmt;
use std::ops::Range;

use ropey::{LineType, Rope, RopeSlice};
use slotmap::{SlotMap, new_key_type};
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

use crate::undo::Undo;

new_key_type! {
    /// A marker in one [`Text`].
    pub struct MarkerId;
}

/// What a marker does when text is inserted exactly at its position.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Insertion {
    /// Stay before the inserted text (Emacs's default, insertion type nil).
    StayBefore,
    /// Move after the inserted text (insertion type t).
    Advance,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Marker {
    pub(crate) pos: usize,
    pub(crate) insertion: Insertion,
    /// Whether undoing a deletion moves it back to where it was in the
    /// deleted text, as it does Emacs's markers but not its overlays.
    pub(crate) undone: bool,
}

/// A tree-sitter style position: 0-based row, and the byte offset within
/// the row.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, PartialOrd, Ord)]
pub struct Point {
    pub row: usize,
    pub column: usize,
}

/// One entry of the change log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Edit {
    pub start: usize,
    pub old_end: usize,
    pub new_end: usize,
    pub start_point: Point,
    pub old_end_point: Point,
    pub new_end_point: Point,
    /// The modification tick after this edit.
    pub tick: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextError {
    /// The text is read-only ("Buffer is read-only").
    ReadOnly,
    /// A position past the end of the text.
    OutOfBounds { pos: usize, len: usize },
    /// A position inside a UTF-8 character.
    NotCharBoundary(usize),
    /// A range whose start is after its end.
    InvalidRange { start: usize, end: usize },
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TextError::ReadOnly => write!(f, "text is read-only"),
            TextError::OutOfBounds { pos, len } => {
                write!(f, "position {pos} is out of bounds (length {len})")
            }
            TextError::NotCharBoundary(pos) => {
                write!(f, "position {pos} is not a character boundary")
            }
            TextError::InvalidRange { start, end } => write!(f, "invalid range {start}..{end}"),
        }
    }
}

impl std::error::Error for TextError {}

/// How many change-log entries to keep. Consumers that fall further behind
/// treat the whole text as changed.
const CHANGE_LOG_LIMIT: usize = 4096;

/// Text plus everything that must change with it.
pub struct Text {
    rope: Rope,
    markers: SlotMap<MarkerId, Marker>,
    /// Point is a marker that [`Text::insert_at_point`] moves explicitly.
    point: MarkerId,
    pub(crate) undo: Undo,
    changes: VecDeque<Edit>,
    tick: u64,
    saved_tick: u64,
    /// Incremented each time the text is saved, so undoing the first change
    /// after a save clears the modified flag only if no later save happened
    /// (Emacs compares the visited file's modtime).
    save_generation: u64,
    read_only: bool,
}

impl Default for Text {
    fn default() -> Text {
        Text::new()
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Text")
            .field("len", &self.len())
            .field("point", &self.point())
            .field("tick", &self.tick)
            .finish_non_exhaustive()
    }
}

impl Text {
    pub fn new() -> Text {
        Text::from_rope(Rope::new())
    }

    pub fn from_rope(rope: Rope) -> Text {
        let mut markers = SlotMap::with_key();
        let point = markers.insert(Marker {
            pos: 0,
            insertion: Insertion::StayBefore,
            undone: true,
        });
        Text {
            rope,
            markers,
            point,
            undo: Undo::default(),
            changes: VecDeque::new(),
            tick: 1,
            saved_tick: 1,
            save_generation: 0,
            read_only: false,
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Text {
        Text::from_rope(Rope::from_str(s))
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    pub fn len(&self) -> usize {
        self.rope.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rope.len() == 0
    }

    /// The modification tick. It increases with every change.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn is_modified(&self) -> bool {
        self.tick != self.saved_tick
    }

    /// Marks the text as saved: unmodified now, and a new save generation.
    pub fn mark_saved(&mut self) {
        self.saved_tick = self.tick;
        self.save_generation += 1;
    }

    /// Sets or clears the modified flag without saving
    /// (`set-buffer-modified-p`).
    pub fn set_modified(&mut self, modified: bool) {
        if modified {
            if !self.is_modified() {
                self.saved_tick = 0;
            }
        } else {
            self.saved_tick = self.tick;
        }
    }

    pub(crate) fn save_generation(&self) -> u64 {
        self.save_generation
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    /// Replaces the whole text without recording undo, for loading and
    /// reverting a file. Markers move to the start, the change log records
    /// one edit, and undo history is cleared.
    pub fn reset(&mut self, rope: Rope) {
        let old_len = self.len();
        let old_end_point = self.point_at(old_len);
        self.rope = rope;
        let new_len = self.len();
        for m in self.markers.values_mut() {
            m.pos = 0;
        }
        self.tick += 1;
        self.push_change(Edit {
            start: 0,
            old_end: old_len,
            new_end: new_len,
            start_point: Point::default(),
            old_end_point,
            new_end_point: self.point_at(new_len),
            tick: self.tick,
        });
        self.undo.clear();
    }

    // ----------------------------------------------------------------
    // Validation.

    fn check(&self, pos: usize) -> Result<(), TextError> {
        if pos > self.len() {
            Err(TextError::OutOfBounds {
                pos,
                len: self.len(),
            })
        } else if !self.rope.is_char_boundary(pos) {
            Err(TextError::NotCharBoundary(pos))
        } else {
            Ok(())
        }
    }

    /// Panics unless `pos` is a valid position. Always on, in release
    /// builds too (design §22).
    #[track_caller]
    fn assert_pos(&self, pos: usize) {
        if let Err(e) = self.check(pos) {
            panic!("gmacs-text: {e}");
        }
    }

    pub fn is_valid_pos(&self, pos: usize) -> bool {
        self.check(pos).is_ok()
    }

    // ----------------------------------------------------------------
    // The edit primitive.

    /// The only way to change the text. Replaces `range` with `new`,
    /// recording undo, adjusting markers and logging the change. Everything
    /// is checked before anything changes. Returns the new tick.
    pub fn replace(&mut self, range: Range<usize>, new: &str) -> Result<u64, TextError> {
        let Range { start, end } = range;
        if start > end {
            return Err(TextError::InvalidRange { start, end });
        }
        self.check(start)?;
        self.check(end)?;
        if self.read_only {
            return Err(TextError::ReadOnly);
        }
        if start == end && new.is_empty() {
            return Ok(self.tick);
        }

        let start_point = self.point_at(start);
        let old_end_point = self.point_at(end);

        // Undo recording, in the order Emacs's insdel.c uses.
        let old_text = if start < end {
            Some(self.slice_string(start..end))
        } else {
            None
        };
        match &old_text {
            None => self.record_insert(start, new.len()),
            Some(old) if new.is_empty() => self.record_delete(start, old.clone(), true),
            Some(old) => {
                self.record_insert(end, new.len());
                self.record_delete(start, old.clone(), false);
            }
        }

        if start < end {
            self.rope.remove(start..end);
        }
        if !new.is_empty() {
            self.rope.insert(start, new);
        }
        let new_end = start + new.len();

        for m in self.markers.values_mut() {
            m.pos = adjust_marker(*m, start, end, new_end);
        }

        self.tick += 1;
        let new_end_point = self.point_at(new_end);
        self.push_change(Edit {
            start,
            old_end: end,
            new_end,
            start_point,
            old_end_point,
            new_end_point,
            tick: self.tick,
        });
        Ok(self.tick)
    }

    pub fn insert(&mut self, pos: usize, s: &str) -> Result<u64, TextError> {
        self.replace(pos..pos, s)
    }

    pub fn delete(&mut self, range: Range<usize>) -> Result<u64, TextError> {
        self.replace(range, "")
    }

    /// Inserts at `pos`, moving every marker at `pos` after the inserted
    /// text (`insert-before-markers`).
    pub fn insert_before_markers(&mut self, pos: usize, s: &str) -> Result<u64, TextError> {
        let at: Vec<MarkerId> = self
            .markers
            .iter()
            .filter(|(_, m)| m.pos == pos)
            .map(|(id, _)| id)
            .collect();
        let tick = self.replace(pos..pos, s)?;
        for id in at {
            self.markers[id].pos = pos + s.len();
        }
        Ok(tick)
    }

    /// Inserts at point and leaves point after the inserted text, as
    /// Emacs's `insert` does.
    pub fn insert_at_point(&mut self, s: &str) -> Result<u64, TextError> {
        let pt = self.point();
        let tick = self.replace(pt..pt, s)?;
        self.set_point(pt + s.len());
        Ok(tick)
    }

    fn push_change(&mut self, edit: Edit) {
        if self.changes.len() == CHANGE_LOG_LIMIT {
            self.changes.pop_front();
        }
        self.changes.push_back(edit);
    }

    /// Edits made after `tick`, oldest first, or `None` if the log no
    /// longer reaches back that far.
    pub fn changes_since(&self, tick: u64) -> Option<impl Iterator<Item = &Edit>> {
        if tick >= self.tick {
            return Some(self.changes.range(self.changes.len()..));
        }
        let first = self.changes.front()?;
        if first.tick > tick + 1 {
            return None;
        }
        let skip = self.changes.partition_point(|e| e.tick <= tick);
        Some(self.changes.range(skip..))
    }

    // ----------------------------------------------------------------
    // Point and markers.

    pub fn point(&self) -> usize {
        self.markers[self.point].pos
    }

    pub fn point_marker(&self) -> MarkerId {
        self.point
    }

    /// Moves point, clamped to the text.
    #[track_caller]
    pub fn set_point(&mut self, pos: usize) {
        let pos = pos.min(self.len());
        self.assert_pos(pos);
        self.markers[self.point].pos = pos;
    }

    #[track_caller]
    pub fn add_marker(&mut self, pos: usize, insertion: Insertion) -> MarkerId {
        self.assert_pos(pos);
        self.markers.insert(Marker {
            pos,
            insertion,
            undone: true,
        })
    }

    /// A marker for an end of an overlay, which undoing a deletion leaves
    /// where the deletion put it.
    #[track_caller]
    pub fn add_overlay_marker(&mut self, pos: usize, insertion: Insertion) -> MarkerId {
        self.assert_pos(pos);
        self.markers.insert(Marker {
            pos,
            insertion,
            undone: false,
        })
    }

    /// The marker's position, or `None` if it was removed.
    pub fn marker(&self, id: MarkerId) -> Option<usize> {
        self.markers.get(id).map(|m| m.pos)
    }

    #[track_caller]
    pub fn marker_pos(&self, id: MarkerId) -> usize {
        match self.markers.get(id) {
            Some(m) => m.pos,
            None => panic!("gmacs-text: marker {id:?} was removed"),
        }
    }

    #[track_caller]
    pub fn set_marker(&mut self, id: MarkerId, pos: usize) {
        let pos = pos.min(self.len());
        self.assert_pos(pos);
        match self.markers.get_mut(id) {
            Some(m) => m.pos = pos,
            None => panic!("gmacs-text: marker {id:?} was removed"),
        }
    }

    pub fn set_marker_insertion(&mut self, id: MarkerId, insertion: Insertion) {
        if let Some(m) = self.markers.get_mut(id) {
            m.insertion = insertion;
        }
    }

    pub fn remove_marker(&mut self, id: MarkerId) {
        if id != self.point {
            self.markers.remove(id);
        }
    }

    /// Number of live markers, including point. Used to detect leaks.
    pub fn marker_count(&self) -> usize {
        self.markers.len()
    }

    pub(crate) fn markers(&self) -> &SlotMap<MarkerId, Marker> {
        &self.markers
    }

    // ----------------------------------------------------------------
    // Reading.

    #[track_caller]
    pub fn slice(&self, range: Range<usize>) -> RopeSlice<'_> {
        self.assert_pos(range.start);
        self.assert_pos(range.end);
        self.rope.slice(range)
    }

    #[track_caller]
    pub fn slice_string(&self, range: Range<usize>) -> String {
        self.slice(range).to_string()
    }

    pub fn to_string_lossless(&self) -> String {
        self.rope.to_string()
    }

    /// The character starting at `pos`, or `None` at the end.
    #[track_caller]
    pub fn char_at(&self, pos: usize) -> Option<char> {
        self.assert_pos(pos);
        if pos == self.len() {
            None
        } else {
            Some(self.rope.char(pos))
        }
    }

    /// The character ending at `pos`, or `None` at the start.
    #[track_caller]
    pub fn char_before(&self, pos: usize) -> Option<char> {
        self.assert_pos(pos);
        if pos == 0 {
            None
        } else {
            Some(self.rope.char(self.prev_char_pos(pos)))
        }
    }

    /// The byte at `pos`, or `None` at the end.
    pub fn byte_at(&self, pos: usize) -> Option<u8> {
        self.rope.get_byte(pos)
    }

    /// The position after the character at `pos` (clamped at the end).
    #[track_caller]
    pub fn next_char_pos(&self, pos: usize) -> usize {
        self.assert_pos(pos);
        match self.char_at(pos) {
            Some(c) => pos + c.len_utf8(),
            None => pos,
        }
    }

    /// The position of the character before `pos` (clamped at the start).
    #[track_caller]
    pub fn prev_char_pos(&self, pos: usize) -> usize {
        self.assert_pos(pos);
        if pos == 0 {
            return 0;
        }
        self.rope.floor_char_boundary(pos - 1)
    }

    /// Characters from `pos` forward, with their positions.
    #[track_caller]
    pub fn chars_from(&self, pos: usize) -> impl Iterator<Item = (usize, char)> + '_ {
        self.assert_pos(pos);
        self.rope.chars_at(pos).scan(pos, |at, c| {
            let p = *at;
            *at += c.len_utf8();
            Some((p, c))
        })
    }

    /// Characters before `pos`, going backward, with their positions.
    #[track_caller]
    pub fn chars_before(&self, pos: usize) -> impl Iterator<Item = (usize, char)> + '_ {
        self.assert_pos(pos);
        self.rope.chars_at(pos).reversed().scan(pos, |at, c| {
            *at -= c.len_utf8();
            Some((*at, c))
        })
    }

    // ----------------------------------------------------------------
    // Lines. Lines end at LF only (design §8.1).

    /// Number of lines. A text ending in a newline has an empty last line.
    pub fn line_count(&self) -> usize {
        self.rope.len_lines(LineType::LF)
    }

    /// 0-based line number containing `pos`.
    #[track_caller]
    pub fn line_of(&self, pos: usize) -> usize {
        self.assert_pos(pos);
        self.rope.byte_to_line_idx(pos, LineType::LF)
    }

    /// Start of line `line`, clamped to the end of the text.
    pub fn line_start(&self, line: usize) -> usize {
        if line >= self.line_count() {
            return self.len();
        }
        self.rope.line_to_byte_idx(line, LineType::LF)
    }

    /// End of line `line`, before its newline.
    pub fn line_end(&self, line: usize) -> usize {
        if line + 1 >= self.line_count() {
            return self.len();
        }
        self.rope.line_to_byte_idx(line + 1, LineType::LF) - 1
    }

    /// Beginning of the line containing `pos`.
    #[track_caller]
    pub fn bol(&self, pos: usize) -> usize {
        self.line_start(self.line_of(pos))
    }

    /// End of the line containing `pos`, before its newline.
    #[track_caller]
    pub fn eol(&self, pos: usize) -> usize {
        self.line_end(self.line_of(pos))
    }

    /// The tree-sitter point of `pos`.
    #[track_caller]
    pub fn point_at(&self, pos: usize) -> Point {
        let row = self.line_of(pos);
        Point {
            row,
            column: pos - self.line_start(row),
        }
    }

    // ----------------------------------------------------------------
    // Characters and graphemes.

    /// Number of characters before `pos`. Emacs's 1-based position of
    /// `pos` is this plus one.
    #[track_caller]
    pub fn char_index(&self, pos: usize) -> usize {
        self.assert_pos(pos);
        self.rope.byte_to_char_idx(pos)
    }

    /// The position of character number `idx`, clamped to the end.
    pub fn pos_of_char_index(&self, idx: usize) -> usize {
        let n = self.rope.len_chars();
        self.rope.char_to_byte_idx(idx.min(n))
    }

    pub fn char_count(&self) -> usize {
        self.rope.len_chars()
    }

    /// The next grapheme cluster boundary after `pos`.
    #[track_caller]
    pub fn next_grapheme(&self, pos: usize) -> usize {
        self.assert_pos(pos);
        let len = self.len();
        if pos >= len {
            return len;
        }
        let mut cursor = GraphemeCursor::new(pos, len, true);
        let (mut chunk, mut chunk_start) = self.rope.chunk(pos);
        loop {
            match cursor.next_boundary(chunk, chunk_start) {
                Ok(Some(b)) => return b,
                Ok(None) => return len,
                Err(GraphemeIncomplete::NextChunk) => {
                    let next = chunk_start + chunk.len();
                    (chunk, chunk_start) = self.rope.chunk(next);
                }
                Err(GraphemeIncomplete::PreContext(n)) => {
                    let (c, s) = self.rope.chunk(n - 1);
                    cursor.provide_context(c, s);
                }
                Err(_) => return self.next_char_pos(pos),
            }
        }
    }

    /// The grapheme cluster boundary before `pos`.
    #[track_caller]
    pub fn prev_grapheme(&self, pos: usize) -> usize {
        self.assert_pos(pos);
        if pos == 0 {
            return 0;
        }
        let len = self.len();
        let mut cursor = GraphemeCursor::new(pos, len, true);
        let (mut chunk, mut chunk_start) = self.rope.chunk(pos - 1);
        loop {
            match cursor.prev_boundary(chunk, chunk_start) {
                Ok(Some(b)) => return b,
                Ok(None) => return 0,
                Err(GraphemeIncomplete::PrevChunk) => {
                    (chunk, chunk_start) = self.rope.chunk(chunk_start - 1);
                }
                Err(GraphemeIncomplete::PreContext(n)) => {
                    let (c, s) = self.rope.chunk(n - 1);
                    cursor.provide_context(c, s);
                }
                Err(_) => return self.prev_char_pos(pos),
            }
        }
    }

    /// The tick of the last save, for auto-save bookkeeping.
    pub fn saved_tick(&self) -> u64 {
        self.saved_tick
    }

    pub(crate) fn force_unmodified(&mut self) {
        self.saved_tick = self.tick;
    }
}

/// Where a marker goes when `start..end` is replaced by text ending at
/// `new_end` (Emacs's `adjust_markers_for_replace` and
/// `adjust_markers_for_insert`).
fn adjust_marker(m: Marker, start: usize, end: usize, new_end: usize) -> usize {
    let pos = m.pos;
    if start == end {
        // Pure insertion.
        if pos > start || (pos == start && m.insertion == Insertion::Advance) {
            pos + (new_end - start)
        } else {
            pos
        }
    } else if pos >= end {
        pos - end + new_end
    } else if pos > start {
        start
    } else {
        pos
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_and_markers() {
        let mut t = Text::from_str("hello world");
        let a = t.add_marker(6, Insertion::StayBefore);
        let b = t.add_marker(6, Insertion::Advance);
        let c = t.add_marker(8, Insertion::StayBefore);
        let d = t.add_marker(11, Insertion::StayBefore);
        t.insert(6, "big ").unwrap();
        assert_eq!(t.to_string_lossless(), "hello big world");
        assert_eq!(t.marker(a), Some(6));
        assert_eq!(t.marker(b), Some(10));
        assert_eq!(t.marker(c), Some(12));
        t.delete(4..12).unwrap();
        assert_eq!(t.to_string_lossless(), "hellrld");
        assert_eq!(t.marker(a), Some(4));
        assert_eq!(t.marker(c), Some(4));
        assert_eq!(t.marker(d), Some(7));
        t.replace(0..4, "HE").unwrap();
        assert_eq!(t.marker(a), Some(2));
        assert_eq!(t.marker(d), Some(5));
    }

    #[test]
    fn rejects_bad_positions() {
        let mut t = Text::from_str("é");
        assert_eq!(t.insert(1, "x"), Err(TextError::NotCharBoundary(1)));
        assert_eq!(
            t.insert(3, "x"),
            Err(TextError::OutOfBounds { pos: 3, len: 2 })
        );
        t.set_read_only(true);
        assert_eq!(t.insert(0, "x"), Err(TextError::ReadOnly));
        assert_eq!(t.to_string_lossless(), "é");
    }

    #[test]
    fn lines() {
        let t = Text::from_str("ab\n\x0cc\r\nd");
        assert_eq!(t.line_count(), 3);
        assert_eq!(t.line_start(1), 3);
        assert_eq!(t.line_end(1), 6);
        assert_eq!(t.line_end(2), 8);
        assert_eq!(t.bol(5), 3);
        assert_eq!(t.eol(0), 2);
        assert_eq!(t.point_at(7), Point { row: 2, column: 0 });
        assert_eq!(t.point_at(8), Point { row: 2, column: 1 });
        let e = Text::from_str("x\n");
        assert_eq!(e.line_count(), 2);
        assert_eq!(e.line_start(1), 2);
        assert_eq!(e.line_end(1), 2);
    }

    #[test]
    fn graphemes_and_chars() {
        let t = Text::from_str("ae\u{301}🇨🇦x");
        assert_eq!(t.next_grapheme(0), 1);
        assert_eq!(t.next_grapheme(1), 4);
        assert_eq!(t.next_grapheme(4), 12);
        assert_eq!(t.prev_grapheme(12), 4);
        assert_eq!(t.prev_grapheme(4), 1);
        assert_eq!(t.char_index(4), 3);
        assert_eq!(t.pos_of_char_index(3), 4);
        assert_eq!(t.char_before(4), Some('\u{301}'));
        let back: String = t.chars_before(4).map(|(_, c)| c).collect();
        assert_eq!(back, "\u{301}ea");
    }

    #[test]
    fn change_log() {
        let mut t = Text::from_str("abc");
        let t0 = t.tick();
        t.insert(1, "x\ny").unwrap();
        t.delete(0..1).unwrap();
        let edits: Vec<Edit> = t.changes_since(t0).unwrap().copied().collect();
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[0].new_end_point, Point { row: 1, column: 1 });
        assert_eq!(edits[1].old_end, 1);
        assert_eq!(t.changes_since(t.tick()).unwrap().count(), 0);
    }
}
