//! Emacs's linear undo list (design §8.4).
//!
//! Entries are recorded by [`Text::replace`] exactly as Emacs's `undo.c`
//! records them, and undone the way `primitive-undo` undoes them. Because
//! applying an entry is itself a recorded change, undoing an undo is redo.
//! The list is stored oldest first; a "list" in Emacs's sense (a tail of
//! `buffer-undo-list`) is identified by its length, counted from the first
//! entry ever recorded so that trimming old entries doesn't renumber it.

use std::collections::{HashMap, VecDeque};
use std::fmt;

use crate::text::{Insertion, MarkerId, Text};

/// One undo entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoEntry {
    /// Separates undo groups.
    Boundary,
    /// Text was inserted at `start..end`; undone by deleting it.
    Insert { start: usize, end: usize },
    /// `text` was deleted at `at`; undone by inserting it. `point_at_end`
    /// says whether point was at the end of the deleted text, so undoing
    /// puts it back there (Emacs's negative position).
    Delete {
        text: String,
        at: usize,
        point_at_end: bool,
    },
    /// Point before the group's first change.
    PointBefore(usize),
    /// The text was unmodified before this change. Undoing it clears the
    /// modified flag if no save happened since.
    FirstChange { save_generation: u64 },
    /// A marker inside deleted text was moved by `adjustment`; recorded
    /// just before the matching `Delete` so undo can put it back.
    MarkerAdjust { marker: MarkerId, adjustment: isize },
}

impl UndoEntry {
    /// Approximate size in bytes, as Emacs's `truncate_undo_list` counts.
    fn size(&self) -> usize {
        match self {
            UndoEntry::Boundary | UndoEntry::PointBefore(_) => 16,
            UndoEntry::Delete { text, .. } => 32 + 31 + text.len(),
            _ => 32,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    /// The tail of the list of this length remains to be undone.
    At(u64),
    /// Undid all the way to the end (Emacs's `t`).
    Exhausted,
}

/// What a redo record maps to in Emacs's `undo-equiv-table`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Equiv {
    At(u64),
    Exhausted,
    /// Emacs's `empty` placeholder.
    Empty,
}

/// Errors from the undo commands, worded as Emacs words them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoError {
    NoFurtherUndo,
    NoUndoInformation,
    NoUndoneChanges,
    OutsideVisible,
    ReadOnly,
}

impl fmt::Display for UndoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            UndoError::NoFurtherUndo => "No further undo information",
            UndoError::NoUndoInformation => "No undo information in this buffer",
            UndoError::NoUndoneChanges => "No undone changes to redo",
            UndoError::OutsideVisible => {
                "Changes to be undone are outside visible portion of buffer"
            }
            UndoError::ReadOnly => "Buffer is read-only",
        })
    }
}

impl std::error::Error for UndoError {}

/// The result of an `undo` command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UndoOutcome {
    /// True if this undo undid an undo, so Emacs says "Redo".
    pub redo: bool,
}

/// An `undo` failure, plus whether the command still counts as `undo` for
/// the next command's chaining (Emacs sets `this-command` to `undo` only
/// once `undo-start` has succeeded).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoFailure {
    pub error: UndoError,
    pub chained: bool,
}

/// Default `undo-limit`.
pub const UNDO_LIMIT: usize = 160_000;
/// Default `undo-strong-limit`.
pub const UNDO_STRONG_LIMIT: usize = 240_000;

#[derive(Debug)]
pub(crate) struct Undo {
    enabled: bool,
    entries: VecDeque<UndoEntry>,
    /// Absolute index of `entries[0]`.
    base: u64,
    pending: Pending,
    equiv: HashMap<u64, Equiv>,
    /// Emacs's `point_before_last_command_or_undo`, when this text was the
    /// current buffer for the last command.
    point_before_command: Option<usize>,
    /// Size of `entries` as [`UndoEntry::size`] counts it. Removals don't
    /// update it, so it may overestimate until the next truncation.
    size_estimate: usize,
}

impl Default for Undo {
    fn default() -> Undo {
        Undo {
            enabled: true,
            entries: VecDeque::new(),
            base: 0,
            pending: Pending::At(0),
            equiv: HashMap::new(),
            point_before_command: None,
            size_estimate: 0,
        }
    }
}

impl Undo {
    pub(crate) fn clear(&mut self) {
        let enabled = self.enabled;
        *self = Undo::default();
        self.enabled = enabled;
    }

    fn len(&self) -> u64 {
        self.base + self.entries.len() as u64
    }

    fn head(&self) -> Option<&UndoEntry> {
        self.entries.back()
    }

    fn get(&self, abs: u64) -> Option<&UndoEntry> {
        abs.checked_sub(self.base)
            .and_then(|i| self.entries.get(i as usize))
    }

    fn push(&mut self, e: UndoEntry) {
        self.size_estimate += e.size();
        self.entries.push_back(e);
    }

    /// Length of the list after skipping boundaries at its head.
    fn len_without_head_boundaries(&self, mut len: u64) -> u64 {
        while len > self.base && self.get(len - 1) == Some(&UndoEntry::Boundary) {
            len -= 1;
        }
        len
    }

    /// Emacs's `undo--last-change-was-undo-p`.
    fn last_change_was_undo(&self, len: u64) -> Option<Equiv> {
        let len = self.len_without_head_boundaries(len);
        if len <= self.base {
            return None;
        }
        self.equiv.get(&len).copied()
    }

    /// Drops entries past `len` (Emacs setting `buffer-undo-list` to a
    /// tail of itself) and forgets redo records that no longer exist.
    fn truncate(&mut self, len: u64) {
        let keep = len.saturating_sub(self.base) as usize;
        self.entries.truncate(keep);
        self.equiv.retain(|&k, _| k <= len);
    }
}

impl Text {
    // ----------------------------------------------------------------
    // Recording (Emacs's undo.c).

    fn record_point(&mut self, beg: usize) {
        let at_boundary = matches!(self.undo.head(), None | Some(UndoEntry::Boundary));
        if !self.is_modified() {
            self.record_first_change();
        }
        if at_boundary
            && let Some(p) = self.undo.point_before_command
            && p != beg
        {
            self.undo.push(UndoEntry::PointBefore(p));
        }
    }

    fn record_first_change(&mut self) {
        let save_generation = self.save_generation();
        self.undo.push(UndoEntry::FirstChange { save_generation });
    }

    pub(crate) fn record_insert(&mut self, beg: usize, len: usize) {
        if !self.undo.enabled {
            return;
        }
        self.record_point(beg);
        // Extend a directly preceding, adjacent insertion.
        if let Some(UndoEntry::Insert { end, .. }) = self.undo.entries.back_mut()
            && *end == beg
        {
            *end = beg + len;
            return;
        }
        self.undo.push(UndoEntry::Insert {
            start: beg,
            end: beg + len,
        });
    }

    pub(crate) fn record_delete(&mut self, beg: usize, text: String, record_markers: bool) {
        if !self.undo.enabled {
            return;
        }
        self.record_point(beg);
        let end = beg + text.len();
        let point_at_end = self.point() == end;
        if record_markers {
            let point = self.point_marker();
            let adjustments: Vec<UndoEntry> = self
                .markers()
                .iter()
                .filter(|&(id, m)| id != point && m.undone && beg <= m.pos && m.pos <= end)
                .filter_map(|(id, m)| {
                    let target = if m.insertion == Insertion::Advance {
                        end
                    } else {
                        beg
                    };
                    let adjustment = target as isize - m.pos as isize;
                    (adjustment != 0).then_some(UndoEntry::MarkerAdjust {
                        marker: id,
                        adjustment,
                    })
                })
                .collect();
            for a in adjustments {
                self.undo.push(a);
            }
        }
        self.undo.push(UndoEntry::Delete {
            text,
            at: beg,
            point_at_end,
        });
    }

    // ----------------------------------------------------------------
    // Boundaries and amalgamation (driven by the command loop).

    /// Turns undo recording on or off (`buffer-disable-undo`). Turning it
    /// off discards the history.
    pub fn set_undo_enabled(&mut self, enabled: bool) {
        self.undo.clear();
        self.undo.enabled = enabled;
    }

    pub fn undo_enabled(&self) -> bool {
        self.undo.enabled
    }

    /// Whether the newest entry is a change, so a boundary is needed
    /// (`undo-auto--needs-boundary-p`).
    pub fn undo_needs_boundary(&self) -> bool {
        matches!(self.undo.head(), Some(e) if *e != UndoEntry::Boundary)
    }

    /// Adds a boundary unless the list already ends with one
    /// (`undo-boundary`).
    pub fn undo_boundary(&mut self) {
        if self.undo.enabled && self.undo_needs_boundary() {
            self.undo.push(UndoEntry::Boundary);
        }
    }

    /// Removes a boundary at the head of the list, merging the next change
    /// into the previous group (`undo-auto-amalgamate`).
    pub fn undo_remove_head_boundary(&mut self) {
        if self.undo.head() == Some(&UndoEntry::Boundary) {
            self.undo.entries.pop_back();
        }
    }

    /// Records point before a command runs in this text, or forgets it when
    /// another buffer is current (`point_before_last_command_or_undo` and
    /// `buffer_before_last_command_or_undo`).
    pub fn set_point_before_command(&mut self, point: Option<usize>) {
        self.undo.point_before_command = point;
    }

    /// Trims the oldest groups past `undo-limit` and `undo-strong-limit`,
    /// always keeping the newest group (Emacs's `truncate_undo_list`).
    pub fn truncate_undo(&mut self, limit: usize, strong_limit: usize) {
        // Emacs truncates only at garbage collection, so the list may grow
        // somewhat past the limit between truncations. Do the same, so
        // that a long history isn't rescanned after every command.
        if self.undo.size_estimate <= limit + limit / 8 {
            return;
        }
        self.undo.size_estimate = self.undo.entries.iter().map(UndoEntry::size).sum();
        let entries = &self.undo.entries;
        let mut size = 0;
        let mut i = entries.len();
        // Skip a head boundary, then the newest group, which is always kept.
        if i > 0 && entries[i - 1] == UndoEntry::Boundary {
            size += 16;
            i -= 1;
        }
        while i > 0 && entries[i - 1] != UndoEntry::Boundary {
            size += entries[i - 1].size();
            i -= 1;
        }
        if i == 0 {
            return;
        }
        // `cut` is the boundary that becomes the end of the list: it and
        // everything older are dropped.
        let mut cut = i - 1;
        let mut over = false;
        while i > 0 {
            let e = &entries[i - 1];
            if *e == UndoEntry::Boundary {
                if size > strong_limit {
                    over = true;
                    break;
                }
                cut = i - 1;
                if size > limit {
                    over = true;
                    break;
                }
            }
            size += e.size();
            i -= 1;
        }
        if !over {
            return;
        }
        let drop = cut + 1;
        let dropped: usize = self.undo.entries.drain(..drop).map(|e| e.size()).sum();
        self.undo.size_estimate -= dropped;
        self.undo.base += drop as u64;
        let base = self.undo.base;
        self.undo.equiv.retain(|&k, _| k > base);
    }

    /// The undo entries, oldest first (for tests and debugging).
    pub fn undo_entries(&self) -> impl Iterator<Item = &UndoEntry> {
        self.undo.entries.iter()
    }

    // ----------------------------------------------------------------
    // Undoing.

    /// Emacs's `primitive-undo`: undoes `n` groups from the list of length
    /// `len`, returning the length of what remains.
    fn primitive_undo(&mut self, n: usize, mut len: u64) -> Result<u64, UndoError> {
        for _ in 0..n {
            while len > self.undo.base {
                let entry = self
                    .undo
                    .get(len - 1)
                    .cloned()
                    .expect("undo entry in range");
                len -= 1;
                match entry {
                    UndoEntry::Boundary => break,
                    UndoEntry::PointBefore(p) => self.set_point(p.min(self.len())),
                    UndoEntry::FirstChange { save_generation } => {
                        if save_generation == self.save_generation() {
                            self.force_unmodified();
                        }
                    }
                    UndoEntry::Insert { start, end } => {
                        if end > self.len()
                            || start > end
                            || !self.is_valid_pos(start)
                            || !self.is_valid_pos(end)
                        {
                            return Err(UndoError::OutsideVisible);
                        }
                        self.set_point(start);
                        self.delete(start..end).map_err(|_| UndoError::ReadOnly)?;
                    }
                    UndoEntry::Delete {
                        text,
                        at,
                        point_at_end,
                    } => {
                        if !self.is_valid_pos(at) {
                            return Err(UndoError::OutsideVisible);
                        }
                        let mut valid = Vec::new();
                        while len > self.undo.base
                            && let Some(UndoEntry::MarkerAdjust { marker, adjustment }) =
                                self.undo.get(len - 1).cloned()
                        {
                            len -= 1;
                            if self.marker(marker) == Some(at) {
                                valid.push((marker, adjustment));
                            }
                        }
                        self.insert(at, &text).map_err(|_| UndoError::ReadOnly)?;
                        self.set_point(if point_at_end { at + text.len() } else { at });
                        for (marker, adjustment) in valid {
                            if let Some(pos) = self.marker(marker) {
                                let target = (pos as isize - adjustment)
                                    .clamp(0, self.len() as isize)
                                    as usize;
                                if self.is_valid_pos(target) {
                                    self.set_marker(marker, target);
                                }
                            }
                        }
                    }
                    UndoEntry::MarkerAdjust { marker, adjustment } => {
                        if let Some(pos) = self.marker(marker) {
                            let target =
                                (pos as isize - adjustment).clamp(0, self.len() as isize) as usize;
                            if self.is_valid_pos(target) {
                                self.set_marker(marker, target);
                            }
                        }
                    }
                }
            }
        }
        Ok(len)
    }

    /// Emacs's `undo-more`.
    fn undo_more(&mut self, n: usize) -> Result<(), UndoError> {
        let Pending::At(len) = self.undo.pending else {
            return Err(UndoError::NoFurtherUndo);
        };
        let rest = self.primitive_undo(n, len);
        // Like Emacs, a failure part-way leaves the list where it stopped.
        let rest = rest?;
        self.undo.pending = if rest <= self.undo.base {
            Pending::Exhausted
        } else {
            Pending::At(rest)
        };
        Ok(())
    }

    /// The `undo` command (`C-/`, `C-_`, `C-x u`). `continuing` is true if
    /// the previous command was `undo`. Undoes `n` more groups.
    pub fn undo(&mut self, continuing: bool, n: usize) -> Result<UndoOutcome, UndoFailure> {
        let fail = |error, chained| UndoFailure { error, chained };
        if self.is_read_only() {
            return Err(fail(UndoError::ReadOnly, false));
        }
        let continuing = continuing
            && (self.undo.pending == Pending::Exhausted
                || self.undo.last_change_was_undo(self.undo.len()).is_some());
        if !continuing {
            if !self.undo.enabled {
                return Err(fail(UndoError::NoUndoInformation, false));
            }
            self.undo.pending = Pending::At(self.undo.len());
            // Get rid of the initial boundary.
            self.undo_more(1).map_err(|e| fail(e, false))?;
        }
        let redo = match self.undo.pending {
            Pending::At(p) => self.undo.equiv.contains_key(&p),
            Pending::Exhausted => false,
        };
        self.undo_more(n).map_err(|e| fail(e, true))?;

        // Don't give the undo's own changes a point record: undoing them
        // should move point to where the change is.
        self.strip_point_records_in_head_group();

        let key = self.undo.len_without_head_boundaries(self.undo.len());
        let value = if Pending::At(key) == self.undo.pending {
            self.undo.equiv.get(&key).copied().unwrap_or(Equiv::Empty)
        } else {
            match self.undo.pending {
                Pending::At(p) => Equiv::At(p),
                Pending::Exhausted => Equiv::Exhausted,
            }
        };
        if key > self.undo.base {
            self.undo.equiv.insert(key, value);
        }
        Ok(UndoOutcome { redo })
    }

    fn strip_point_records_in_head_group(&mut self) {
        let entries = &mut self.undo.entries;
        let mut i = entries.len();
        let mut target = None;
        while i > 0 && entries[i - 1] != UndoEntry::Boundary {
            if let UndoEntry::PointBefore(p) = entries[i - 1] {
                match target {
                    None => {
                        target = Some(p);
                        entries.remove(i - 1);
                    }
                    Some(t) if t == p => {
                        entries.remove(i - 1);
                    }
                    Some(_) => {}
                }
            }
            i -= 1;
        }
    }

    /// The `undo-redo` command (`C-?`, `C-M-_`): undoes the last `n` undos.
    pub fn undo_redo(&mut self, n: usize) -> Result<(), UndoError> {
        if self.is_read_only() {
            return Err(UndoError::ReadOnly);
        }
        if self.undo.last_change_was_undo(self.undo.len()).is_none() {
            return Err(UndoError::NoUndoneChanges);
        }
        let ul = self.undo.len_without_head_boundaries(self.undo.len());
        let new_ul = self.primitive_undo(n.max(1), ul)?;
        let new_pending = match self.undo.last_change_was_undo(new_ul) {
            Some(Equiv::At(p)) => Pending::At(p),
            Some(Equiv::Exhausted | Equiv::Empty) => Pending::Exhausted,
            None => Pending::At(self.undo.base),
        };
        self.undo.truncate(new_ul);
        self.undo.pending = new_pending;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simulates the command loop around one command.
    fn command(t: &mut Text, f: impl FnOnce(&mut Text)) {
        t.undo_boundary();
        t.set_point_before_command(Some(t.point()));
        f(t);
    }

    fn s(t: &Text) -> String {
        t.to_string_lossless()
    }

    #[test]
    fn undo_and_redo_chain() {
        let mut t = Text::from_str("");
        command(&mut t, |t| {
            t.insert_at_point("a").unwrap();
        });
        command(&mut t, |t| {
            t.insert_at_point("b").unwrap();
        });
        assert_eq!(s(&t), "ab");
        command(&mut t, |t| {
            assert_eq!(t.undo(false, 1), Ok(UndoOutcome { redo: false }));
        });
        assert_eq!(s(&t), "a");
        command(&mut t, |t| {
            t.undo(true, 1).unwrap();
        });
        assert_eq!(s(&t), "");
        assert!(!t.is_modified());
        command(&mut t, |t| {
            assert_eq!(t.undo(true, 1).unwrap_err().error, UndoError::NoFurtherUndo);
        });
        // Break the chain with a motion command, then undo the undos.
        command(&mut t, |t| t.set_point(0));
        command(&mut t, |t| {
            assert_eq!(t.undo(false, 1), Ok(UndoOutcome { redo: true }));
        });
        assert_eq!(s(&t), "a");
        command(&mut t, |t| {
            t.undo(true, 1).unwrap();
        });
        assert_eq!(s(&t), "ab");
    }

    #[test]
    fn undo_redo_command() {
        let mut t = Text::from_str("");
        command(&mut t, |t| {
            t.insert_at_point("a").unwrap();
        });
        command(&mut t, |t| {
            t.insert_at_point("b").unwrap();
        });
        command(&mut t, |t| {
            t.undo(false, 1).unwrap();
        });
        command(&mut t, |t| {
            t.undo(true, 1).unwrap();
        });
        assert_eq!(s(&t), "");
        command(&mut t, |t| t.undo_redo(1).unwrap());
        assert_eq!(s(&t), "a");
        command(&mut t, |t| t.undo_redo(1).unwrap());
        assert_eq!(s(&t), "ab");
        command(&mut t, |t| {
            assert_eq!(t.undo_redo(1), Err(UndoError::NoUndoneChanges));
        });
    }

    #[test]
    fn delete_restores_point_side() {
        let mut t = Text::from_str("hello");
        t.set_point(5);
        command(&mut t, |t| {
            t.delete(3..5).unwrap();
        });
        command(&mut t, |t| t.set_point(0));
        command(&mut t, |t| {
            t.undo(false, 1).unwrap();
        });
        assert_eq!(s(&t), "hello");
        assert_eq!(t.point(), 5);
    }

    #[test]
    fn records_point_before_group() {
        let mut t = Text::from_str("abc def");
        t.set_point(7);
        command(&mut t, |t| {
            t.insert(0, "X").unwrap();
        });
        command(&mut t, |t| {
            t.undo(false, 1).unwrap();
        });
        assert_eq!(s(&t), "abc def");
        assert_eq!(t.point(), 7);
    }

    #[test]
    fn insertions_merge() {
        let mut t = Text::from_str("");
        command(&mut t, |t| {
            t.insert_at_point("a").unwrap();
            t.insert_at_point("b").unwrap();
        });
        let inserts = t
            .undo_entries()
            .filter(|e| matches!(e, UndoEntry::Insert { .. }))
            .count();
        assert_eq!(inserts, 1);
    }

    #[test]
    fn markers_restored_after_undoing_deletion() {
        let mut t = Text::from_str("abcdef");
        let m = t.add_marker(3, Insertion::StayBefore);
        command(&mut t, |t| {
            t.delete(1..5).unwrap();
        });
        assert_eq!(t.marker(m), Some(1));
        command(&mut t, |t| {
            t.undo(false, 1).unwrap();
        });
        assert_eq!(t.marker(m), Some(3));
    }

    #[test]
    fn truncation_keeps_newest_group() {
        let mut t = Text::from_str("");
        for _ in 0..100 {
            command(&mut t, |t| {
                t.insert_at_point(&"x".repeat(100)).unwrap();
                t.delete(0..50).unwrap();
            });
        }
        t.truncate_undo(1000, 1500);
        let size: usize = t.undo_entries().map(UndoEntry::size).sum();
        assert!(size < 2000, "size {size}");
        command(&mut t, |t| {
            t.undo(false, 1).unwrap();
        });
        // Undoing past the trimmed history stops quietly, like Emacs; the
        // next undo reports the end.
        command(&mut t, |t| {
            t.undo(true, 100).unwrap();
        });
        assert!(!t.to_string_lossless().is_empty());
        command(&mut t, |t| {
            assert_eq!(t.undo(true, 1).unwrap_err().error, UndoError::NoFurtherUndo);
        });
    }
}
