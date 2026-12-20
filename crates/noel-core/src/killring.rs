//! The kill ring (design §9.4).

use std::collections::VecDeque;

#[derive(Clone, Debug)]
struct Entry {
    text: String,
    rectangle: bool,
}

/// Killed text, newest first, with Emacs's yank pointer.
#[derive(Clone, Debug, Default)]
pub struct KillRing {
    entries: VecDeque<Entry>,
    /// Index of the entry `C-y` inserts (`kill-ring-yank-pointer`).
    yank: usize,
}

impl KillRing {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn entries(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|e| e.text.as_str())
    }

    /// `kill-new`: pushes a new entry (or replaces the newest), and resets
    /// the yank pointer to it.
    pub fn push(&mut self, s: String, replace: bool, max: usize, no_duplicates: bool) {
        if no_duplicates
            && let Some(e) = self.entries.front_mut()
            && e.text == s
        {
            e.rectangle = false;
            self.yank = 0;
            return;
        }
        let entry = Entry {
            text: s,
            rectangle: false,
        };
        if replace && !self.entries.is_empty() {
            self.entries[0] = entry;
        } else {
            self.entries.push_front(entry);
            self.entries.truncate(max.max(1));
        }
        self.yank = 0;
    }

    /// `kill-append`: adds to the newest entry, before it if `before`.
    /// Returns the new entry.
    pub fn append(&mut self, s: &str, before: bool, max: usize) -> &str {
        match self.entries.front_mut() {
            Some(entry) => {
                entry.rectangle = false;
                let cur = &mut entry.text;
                if before {
                    cur.insert_str(0, s);
                } else {
                    cur.push_str(s);
                }
                self.yank = 0;
            }
            None => self.push(s.to_string(), false, max, false),
        }
        &self.entries[0].text
    }

    /// `current-kill`: rotates the yank pointer by `n` (unless
    /// `do_not_move`) and returns the entry it points to.
    pub fn current(&mut self, n: i64, do_not_move: bool) -> Option<&str> {
        if self.entries.is_empty() {
            return None;
        }
        let len = self.entries.len() as i64;
        let idx = (self.yank as i64 + n).rem_euclid(len) as usize;
        if !do_not_move {
            self.yank = idx;
        }
        Some(&self.entries[idx].text)
    }

    /// The newest entry.
    pub fn newest(&self) -> Option<&str> {
        self.entries.front().map(|e| e.text.as_str())
    }

    pub(crate) fn mark_rectangle(&mut self) {
        if let Some(entry) = self.entries.front_mut() {
            entry.rectangle = true;
        }
    }

    pub(crate) fn is_rectangle(&self, text: &str) -> bool {
        self.entries
            .get(self.yank)
            .is_some_and(|e| e.rectangle && e.text == text)
    }

    pub fn yank_index(&self) -> usize {
        self.yank
    }

    pub fn set_yank_index(&mut self, i: usize) {
        if i < self.entries.len() {
            self.yank = i;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yank_pointer_moves() {
        let mut k = KillRing::default();
        for s in ["aaa", "bbb", "ccc"] {
            k.push(s.into(), false, 120, false);
        }
        assert_eq!(k.current(0, false), Some("ccc"));
        assert_eq!(k.current(1, false), Some("bbb"));
        // A later C-y yanks at the moved pointer.
        assert_eq!(k.current(0, false), Some("bbb"));
        assert_eq!(k.current(2, false), Some("ccc"));
        k.append("!", false, 120);
        assert_eq!(k.newest(), Some("ccc!"));
        k.append("<", true, 120);
        assert_eq!(k.newest(), Some("<ccc!"));
    }
}
