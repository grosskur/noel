//! Searching the rope with `regex-cursor` (design §8.6). Phase 1 provides
//! the cursor adapter; the Emacs regex translation and the search commands
//! arrive in phase 4.

use regex_cursor::Cursor;
use ropey::{ChunkCursor, RopeSlice};

/// A [`regex_cursor::Cursor`] over a rope's chunks. Ropey never splits a
/// character between chunks, so the cursor is UTF-8 aware.
#[derive(Clone)]
pub struct RopeCursor<'a> {
    chunks: ChunkCursor<'a>,
    len: usize,
}

impl<'a> RopeCursor<'a> {
    pub fn new(slice: RopeSlice<'a>) -> RopeCursor<'a> {
        RopeCursor {
            chunks: slice.chunk_cursor(),
            len: slice.len(),
        }
    }
}

impl Cursor for RopeCursor<'_> {
    fn chunk(&self) -> &[u8] {
        self.chunks.chunk().as_bytes()
    }

    fn advance(&mut self) -> bool {
        self.chunks.next()
    }

    fn backtrack(&mut self) -> bool {
        self.chunks.prev()
    }

    fn total_bytes(&self) -> Option<usize> {
        Some(self.len)
    }

    fn offset(&self) -> usize {
        self.chunks.byte_offset()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex_cursor::Input;
    use regex_cursor::engines::meta::Regex;
    use ropey::Rope;

    #[test]
    fn finds_matches_across_chunks() {
        let mut text = String::new();
        for i in 0..5000 {
            text.push_str(&format!("line {i} fn foo_{i}() {{}}\n"));
        }
        let rope = Rope::from_str(&text);
        assert!(rope.chunks().count() > 10, "test needs many chunks");
        let re = Regex::new(r"\bfoo_4999\b").unwrap();
        let m = re
            .find(Input::new(RopeCursor::new(rope.slice(..))))
            .unwrap();
        assert_eq!(&text[m.start()..m.end()], "foo_4999");
        let words = Regex::new(r"\<line\>").unwrap();
        assert_eq!(
            words
                .find_iter(Input::new(RopeCursor::new(rope.slice(..))))
                .count(),
            5000
        );
        let re = Regex::new(r"é+").unwrap();
        let rope = Rope::from_str(&"aé".repeat(3000));
        assert_eq!(
            re.find_iter(Input::new(RopeCursor::new(rope.slice(..))))
                .count(),
            3000
        );
    }
}
