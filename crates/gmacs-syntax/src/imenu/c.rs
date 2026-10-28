//! C, as CC Mode indexes it, from the lines, so that a function being
//! written doesn't hide the rest: an item at the top for each function
//! definition, at the start of the line its name is on, and a `Class`
//! menu with the structs defined at the left margin.
//!
//! A definition is a line starting with a word, with no parenthesis before
//! the name, which ends that line or the one after the line's first word;
//! then, perhaps after blank space, the parameters, which may hold one
//! level of parentheses but mustn't start with `*` or `(`; then something
//! other than `;` or `(`. A name at the left margin followed by its
//! parameters on the same line counts too (`main()`, or a macro such as
//! `DEFUN (...)`). A definition whose return type has parentheses, as
//! `__attribute__((unused))` does, isn't found, as in CC Mode.
//!
//! CC Mode also takes a name after an opening parenthesis, the last one
//! before a parenthesis rather than the first, and statements like `if`
//! at the left margin; and, searching backward, misses a definition whose
//! parameters hold a line that looks like the start of one, as a
//! `DEFUN`'s doc string can. gmacs doesn't.

use gmacs_text::Text;

use crate::Structure;

use super::Entry;
use super::generic::{Menus, code_lines};

const FUNCTION: usize = 0;
const CLASS: usize = 1;

/// How far to look for the end of a definition's head, in characters.
const LIMIT: usize = 4096;

/// Finds the first `)` from a position, remembering how far it looked,
/// so that the lines of a long stretch without one don't each look
/// through it again.
#[derive(Default)]
struct Closer {
    /// No `)` is in `lo..hi`, but for `at`, which ends it.
    lo: usize,
    hi: usize,
    at: Option<usize>,
}

impl Closer {
    /// The first `)` within `LIMIT` characters from `from`.
    fn find(&mut self, t: &Text, from: usize) -> Option<usize> {
        if self.lo <= from && from < self.hi {
            match self.at {
                Some(c) => return (t.char_index(c) - t.char_index(from) < LIMIT).then_some(c),
                None => return self.scan(t, self.lo, self.hi, from),
            }
        }
        self.scan(t, from, from, from)
    }

    /// Looks on from `start`, knowing there is none in `lo..start`, up to
    /// `LIMIT` characters from `from`.
    fn scan(&mut self, t: &Text, lo: usize, start: usize, from: usize) -> Option<usize> {
        let left = LIMIT.saturating_sub(t.char_index(start) - t.char_index(from));
        let (mut hi, mut at) = (start, None);
        for (p, c) in t.chars_from(start).take(left) {
            hi = p + c.len_utf8();
            if c == ')' {
                at = Some(p);
                break;
            }
        }
        *self = Closer { lo, hi, at };
        at
    }
}

/// Words that start statements, which a badly indented one could put at
/// the left margin.
const KEYWORDS: &[&str] = &[
    "if", "while", "for", "switch", "return", "sizeof", "else", "do",
];

pub fn index(s: &Structure) -> Vec<Entry> {
    let mut menus = Menus::new(&[None, Some("Class")]);
    let t = s.text;
    let mut closer = Closer::default();
    // Definitions and structs start at the left margin.
    let candidate = |l: &str| l.starts_with(|c: char| c.is_alphanumeric() || c == '_');
    for (start, line) in code_lines(s, candidate) {
        if let Some(name) = struct_name(t, start, &line) {
            menus.add(s, CLASS, name, start);
        }
        let found =
            margin_function(t, start, &line, &mut closer).or_else(|| function(t, start, &line));
        if let Some((name, pos)) = found
            && !KEYWORDS.contains(&name.as_str())
        {
            menus.add(s, FUNCTION, name, pos);
        }
    }
    menus.finish()
}

fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | ':' | '<' | '>' | '~')
}

fn ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

/// The position after blank space, newlines and escaped newlines from
/// `pos`.
fn skip_blank(t: &Text, pos: usize) -> usize {
    let mut p = pos;
    let mut prev_backslash = false;
    for (q, c) in t.chars_from(pos) {
        match c {
            ' ' | '\t' | '\n' => {}
            '\\' if !prev_backslash => {
                prev_backslash = true;
                continue;
            }
            _ => break,
        }
        prev_backslash = false;
        p = q + c.len_utf8();
    }
    p
}

/// Whether the parameters from just after `(` at `open` are followed by
/// what a definition's are: one level of parentheses at most inside, not
/// starting with `*` or `(`, and then something other than `;` or `(`.
fn definition_follows(t: &Text, open: usize) -> bool {
    let first = skip_blank(t, open + 1);
    match t.char_at(first) {
        Some('*' | '(') | None => return false,
        _ => {}
    }
    let mut depth = 0;
    let mut close = None;
    for (p, c) in t.chars_from(first).take(LIMIT) {
        match c {
            '(' if depth == 0 => depth = 1,
            '(' => return false,
            ')' if depth == 1 => depth = 0,
            ')' => {
                close = Some(p);
                break;
            }
            _ => {}
        }
    }
    let Some(close) = close else {
        return false;
    };
    let after = skip_blank(t, close + 1);
    !matches!(t.char_at(after), Some(';' | '(') | None)
}

/// A definition whose name, after the line's first word, ends the line or
/// starts the next: its name and where its line starts.
fn function(t: &Text, start: usize, line: &str) -> Option<(String, usize)> {
    if !line.starts_with(|c: char| c.is_alphanumeric()) {
        return None;
    }
    // The head up to the first parenthesis, within two lines and blank
    // space.
    let mut head = String::new();
    let mut newlines = 0;
    let mut open = None;
    for (p, c) in t.chars_from(start).take(LIMIT) {
        match c {
            '(' => {
                open = Some(p);
                break;
            }
            ')' => return None,
            '\n' => newlines += 1,
            c if newlines >= 2 && !c.is_whitespace() && c != '\\' => return None,
            _ => {}
        }
        head.push(c);
    }
    let open = open?;
    let before = head.trim_end_matches([' ', '\t', '\n', '\\']);
    let name_start = before
        .char_indices()
        .rev()
        .take_while(|&(_, c)| ident_char(c))
        .last()
        .map(|(i, _)| i)?;
    let name = &before[name_start..];
    let prefix = &before[..name_start];
    if !name.starts_with(ident_start) || prefix.is_empty() {
        return None;
    }
    // Only the character before the name may be a newline.
    if prefix.find('\n').is_some_and(|i| i + 1 < prefix.len()) {
        return None;
    }
    if !definition_follows(t, open) {
        return None;
    }
    let pos = if prefix.ends_with('\n') {
        start + name_start
    } else {
        start
    };
    Some((name.to_string(), pos))
}

/// A name at the left margin followed by its parameters on the line, as
/// in `main() {` or `DEFUN (...)`, then something other than `;` or `(`.
fn margin_function(
    t: &Text,
    start: usize,
    line: &str,
    closer: &mut Closer,
) -> Option<(String, usize)> {
    if !line.starts_with(ident_start) {
        return None;
    }
    let end = line.find(|c: char| !ident_char(c)).unwrap_or(line.len());
    let name = &line[..end];
    let rest = line[end..].trim_start_matches([' ', '\t']);
    let rest = rest.strip_prefix('(')?;
    let open = start + line.len() - rest.len() - 1;
    let args = rest.trim_start_matches([' ', '\t']);
    if args.starts_with(['*', '(']) {
        return None;
    }
    // The parameters run to the first `)`, perhaps lines later.
    let from = open + 1 + (rest.len() - args.len());
    let close = closer.find(t, from)?;
    let after = t
        .chars_from(close + 1)
        .find(|&(_, c)| c != ' ' && c != '\t')
        .map(|(_, c)| c);
    match after {
        Some(';' | '(') | None => None,
        Some(_) => Some((name.to_string(), start)),
    }
}

/// The struct a line at the left margin defines: `struct NAME`, then,
/// perhaps after blank space, `{` or `:`.
fn struct_name(t: &Text, start: usize, line: &str) -> Option<String> {
    let rest = line.strip_prefix("struct")?;
    let rest = rest
        .strip_prefix([' ', '\t'])?
        .trim_start_matches([' ', '\t']);
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    let after = skip_blank(t, start + line.len() - rest.len() + end);
    matches!(t.char_at(after), Some('{' | ':')).then(|| rest[..end].to_string())
}
