//! A fixed-capacity ring buffer of log lines, with a reader that tracks
//! how many lines it missed.

use std::collections::HashMap;
use std::fmt::{self, Write as _};
use std::sync::atomic::{AtomicU64, Ordering};

/// The most lines a ring may hold.
pub const MAX_CAPACITY: usize = 1 << 20;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// One line, with its sequence number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub seq: u64,
    pub text: String,
}

/// Why a push failed.
#[derive(Debug)]
pub enum PushError {
    TooLong { len: usize, max: usize },
    Closed,
}

impl fmt::Display for PushError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PushError::TooLong { len, max } => {
                write!(f, "line of {len} bytes is longer than {max}")
            }
            PushError::Closed => f.write_str("ring is closed"),
        }
    }
}

impl std::error::Error for PushError {}

pub struct Ring {
    id: u64,
    lines: Vec<Option<Line>>,
    head: usize,
    next_seq: u64,
    closed: bool,
    max_line: usize,
}

impl Ring {
    /// Creates a ring that keeps the last `capacity` lines.
    pub fn new(capacity: usize) -> Ring {
        assert!(capacity > 0 && capacity <= MAX_CAPACITY, "bad capacity");
        Ring {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            lines: vec![None; capacity],
            head: 0,
            next_seq: 0,
            closed: false,
            max_line: 4096,
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn push(&mut self, text: &str) -> Result<u64, PushError> {
        if self.closed {
            return Err(PushError::Closed);
        }
        if text.len() > self.max_line {
            return Err(PushError::TooLong {
                len: text.len(),
                max: self.max_line,
            });
        }
        let seq = self.next_seq;
        self.lines[self.head] = Some(Line {
            seq,
            text: text.trim_end_matches('\n').to_owned(),
        });
        self.head = (self.head + 1) % self.lines.len();
        self.next_seq += 1;
        Ok(seq)
    }

    /// Lines with sequence numbers at least `from`, oldest first.
    pub fn since(&self, from: u64) -> impl Iterator<Item = &Line> + '_ {
        let n = self.lines.len();
        (0..n)
            .map(move |i| &self.lines[(self.head + i) % n])
            .filter_map(Option::as_ref)
            .filter(move |l| l.seq >= from)
    }

    pub fn close(&mut self) {
        self.closed = true;
    }
}

/// Reads a ring, remembering where it left off.
pub struct Reader<'a> {
    ring: &'a Ring,
    next: u64,
    pub missed: u64,
}

impl<'a> Reader<'a> {
    pub fn new(ring: &'a Ring) -> Self {
        Reader {
            ring,
            next: 0,
            missed: 0,
        }
    }

    pub fn read_all(&mut self, out: &mut String) -> usize {
        let mut count = 0;
        for line in self.ring.since(self.next) {
            if line.seq > self.next {
                self.missed += line.seq - self.next;
            }
            let _ = writeln!(out, "{:>6} {}", line.seq, line.text);
            self.next = line.seq + 1;
            count += 1;
        }
        count
    }
}

/// Counts the words in every line, ignoring case.
pub fn word_counts<'r>(lines: impl IntoIterator<Item = &'r Line>) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for line in lines {
        for word in line.text.split_whitespace() {
            *counts.entry(word.to_lowercase()).or_insert(0) += 1;
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_lines() {
        let mut r = Ring::new(2);
        for s in ["a\n", "b", "c"] {
            r.push(s).unwrap();
        }
        let got: Vec<_> = r.since(0).map(|l| l.text.as_str()).collect();
        assert_eq!(got, ["b", "c"]);
        let mut reader = Reader::new(&r);
        let mut out = String::new();
        assert_eq!(reader.read_all(&mut out), 2);
        assert_eq!(reader.missed, 1);
        assert!(matches!(r.push(&"x".repeat(5000)), Err(PushError::TooLong { .. })));
        let raw = r#"a "quoted" string"#;
        assert_eq!(raw.len(), 19, "{}", 'q' as u32 + 0x10 + 1_000);
    }
}
