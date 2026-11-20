//! Searching the rope with `regex-cursor` (design §8.6): forward, backward
//! and anchored, for Emacs regexps (translated by [`crate::regex`]) and
//! literal strings.

use std::ops::Range;

use regex_cursor::engines::meta;
use regex_cursor::regex_automata::Anchored;
use regex_cursor::regex_automata::util::captures::Captures;
use regex_cursor::{Cursor, Input};
use ropey::{ChunkCursor, RopeSlice};

use crate::Text;
use crate::regex::{
    BoundaryKind, RegexError, SyntaxTable, literal, separator, translate, translate_with_syntax,
};

/// A compiled search pattern.
#[derive(Clone, Debug)]
pub struct Regex {
    re: meta::Regex,
    user_groups: Vec<usize>,
    boundaries: Vec<(usize, BoundaryKind)>,
    syntax: SyntaxTable,
}

impl Regex {
    /// Compiles an Emacs regexp using text mode's syntax table. With
    /// `case_fold`, letters match either case (`case-fold-search`).
    pub fn new(pattern: &str, case_fold: bool) -> Result<Regex, RegexError> {
        let syntax = SyntaxTable::text_mode();
        let t = translate(pattern)?;
        Regex::build(
            &t.pattern,
            case_fold,
            true,
            t.user_groups,
            t.boundaries,
            syntax,
        )
    }

    /// Compiles an Emacs regexp using a mode's ASCII word and symbol
    /// characters for `\w`, `\s_`, `\<`, `\>`, `\_<`, `\_>`, `\b` and `\B`.
    pub fn new_with_syntax(
        pattern: &str,
        case_fold: bool,
        word_ascii: &str,
        symbol_ascii: &str,
    ) -> Result<Regex, RegexError> {
        let syntax = SyntaxTable::new(word_ascii, symbol_ascii);
        let t = translate_with_syntax(pattern, &syntax)?;
        Regex::build(
            &t.pattern,
            case_fold,
            true,
            t.user_groups,
            t.boundaries,
            syntax,
        )
    }

    /// A literal string. With `lax_whitespace`, a run of spaces matches
    /// any run of spaces and tabs. Its automaton has no size limit, as
    /// the literal's size bounds it: a long one, like a big yank searched
    /// for, still compiles.
    pub fn literal(s: &str, case_fold: bool, lax_whitespace: bool) -> Regex {
        Regex::build(
            &literal(s, lax_whitespace),
            case_fold,
            false,
            Vec::new(),
            Vec::new(),
            SyntaxTable::text_mode(),
        )
        .expect("an escaped literal always compiles")
    }

    /// Words or symbols separated by anything else, as `word-search-regexp`
    /// and `isearch-symbol-regexp` match them: `words` in order, each
    /// literal, with a run of separators between them, and before them
    /// with `lead`, after them with `trail`, or alone if there are none.
    /// Separators are what isn't a word, or with `symbols` a word or
    /// symbol, in a mode whose ASCII ones are letters, digits and `ascii`.
    pub fn separated(
        words: &[&str],
        lead: bool,
        trail: bool,
        ascii: &str,
        symbols: bool,
        case_fold: bool,
    ) -> Regex {
        let sep = separator(ascii, symbols);
        let words: Vec<String> = words.iter().map(|w| literal(w, false)).collect();
        let mut pattern = String::new();
        if lead || words.is_empty() {
            pattern.push_str(&sep);
        }
        pattern.push_str(&words.join(&sep));
        if trail && !words.is_empty() {
            pattern.push_str(&sep);
        }
        Regex::build(
            &pattern,
            case_fold,
            true,
            Vec::new(),
            Vec::new(),
            SyntaxTable::text_mode(),
        )
        .expect("separated words always compile")
    }

    #[cfg(test)]
    fn compile(pattern: &str, case_fold: bool) -> Result<Regex, RegexError> {
        Regex::build(
            pattern,
            case_fold,
            true,
            Vec::new(),
            Vec::new(),
            SyntaxTable::text_mode(),
        )
    }

    /// Compiles a pattern, its automaton's size limited with `limited`.
    fn build(
        pattern: &str,
        case_fold: bool,
        limited: bool,
        user_groups: Vec<usize>,
        boundaries: Vec<(usize, BoundaryKind)>,
        syntax: SyntaxTable,
    ) -> Result<Regex, RegexError> {
        let pattern = if case_fold {
            format!("(?i:{pattern})")
        } else {
            pattern.to_string()
        };
        let mut builder = meta::Regex::builder();
        if !limited {
            builder.configure(meta::Regex::config().nfa_size_limit(None));
        }
        builder
            .build(&pattern)
            .map(|re| Regex {
                re,
                user_groups,
                boundaries,
                syntax,
            })
            .map_err(|e| RegexError {
                message: format!("Invalid regexp: {e}"),
                unsupported: false,
            })
    }

    /// Capturing groups, not counting the whole match.
    pub fn groups(&self) -> usize {
        if self.boundaries.is_empty() {
            self.re.captures_len().saturating_sub(1)
        } else {
            self.user_groups.len().saturating_sub(1)
        }
    }
}

/// A match: the whole match and each group that took part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    groups: Vec<Option<Range<usize>>>,
}

impl Match {
    /// A match of `range` with no groups, as the match data is after a
    /// replacement.
    pub fn from_range(range: Range<usize>) -> Match {
        Match {
            groups: vec![Some(range)],
        }
    }

    /// The match moved by `delta` bytes, after text before it changed.
    pub fn shifted(&self, delta: isize) -> Match {
        let mv = |p: usize| (p as isize + delta).max(0) as usize;
        Match {
            groups: self
                .groups
                .iter()
                .map(|g| g.as_ref().map(|r| mv(r.start)..mv(r.end)))
                .collect(),
        }
    }

    pub fn start(&self) -> usize {
        self.range().start
    }

    pub fn end(&self) -> usize {
        self.range().end
    }

    pub fn range(&self) -> Range<usize> {
        self.groups[0].clone().expect("group 0 always matches")
    }

    /// Group `i` (0 is the whole match), if it took part in the match.
    pub fn group(&self, i: usize) -> Option<Range<usize>> {
        self.groups.get(i).cloned().flatten()
    }

    /// Groups 0 to the last, as `match-data` lists them.
    pub fn len(&self) -> usize {
        self.groups.len()
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
}

impl Text {
    fn input(&self, range: Range<usize>) -> Input<RopeCursor<'_>> {
        Input::new(RopeCursor::new(self.rope().slice(..))).range(range)
    }

    fn build_match(&self, re: &Regex, caps: &Captures) -> Match {
        let groups = if re.boundaries.is_empty() {
            (0..caps.group_len())
                .map(|i| caps.get_group(i).map(|s| s.start..s.end))
                .collect()
        } else {
            re.user_groups
                .iter()
                .map(|&i| caps.get_group(i).map(|s| s.start..s.end))
                .collect()
        };
        Match { groups }
    }

    fn check_boundary(&self, pos: usize, kind: BoundaryKind, syntax: &SyntaxTable) -> bool {
        let before = self.char_before(pos);
        let after = self.char_at(pos);
        match kind {
            BoundaryKind::WordStart => {
                !before.is_some_and(|c| syntax.is_word_char(c))
                    && after.is_some_and(|c| syntax.is_word_char(c))
            }
            BoundaryKind::WordEnd => {
                before.is_some_and(|c| syntax.is_word_char(c))
                    && !after.is_some_and(|c| syntax.is_word_char(c))
            }
            BoundaryKind::WordBound => {
                pos == 0
                    || pos == self.len()
                    || (before.is_some_and(|c| syntax.is_word_char(c))
                        != after.is_some_and(|c| syntax.is_word_char(c)))
            }
            BoundaryKind::NotWordBound => {
                pos > 0
                    && pos < self.len()
                    && (before.is_some_and(|c| syntax.is_word_char(c))
                        == after.is_some_and(|c| syntax.is_word_char(c)))
            }
            BoundaryKind::SymStart => {
                !before.is_some_and(|c| syntax.is_symbol_or_word_char(c))
                    && after.is_some_and(|c| syntax.is_symbol_or_word_char(c))
            }
            BoundaryKind::SymEnd => {
                before.is_some_and(|c| syntax.is_symbol_or_word_char(c))
                    && !after.is_some_and(|c| syntax.is_symbol_or_word_char(c))
            }
        }
    }

    /// Returns `None` if every active boundary probe in `caps` holds, or
    /// `Some(pos)` with the byte offset of the first failing probe.
    fn failed_boundary(&self, re: &Regex, caps: &Captures) -> Option<usize> {
        for &(group, kind) in &re.boundaries {
            if let Some(span) = caps.get_group(group)
                && !self.check_boundary(span.start, kind, &re.syntax)
            {
                return Some(span.start);
            }
        }
        None
    }

    fn captures(&self, re: &Regex, input: Input<RopeCursor<'_>>) -> Option<Match> {
        let mut caps: Captures = re.re.create_captures();
        re.re.search_captures(input, &mut caps);
        if !caps.is_match() {
            return None;
        }
        Some(self.build_match(re, &caps))
    }

    /// The first match starting at or after `from` and ending by `bound`
    /// (`re-search-forward`). Assertions like `^` and `\b` see the text
    /// outside the range.
    pub fn search_forward(&self, re: &Regex, from: usize, bound: usize) -> Option<Match> {
        if from > bound || bound > self.len() {
            return None;
        }
        if re.boundaries.is_empty() {
            return self.captures(re, self.input(from..bound));
        }
        let mut caps: Captures = re.re.create_captures();
        let mut cur = from;
        loop {
            re.re.search_captures(self.input(cur..bound), &mut caps);
            if !caps.is_match() {
                return None;
            }
            let whole = caps.get_group(0).unwrap();
            match self.failed_boundary(re, &caps) {
                None => return Some(self.build_match(re, &caps)),
                Some(bpos) => {
                    if bpos > whole.start
                        && whole.end > whole.start
                        && let Some(m) =
                            self.match_at(re, whole.start, self.prev_char_pos(whole.end))
                    {
                        return Some(m);
                    }
                    if whole.start >= bound {
                        return None;
                    }
                    cur = self.next_char_pos(whole.start);
                }
            }
        }
    }

    /// The match starting nearest before `from`, at or after `bound`, and
    /// ending by `from` (`re-search-backward`). It searches forward in a
    /// window before `from`, doubling the window until a match turns up.
    pub fn search_backward(&self, re: &Regex, from: usize, bound: usize) -> Option<Match> {
        if bound > from || from > self.len() {
            return None;
        }
        let mut size = 1024;
        loop {
            let lo = from.saturating_sub(size).max(bound);
            let lo = self.rope().floor_char_boundary(lo).max(bound);
            if re.boundaries.is_empty() {
                // The last of the non-overlapping matches, then any later one
                // that overlaps it, searching on from each next start.
                let last = re.re.find_iter(self.input(lo..from)).last();
                if let Some(m) = last {
                    let mut start = m.start();
                    while start < from {
                        match re.re.find(self.input(self.next_char_pos(start)..from)) {
                            Some(m) => start = m.start(),
                            None => break,
                        }
                    }
                    let mut input = self.input(start..from);
                    input.set_anchored(Anchored::Yes);
                    return self.captures(re, input);
                }
            } else {
                let mut best: Option<Match> = None;
                let mut cur = lo;
                while let Some(m) = self.search_forward(re, cur, from) {
                    let s = m.start();
                    best = Some(m);
                    if s >= from {
                        break;
                    }
                    cur = self.next_char_pos(s);
                }
                if best.is_some() {
                    return best;
                }
            }
            if lo == bound {
                return None;
            }
            size *= 2;
        }
    }

    /// The match starting exactly at `pos` and ending by `bound`
    /// (`looking-at`).
    pub fn match_at(&self, re: &Regex, pos: usize, bound: usize) -> Option<Match> {
        if pos > bound || bound > self.len() {
            return None;
        }
        if re.boundaries.is_empty() {
            let mut input = self.input(pos..bound);
            input.set_anchored(Anchored::Yes);
            return self.captures(re, input);
        }
        let mut caps: Captures = re.re.create_captures();
        let mut limit = bound;
        loop {
            let mut input = self.input(pos..limit);
            input.set_anchored(Anchored::Yes);
            re.re.search_captures(input, &mut caps);
            if !caps.is_match() {
                return None;
            }
            let whole = caps.get_group(0).unwrap();
            match self.failed_boundary(re, &caps) {
                None => return Some(self.build_match(re, &caps)),
                Some(bpos) if bpos > pos && whole.end > pos => {
                    limit = self.prev_char_pos(whole.end);
                }
                Some(_) => return None,
            }
        }
    }
}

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

#[cfg(test)]
mod separated_tests {
    use super::*;

    fn find(re: &Regex, s: &str) -> Option<String> {
        let t = Text::from_str(s);
        t.search_forward(re, 0, t.len())
            .map(|m| t.slice_string(m.range()))
    }

    #[test]
    fn separators_follow_the_modes_ascii_words() {
        // Text mode: `'` is in a word; `_` separates words.
        let text = Regex::separated(&["don", "t"], false, false, "$%'", false, false);
        assert_eq!(find(&text, "don't don t"), Some("don t".into()));
        let text = Regex::separated(&["foo", "bar"], false, false, "$%'", false, false);
        assert_eq!(find(&text, "foo_bar"), Some("foo_bar".into()));
        // Python: `'` separates words. Go: `_` is in them.
        let py = Regex::separated(&["don", "t"], false, false, "", false, false);
        assert_eq!(find(&py, "we don't"), Some("don't".into()));
        let go = Regex::separated(&["foo", "bar"], false, false, "$_", false, false);
        assert_eq!(find(&go, "foo_bar foo bar"), Some("foo bar".into()));
    }

    #[test]
    fn symbol_separators_leave_out_non_ascii_symbols() {
        let re = Regex::separated(&["a", "b"], false, false, "$%'&*+-/<=>_|", true, false);
        assert_eq!(find(&re, "a → b a « b"), Some("a « b".into()));
        let words = Regex::separated(&["a", "b"], false, false, "$%'", false, false);
        assert_eq!(find(&words, "a → b"), Some("a → b".into()));
    }

    #[test]
    fn leading_and_trailing_separators() {
        let re = Regex::separated(&["foo"], true, true, "$%'", false, true);
        assert_eq!(find(&re, "xfoo, a FOO."), Some(" FOO.".into()));
        let re = Regex::separated(&[], true, true, "$%'", false, false);
        assert_eq!(find(&re, "ab, c"), Some(", ".into()));
    }

    #[test]
    fn symbol_chars() {
        for c in ['_', '|', '→', '€', '©', '∑'] {
            assert!(crate::regex::is_symbol_char(c), "{c}");
        }
        for c in ['a', '.', '\'', '«', '—', 'é', ' '] {
            assert!(!crate::regex::is_symbol_char(c), "{c}");
        }
    }
}

#[cfg(test)]
mod big_literal_tests {
    use super::*;

    #[test]
    fn a_long_literal_compiles_and_is_found() {
        // 200 KB, which ignoring case is past the default automaton limit.
        let lines: String = (1..=8000)
            .map(|i| format!("line {i} of the big hunk\n"))
            .collect();
        assert!(Regex::compile(&literal(&lines, false), true).is_err());
        let re = Regex::literal(&lines, true, false);
        let text = Text::from_str(&format!("zero\n{}end\n", lines.to_uppercase()));
        let found = |m: Option<Match>| m.map(|m| m.start());
        assert_eq!(found(text.search_forward(&re, 0, text.len())), Some(5));
        assert_eq!(found(text.search_backward(&re, text.len(), 0)), Some(5));
    }
}
