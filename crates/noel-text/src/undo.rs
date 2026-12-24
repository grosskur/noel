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
use std::ops::Range;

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
    /// A change that put the same text back. Undo and redo restore
    /// point and count as edits even though the text tick stays put.
    Unchanged { point: usize, inverse: usize },
    /// The text was unmodified before this change. Undoing it clears the
    /// modified flag if no save happened since.
    FirstChange { save_generation: u64 },
    /// A marker inside deleted text was moved by `adjustment`; recorded
    /// just before the matching `Delete` so undo can put it back.
    MarkerAdjust { marker: MarkerId, adjustment: isize },
    /// The preceding `count` entries make one change to `range`, in
    /// post-edit coordinates. Region undo selects the whole change,
    /// including its point record, or none of it.
    Combined { range: Range<usize>, count: usize },
}

/// The open end of a combined change tracks a fixed suffix of the text.
pub struct UndoMark {
    index: u64,
    start: usize,
    suffix: usize,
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    /// The tail of the list of this length remains to be undone.
    At(u64),
    /// Undid all the way to the end (Emacs's `t`).
    Exhausted,
    /// Selective list for `undo-in-region`, stored oldest-first.
    Selective(Vec<UndoEntry>),
    /// Undid all the way to the end of a selective region list (or after
    /// `undo-redo` restored an `Equiv::InRegion` entry).
    SelectiveExhausted,
}

/// Ordinary undo walks the history by absolute index. Region undo
/// consumes an owned list of selected entries.
enum UndoSource<'a> {
    History(u64),
    Selective(&'a mut Vec<UndoEntry>),
}

impl UndoSource<'_> {
    fn len(&self) -> u64 {
        match self {
            Self::History(len) => *len,
            Self::Selective(entries) => entries.len() as u64,
        }
    }

    fn peek<'a>(&'a self, history: &'a Undo) -> Option<&'a UndoEntry> {
        match self {
            Self::History(len) => history.get(len.checked_sub(1)?),
            Self::Selective(entries) => entries.last(),
        }
    }

    fn pop(&mut self, history: &Undo) -> Option<UndoEntry> {
        match self {
            Self::History(len) => {
                let entry = history.get(len.checked_sub(1)?)?;
                *len -= 1;
                Some(entry.clone())
            }
            Self::Selective(entries) => entries.pop(),
        }
    }
}

/// What a redo record maps to in Emacs's `undo-equiv-table`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Equiv {
    At(u64),
    Exhausted,
    /// Emacs's `empty` placeholder.
    Empty,
    /// Emacs's `undo-in-region` symbol.
    InRegion,
}

/// Errors from the undo commands, worded as Emacs words them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoError {
    NoFurtherUndo,
    NoFurtherUndoInRegion,
    NoUndoInformation,
    NoUndoneChanges,
    OutsideVisible,
    ReadOnly,
}

impl fmt::Display for UndoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            UndoError::NoFurtherUndo => "No further undo information",
            UndoError::NoFurtherUndoInRegion => "No further undo information for region",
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

/// The result of an `undo` or `undo-redo` command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UndoOutcome {
    /// True for an edit, including a change that restored identical text.
    /// A selective undo may instead restore only a saved position.
    pub edited: bool,
    /// True if this undo undid an undo, so Emacs says "Redo".
    pub redo: bool,
    /// True if this undo ran in region mode, so Emacs says
    /// "Undo in region" (or "Redo in region" for `undo-redo`).
    pub in_region: bool,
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
    /// Whether the active undo chain is in region mode (`undo-in-region`).
    in_region: bool,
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
            in_region: false,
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

    /// Follow undo groups back to the same buffer state before their
    /// corresponding edits. A selective undo has no such position. A
    /// trimmed tail can no longer supply one either.
    fn before_redos(&self, mut at: u64) -> u64 {
        while let Some(&Equiv::At(earlier)) = self.equiv.get(&at) {
            if earlier <= self.base || earlier >= at {
                break;
            }
            at = earlier;
        }
        at
    }

    /// Drops entries past `len` (Emacs setting `buffer-undo-list` to a
    /// tail of itself) and forgets redo records that no longer exist.
    fn truncate(&mut self, len: u64) {
        let keep = len.saturating_sub(self.base) as usize;
        self.entries.truncate(keep);
        self.equiv.retain(|&k, _| k <= len);
    }
}

/// One skipped edit recorded while walking backwards to build a selective
/// undo list for a region, in its original historical coordinates.
#[derive(Clone, Copy, Debug)]
enum SkippedEdit {
    Insert { pos: usize, len: usize },
    Delete { pos: usize, len: usize },
}

/// Maps a point position forward from historical coordinates through skipped
/// edits (stored newest-first in `skipped`, so applied in reverse order).
fn map_point(mut p: usize, skipped: &[SkippedEdit]) -> usize {
    for edit in skipped.iter().rev() {
        match *edit {
            SkippedEdit::Insert { pos, len } => {
                if p >= pos {
                    p += len;
                }
            }
            SkippedEdit::Delete { pos, len } => {
                if p > pos {
                    p = if p <= pos + len { pos } else { p - len };
                }
            }
        }
    }
    p
}

/// Maps a half-open insertion range `s..e` forward through skipped edits.
/// Preserves `s <= e` even when a deletion collapses the range to empty.
fn map_range(mut s: usize, mut e: usize, skipped: &[SkippedEdit]) -> (usize, usize) {
    for edit in skipped.iter().rev() {
        match *edit {
            SkippedEdit::Insert { pos, len } => {
                if s >= pos {
                    s += len;
                    e += len;
                } else if e > pos {
                    e += len;
                }
            }
            SkippedEdit::Delete { pos, len } => {
                if s > pos {
                    s = if s <= pos + len { pos } else { s - len };
                }
                if e > pos {
                    e = if e <= pos + len { pos } else { e - len };
                }
            }
        }
    }
    (s, e)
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

    /// Begin a combined change in `range` for [`Text::undo_combine_since`].
    pub fn undo_mark(&self, range: Range<usize>) -> UndoMark {
        UndoMark {
            index: self.undo.len(),
            start: range.start,
            suffix: self.len().saturating_sub(range.end),
        }
    }

    /// Makes the changes recorded since `mark` one combined change
    /// (`combine-change-calls`), if there are any.
    pub fn undo_combine_since(&mut self, mark: UndoMark) {
        let changed = !matches!(
            self.undo.head(),
            None | Some(UndoEntry::Boundary | UndoEntry::Combined { .. })
        );
        // Keep FirstChange at the group level. Otherwise selecting a
        // combined change can mark the text unmodified when a later
        // edit outside the region is still unsaved.
        let mut first = mark.index;
        if matches!(self.undo.get(first), Some(UndoEntry::FirstChange { .. })) {
            first += 1;
        }
        if self.undo.enabled && self.undo.len() > first && changed {
            let end = self.len().saturating_sub(mark.suffix).max(mark.start);
            self.undo.push(UndoEntry::Combined {
                range: mark.start..end,
                count: (self.undo.len() - first) as usize,
            });
        }
    }

    /// Records point before a command runs in this text, or forgets it when
    /// another buffer is current (`point_before_last_command_or_undo` and
    /// `buffer_before_last_command_or_undo`).
    pub fn set_point_before_command(&mut self, point: Option<usize>) {
        self.undo.point_before_command = point;
    }

    /// Save point explicitly, even when the next edit starts there.
    /// A selective undo may keep this position without the edit.
    pub fn record_undo_point(&mut self) {
        if self.undo.enabled {
            self.undo.push(UndoEntry::PointBefore(self.point()));
        }
    }

    /// Give an edit with no net change an undo step without modifying
    /// the rope, moving markers, or reporting spurious changes to LSP.
    pub fn record_unchanged(&mut self, point: usize, inverse: usize) {
        assert!(self.is_valid_pos(point) && self.is_valid_pos(inverse));
        if self.undo.enabled {
            self.undo.push(UndoEntry::Unchanged { point, inverse });
        }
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

    /// Whether a subsequent `undo` command would continue the current undo
    /// sequence rather than starting a new one.
    pub fn undo_can_continue(&self) -> bool {
        matches!(
            self.undo.pending,
            Pending::Exhausted | Pending::SelectiveExhausted
        ) || self.undo.last_change_was_undo(self.undo.len()).is_some()
    }

    /// Builds the selective undo list for `start..end` (Emacs's
    /// `undo-make-selective-list`). Returns entries oldest-first with single
    /// `Boundary` separators between groups and no leading/trailing boundary.
    fn make_selective_list(&self, start: usize, end: usize, only: bool) -> Vec<UndoEntry> {
        let lo = start;
        let mut hi = end;
        let mut skipped: Vec<SkippedEdit> = Vec::new();
        let mut skipped_any_change = false;
        let mut out: Vec<UndoEntry> = Vec::new();

        let entries = &self.undo.entries;
        let mut i = if only {
            let head = self.undo.len_without_head_boundaries(self.undo.len());
            (self.undo.before_redos(head) - self.undo.base) as usize
        } else {
            entries.len()
        };
        let mut combined = None;
        while i > 0 {
            i -= 1;
            // Even when skipped, the individual edits still contribute
            // to the coordinate mapping for older entries.
            let selected = combined.and_then(|(first, keep)| (i >= first).then_some(keep));
            match &entries[i] {
                UndoEntry::Combined { range, count } => {
                    let (start, end) = map_range(range.start, range.end, &skipped);
                    let keep = start >= lo && end <= hi;
                    combined = Some((i - count, keep));
                    if keep {
                        out.push(UndoEntry::Combined {
                            range: start..end,
                            count: *count,
                        });
                    }
                }
                UndoEntry::Boundary => {
                    if !out.is_empty() && out.last() != Some(&UndoEntry::Boundary) {
                        out.push(UndoEntry::Boundary);
                    }
                }
                UndoEntry::Insert { start: s, end: e } => {
                    let (ms, me) = map_range(*s, *e, &skipped);
                    if selected.unwrap_or(ms >= lo && me <= hi) {
                        out.push(UndoEntry::Insert { start: ms, end: me });
                        hi = hi.saturating_sub(me - ms);
                    } else {
                        skipped.push(SkippedEdit::Insert {
                            pos: *s,
                            len: *e - *s,
                        });
                        skipped_any_change = true;
                    }
                }
                UndoEntry::Delete {
                    text,
                    at,
                    point_at_end,
                } => {
                    let mat = map_point(*at, &skipped);
                    let kept = selected.unwrap_or(mat >= lo && mat <= hi);
                    if kept {
                        out.push(UndoEntry::Delete {
                            text: text.clone(),
                            at: mat,
                            point_at_end: *point_at_end,
                        });
                        hi += text.len();
                    } else {
                        skipped.push(SkippedEdit::Delete {
                            pos: *at,
                            len: text.len(),
                        });
                        skipped_any_change = true;
                    }
                    // Marker adjustments immediately precede their Delete in
                    // oldest-first order, so they appear next walking back.
                    while i > 0
                        && let UndoEntry::MarkerAdjust { marker, adjustment } = entries[i - 1]
                    {
                        i -= 1;
                        if kept {
                            out.push(UndoEntry::MarkerAdjust { marker, adjustment });
                        }
                    }
                }
                UndoEntry::PointBefore(p) => {
                    let mp = map_point(*p, &skipped);
                    if selected.unwrap_or(mp >= lo && mp <= hi) {
                        out.push(UndoEntry::PointBefore(mp));
                    }
                }
                UndoEntry::Unchanged { point, inverse } => {
                    let point = map_point(*point, &skipped);
                    let inverse = map_point(*inverse, &skipped);
                    if selected
                        .unwrap_or((lo..=hi).contains(&point) && (lo..=hi).contains(&inverse))
                    {
                        out.push(UndoEntry::Unchanged { point, inverse });
                    }
                }
                UndoEntry::FirstChange { save_generation } => {
                    if !skipped_any_change {
                        out.push(UndoEntry::FirstChange {
                            save_generation: *save_generation,
                        });
                    }
                }
                UndoEntry::MarkerAdjust { .. } => {}
            }
        }
        if out.last() == Some(&UndoEntry::Boundary) {
            out.pop();
        }
        out.reverse();
        out
    }

    fn apply_undo_entry(
        &mut self,
        entry: UndoEntry,
        marker_adjusts: &[(MarkerId, isize)],
    ) -> Result<(), UndoError> {
        match entry {
            UndoEntry::Boundary => {}
            UndoEntry::PointBefore(p) => {
                let p = p.min(self.len());
                if self.is_valid_pos(p) {
                    self.set_point(p);
                }
            }
            UndoEntry::Unchanged { point, inverse } => {
                if self.is_valid_pos(point) && self.is_valid_pos(inverse) {
                    self.record_unchanged(inverse, point);
                    self.set_point(point);
                }
            }
            UndoEntry::FirstChange { save_generation } => {
                if save_generation == self.save_generation() {
                    self.force_unmodified();
                }
            }
            UndoEntry::Insert { start, end } => {
                if start < self.point_min()
                    || end > self.point_max()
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
                if at != self.clip(at) || !self.is_valid_pos(at) {
                    return Err(UndoError::OutsideVisible);
                }
                let valid: Vec<(MarkerId, isize)> = marker_adjusts
                    .iter()
                    .copied()
                    .filter(|&(marker, _)| self.marker(marker) == Some(at))
                    .collect();
                self.insert(at, &text).map_err(|_| UndoError::ReadOnly)?;
                self.set_point(if point_at_end { at + text.len() } else { at });
                for (marker, adjustment) in valid {
                    if let Some(pos) = self.marker(marker) {
                        let target =
                            (pos as isize - adjustment).clamp(0, self.len() as isize) as usize;
                        if self.is_valid_pos(target) {
                            self.set_marker(marker, target);
                        }
                    }
                }
            }
            UndoEntry::MarkerAdjust { marker, adjustment } => {
                if let Some(pos) = self.marker(marker) {
                    let target = (pos as isize - adjustment).clamp(0, self.len() as isize) as usize;
                    if self.is_valid_pos(target) {
                        self.set_marker(marker, target);
                    }
                }
            }
            UndoEntry::Combined { .. } => unreachable!("handled by the undo group"),
        }
        Ok(())
    }

    /// Apply up to `n` groups and return the length remaining.
    fn primitive_undo(&mut self, n: usize, mut source: UndoSource<'_>) -> Result<u64, UndoError> {
        for _ in 0..n {
            let mut combined = None;
            while let Some(entry) = source.pop(&self.undo) {
                if entry == UndoEntry::Boundary {
                    break;
                }
                // Reversing a combined change makes one combined
                // change too, even when it came from a region undo.
                if let UndoEntry::Combined { range, count } = entry {
                    combined = Some((source.len() - count as u64, self.undo_mark(range)));
                    continue;
                }
                let mut adjusts = Vec::new();
                if matches!(entry, UndoEntry::Delete { .. }) {
                    while let Some(UndoEntry::MarkerAdjust { marker, adjustment }) =
                        source.peek(&self.undo)
                    {
                        adjusts.push((*marker, *adjustment));
                        source.pop(&self.undo);
                    }
                }
                self.apply_undo_entry(entry, &adjusts)?;
                if let Some((first, mark)) = combined.take() {
                    if source.len() == first {
                        self.undo_combine_since(mark);
                    } else {
                        combined = Some((first, mark));
                    }
                }
            }
        }
        Ok(source.len())
    }

    /// Emacs's `undo-more`.
    fn undo_more(&mut self, n: usize) -> Result<(), UndoError> {
        let exhausted_err = if self.undo.in_region {
            UndoError::NoFurtherUndoInRegion
        } else {
            UndoError::NoFurtherUndo
        };
        match std::mem::replace(&mut self.undo.pending, Pending::Exhausted) {
            Pending::At(len) => {
                let rest = self.primitive_undo(n, UndoSource::History(len));
                // Like Emacs, a failure part-way leaves the list where it stopped.
                let rest = match rest {
                    Ok(r) => r,
                    Err(e) => {
                        self.undo.pending = Pending::At(len);
                        return Err(e);
                    }
                };
                self.undo.pending = if rest <= self.undo.base {
                    Pending::Exhausted
                } else {
                    Pending::At(rest)
                };
                Ok(())
            }
            Pending::Selective(mut list) => {
                let res = self
                    .primitive_undo(n, UndoSource::Selective(&mut list))
                    .map(|_| ());
                self.undo.pending = if list.is_empty() {
                    Pending::SelectiveExhausted
                } else {
                    Pending::Selective(list)
                };
                res
            }
            Pending::Exhausted => {
                self.undo.pending = Pending::Exhausted;
                Err(exhausted_err)
            }
            Pending::SelectiveExhausted => {
                self.undo.pending = Pending::SelectiveExhausted;
                Err(UndoError::NoFurtherUndoInRegion)
            }
        }
    }

    /// The `undo` command (`C-/`, `C-_`, `C-x u`). `continuing` is true if
    /// the previous command was `undo`. Undoes `n` more groups. When
    /// `region` is `Some` and a new sequence starts, undoes in that region
    /// (Emacs's `undo-in-region`).
    pub fn undo(
        &mut self,
        continuing: bool,
        n: usize,
        region: Option<Range<usize>>,
    ) -> Result<UndoOutcome, UndoFailure> {
        self.undo_impl(continuing, n, region, false)
    }

    /// Like `undo`, but skip redo records at the start of this step.
    pub fn undo_only(
        &mut self,
        continuing: bool,
        n: usize,
        region: Option<Range<usize>>,
    ) -> Result<UndoOutcome, UndoFailure> {
        self.undo_impl(continuing, n, region, true)
    }

    fn undo_impl(
        &mut self,
        continuing: bool,
        n: usize,
        region: Option<Range<usize>>,
        only: bool,
    ) -> Result<UndoOutcome, UndoFailure> {
        let fail = |error, chained| UndoFailure { error, chained };
        if self.is_read_only() {
            return Err(fail(UndoError::ReadOnly, false));
        }
        let continuing = continuing && self.undo_can_continue();
        if !continuing {
            if !self.undo.enabled {
                return Err(fail(UndoError::NoUndoInformation, false));
            }
            match region {
                Some(range) => {
                    self.undo.in_region = true;
                    if range.is_empty() {
                        // Emacs's `undo-start` uses the full list when
                        // beg == end, while keeping `undo-in-region` true.
                        self.undo.pending = Pending::At(self.undo.len());
                        self.undo_more(1).map_err(|e| fail(e, false))?;
                    } else {
                        let selective = self.make_selective_list(range.start, range.end, only);
                        if selective.is_empty() {
                            self.undo.pending = Pending::SelectiveExhausted;
                            return Err(fail(UndoError::NoFurtherUndoInRegion, false));
                        }
                        self.undo.pending = Pending::Selective(selective);
                    }
                }
                None => {
                    self.undo.in_region = false;
                    self.undo.pending = Pending::At(self.undo.len());
                    // Get rid of the initial boundary.
                    self.undo_more(1).map_err(|e| fail(e, false))?;
                }
            }
        }
        // Test only the head before the whole counted operation.
        if only && let Pending::At(at) = self.undo.pending {
            self.undo.pending = Pending::At(self.undo.before_redos(at));
        }
        let redo = !only
            && match self.undo.pending {
                Pending::At(p) => self.undo.equiv.contains_key(&p),
                Pending::Exhausted | Pending::Selective(_) | Pending::SelectiveExhausted => false,
            };
        // Only edits record an inverse. Check before stripping records
        // or truncating history, including when undoing identical text.
        let before = self.undo.len();
        self.undo_more(n).map_err(|e| fail(e, true))?;
        let edited = self.undo.len() > before;

        // Don't give the undo's own changes a point record: undoing them
        // should move point to where the change is.
        self.strip_point_records_in_head_group();

        let key = self.undo.len_without_head_boundaries(self.undo.len());
        let value = if self.undo.in_region {
            Equiv::InRegion
        } else if Pending::At(key) == self.undo.pending {
            self.undo.equiv.get(&key).copied().unwrap_or(Equiv::Empty)
        } else {
            match self.undo.pending {
                Pending::At(p) => Equiv::At(p),
                Pending::Exhausted | Pending::Selective(_) | Pending::SelectiveExhausted => {
                    Equiv::Exhausted
                }
            }
        };
        if key > self.undo.base {
            self.undo.equiv.insert(key, value);
        }
        Ok(UndoOutcome {
            edited,
            redo,
            in_region: self.undo.in_region,
        })
    }

    fn strip_point_records_in_head_group(&mut self) {
        let entries = &mut self.undo.entries;
        let mut i = entries.len();
        let mut target = None;
        // A combined change is one entry to Emacs, and the point records
        // in it aren't the list's own.
        while i > 0
            && !matches!(
                entries[i - 1],
                UndoEntry::Boundary | UndoEntry::Combined { .. }
            )
        {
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
    pub fn undo_redo(&mut self, n: usize) -> Result<UndoOutcome, UndoError> {
        if self.is_read_only() {
            return Err(UndoError::ReadOnly);
        }
        let Some(eq) = self.undo.last_change_was_undo(self.undo.len()) else {
            return Err(UndoError::NoUndoneChanges);
        };
        // An unsuccessful selective undo starts a region sequence too.
        // Its next redo still reports "in region", even when it redoes
        // a change from before the selective undo. The history itself
        // continues to determine what a subsequent undo will see.
        let in_region = self.undo.in_region || eq == Equiv::InRegion;
        let ul = self.undo.len_without_head_boundaries(self.undo.len());
        let before = self.undo.len();
        let new_ul = self.primitive_undo(n.max(1), UndoSource::History(ul))?;
        let edited = self.undo.len() > before;
        let (new_pending, next_in_region) = match self.undo.last_change_was_undo(new_ul) {
            Some(Equiv::At(p)) => (Pending::At(p), false),
            Some(Equiv::Exhausted | Equiv::Empty) => (Pending::Exhausted, false),
            Some(Equiv::InRegion) => (Pending::SelectiveExhausted, true),
            None => (Pending::At(self.undo.base), false),
        };
        self.undo.truncate(new_ul);
        self.undo.pending = new_pending;
        self.undo.in_region = next_in_region;
        Ok(UndoOutcome {
            edited,
            redo: true,
            in_region,
        })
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
            assert_eq!(
                t.undo(false, 1, None),
                Ok(UndoOutcome {
                    edited: true,
                    redo: false,
                    in_region: false,
                })
            );
        });
        assert_eq!(s(&t), "a");
        command(&mut t, |t| {
            t.undo(true, 1, None).unwrap();
        });
        assert_eq!(s(&t), "");
        assert!(!t.is_modified());
        command(&mut t, |t| {
            assert_eq!(
                t.undo(true, 1, None).unwrap_err().error,
                UndoError::NoFurtherUndo
            );
        });
        // Break the chain with a motion command, then undo the undos.
        command(&mut t, |t| t.set_point(0));
        command(&mut t, |t| {
            assert_eq!(
                t.undo(false, 1, None),
                Ok(UndoOutcome {
                    edited: true,
                    redo: true,
                    in_region: false,
                })
            );
        });
        assert_eq!(s(&t), "a");
        command(&mut t, |t| {
            t.undo(true, 1, None).unwrap();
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
            t.undo(false, 1, None).unwrap();
        });
        command(&mut t, |t| {
            t.undo(true, 1, None).unwrap();
        });
        assert_eq!(s(&t), "");
        command(&mut t, |t| {
            assert_eq!(
                t.undo_redo(1),
                Ok(UndoOutcome {
                    edited: true,
                    redo: true,
                    in_region: false,
                })
            );
        });
        assert_eq!(s(&t), "a");
        command(&mut t, |t| {
            t.undo_redo(1).unwrap();
        });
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
            t.undo(false, 1, None).unwrap();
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
            t.undo(false, 1, None).unwrap();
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
            t.undo(false, 1, None).unwrap();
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
            t.undo(false, 1, None).unwrap();
        });
        // Undoing past the trimmed history stops quietly, like Emacs; the
        // next undo reports the end.
        command(&mut t, |t| {
            t.undo(true, 100, None).unwrap();
        });
        assert!(!t.to_string_lossless().is_empty());
        command(&mut t, |t| {
            assert_eq!(
                t.undo(true, 1, None).unwrap_err().error,
                UndoError::NoFurtherUndo
            );
        });
    }

    #[test]
    fn undo_in_region_shifted_and_chained() {
        let mut t = Text::from_str("aaabbbccc");
        t.set_point(6);
        command(&mut t, |t| {
            t.insert_at_point("1").unwrap();
        });
        t.set_point(0);
        command(&mut t, |t| {
            t.delete(0..2).unwrap();
        });
        t.set_point(5);
        command(&mut t, |t| {
            t.insert_at_point("2").unwrap();
        });
        t.set_point(0);
        command(&mut t, |t| {
            t.insert_at_point("ZZZZ").unwrap();
        });
        assert_eq!(s(&t), "ZZZZabbb12ccc");

        // Region covering "12ccc" (8..13) undoes "2", then "1", then stops.
        command(&mut t, |t| {
            assert_eq!(
                t.undo(false, 1, Some(8..13)),
                Ok(UndoOutcome {
                    edited: true,
                    redo: false,
                    in_region: true,
                })
            );
        });
        assert_eq!(s(&t), "ZZZZabbb1ccc");
        assert!(t.is_modified());
        command(&mut t, |t| {
            t.undo(true, 1, None).unwrap();
        });
        assert_eq!(s(&t), "ZZZZabbbccc");
        command(&mut t, |t| {
            let err = t.undo(true, 1, None).unwrap_err();
            assert_eq!(err.error, UndoError::NoFurtherUndoInRegion);
            assert!(err.chained);
        });
    }

    #[test]
    fn region_undo_maps_a_combined_change_through_a_skipped_edit() {
        let mut t = Text::from_str("a\nb\nc\n");
        t.set_point(3);
        command(&mut t, |t| {
            let mark = t.undo_mark(2..6);
            t.insert(4, "# ").unwrap();
            t.insert(2, "# ").unwrap();
            t.undo_combine_since(mark);
        });
        t.set_point(0);
        command(&mut t, |t| {
            t.insert_at_point("π").unwrap();
        });
        // Even a region covering both insertions misses the final newline.
        assert!(t.make_selective_list(4, 11, false).is_empty());
        t.set_point(12);
        command(&mut t, |t| {
            t.undo(false, 1, Some(4..12)).unwrap();
        });
        assert_eq!(s(&t), "πa\nb\nc\n");
        assert_eq!(t.point(), 5);
        assert!(t.is_modified());
        command(&mut t, |t| {
            t.undo_redo(1).unwrap();
        });
        assert_eq!(s(&t), "πa\n# b\n# c\n");
        assert_eq!(t.point(), 12);
    }

    #[test]
    fn undo_in_region_modified_flag_and_first_change() {
        // When the only edit is inside the region, undoing clears modified.
        let mut t = Text::from_str("aaa\nbbb\n");
        t.set_point(0);
        command(&mut t, |t| {
            t.insert_at_point("1").unwrap();
        });
        command(&mut t, |t| {
            t.undo(false, 1, Some(0..4)).unwrap();
        });
        assert_eq!(s(&t), "aaa\nbbb\n");
        assert!(!t.is_modified());

        // When an edit outside the region exists, undoing inside stays modified.
        let mut t = Text::from_str("aaa\nbbb\n");
        t.set_point(0);
        command(&mut t, |t| {
            t.insert_at_point("1").unwrap();
        });
        t.set_point(5);
        command(&mut t, |t| {
            t.insert_at_point("X").unwrap();
        });
        command(&mut t, |t| {
            t.undo(false, 1, Some(0..4)).unwrap();
        });
        assert_eq!(s(&t), "aaa\nXbbb\n");
        assert!(t.is_modified());
    }

    #[test]
    fn undo_in_region_marker_restore_and_undo_redo() {
        let mut t = Text::from_str("abcdef\n");
        let m = t.add_marker(3, Insertion::StayBefore);
        t.set_point(2);
        command(&mut t, |t| {
            t.delete(2..5).unwrap();
        });
        assert_eq!(t.marker(m), Some(2));
        // Point starts at 2 (inside the region) before jumping to 0 to insert
        // "ZZ", so this group records PointBefore(2) which shifts to 4.
        command(&mut t, |t| {
            t.insert(0, "ZZ").unwrap();
        });
        assert_eq!(s(&t), "ZZabf\n");
        assert_eq!(t.marker(m), Some(4));

        // Region "abf" (3..6): step 1 restores shifted PointBefore(4); step 2
        // restores "cde" and marker m (now at 5).
        command(&mut t, |t| {
            assert!(!t.undo(false, 1, Some(3..6)).unwrap().edited);
        });
        assert_eq!(t.point(), 4);
        command(&mut t, |t| {
            t.undo(true, 1, None).unwrap();
        });
        assert_eq!(s(&t), "ZZabcdef\n");
        assert_eq!(t.marker(m), Some(5));

        // `undo-redo` redoes the region undo and reports `in_region: true`.
        command(&mut t, |t| {
            assert_eq!(
                t.undo_redo(1),
                Ok(UndoOutcome {
                    edited: true,
                    redo: true,
                    in_region: true,
                })
            );
        });
        assert_eq!(s(&t), "ZZabf\n");
    }

    #[test]
    fn undo_in_region_crossing_and_empty_region() {
        // Insert partially overlapping region is skipped, earlier edit inside is undone.
        let mut t = Text::from_str("abcdef");
        t.set_point(3);
        command(&mut t, |t| {
            t.insert_at_point("X").unwrap();
        });
        t.set_point(1);
        command(&mut t, |t| {
            t.insert_at_point("123").unwrap();
        });
        assert_eq!(s(&t), "a123bcXdef");
        command(&mut t, |t| {
            t.undo(false, 1, Some(2..10)).unwrap();
        });
        assert_eq!(s(&t), "a123bcdef");

        // Empty region (`start == end`) uses the whole undo list while staying in_region.
        let mut t = Text::from_str("aaa\nbbb\n");
        t.set_point(0);
        command(&mut t, |t| {
            t.insert_at_point("1").unwrap();
        });
        t.set_point(5);
        command(&mut t, |t| {
            t.insert_at_point("2").unwrap();
        });
        command(&mut t, |t| {
            assert_eq!(
                t.undo(false, 1, Some(0..0)),
                Ok(UndoOutcome {
                    edited: true,
                    redo: false,
                    in_region: true,
                })
            );
        });
        assert_eq!(s(&t), "1aaa\nbbb\n");
    }
}
