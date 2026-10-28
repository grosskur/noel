//! Rust, as rust-mode indexes it: a menu for each kind of item (`Fn`,
//! `Struct`, `Impl`, `Macro`, ...), with an item for each line that
//! defines one, after any visibility and qualifiers (`pub(crate) async
//! unsafe extern "C" fn`), named by the identifier after the keyword.
//! An `impl` is named by the first identifier after `impl`, so `impl
//! fmt::Display for X` is `fmt`, and `impl<T>` isn't indexed.

use crate::Structure;

use super::Entry;
use super::generic::{Menus, code_lines, word_char};

/// The keywords, in the order rust-mode looks for them, with their menus.
const KINDS: [(&str, &str); 9] = [
    ("enum", "Enum"),
    ("struct", "Struct"),
    ("union", "Union"),
    ("type", "Type"),
    ("mod", "Mod"),
    ("fn", "Fn"),
    ("trait", "Trait"),
    ("impl", "Impl"),
    ("macro_rules!", "Macro"),
];

pub fn index(s: &Structure) -> Vec<Entry> {
    let titles: Vec<Option<&'static str>> = KINDS.iter().map(|&(_, t)| Some(t)).collect();
    let mut menus = Menus::new(&titles);
    for (start, line) in code_lines(s) {
        if let Some((kind, name)) = item(&line) {
            menus.add(s, kind, name.to_string(), start);
        }
    }
    menus.finish()
}

fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// `s` without a leading `word` that ends at a word boundary, and the
/// whitespace after it, which there must be some of.
fn word<'a>(s: &'a str, w: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(w)?;
    if rest.starts_with(|c: char| word_char(c) || c == '!') {
        return None;
    }
    spaced(rest)
}

/// `s` without its leading whitespace, which there must be some of.
fn spaced(s: &str) -> Option<&str> {
    let rest = s.trim_start_matches(is_space);
    (rest.len() < s.len()).then_some(rest)
}

/// `pub`, `pub(crate)`, `pub(in path)` and the like, and the whitespace
/// after.
fn visibility(s: &str) -> Option<&str> {
    let rest = s.strip_prefix("pub")?;
    if let Some(inner) = rest.trim_start_matches(is_space).strip_prefix('(') {
        let close = inner.find(')')?;
        return spaced(&inner[close + 1..]);
    }
    word(s, "pub")
}

/// The kind and name of the item `line` defines, if any.
fn item(line: &str) -> Option<(usize, &str)> {
    let mut s = line.trim_start_matches(is_space);
    if let Some(r) = visibility(s) {
        s = r;
    }
    if let Some(r) = word(s, "default") {
        s = r;
    }
    if let Some(r) = s
        .strip_prefix("async")
        .or_else(|| s.strip_prefix("const"))
        .and_then(spaced)
    {
        s = r;
    }
    if let Some(r) = word(s, "unsafe") {
        s = r;
    }
    if let Some(r) = word(s, "extern") {
        s = r;
        if let Some(abi) = s.strip_prefix('"')
            && let Some(close) = abi.find('"')
            && close > 0
            && let Some(r) = spaced(&abi[close + 1..])
        {
            s = r;
        }
    }
    for (kind, &(kw, _)) in KINDS.iter().enumerate() {
        let Some(mut rest) = s.strip_prefix(kw) else {
            continue;
        };
        if rest.starts_with(|c: char| word_char(c) || c == '!') {
            continue;
        }
        // A lifetime parameter alone: `impl<'a>`.
        if let Some(g) = rest.strip_prefix('<') {
            let g = g.trim_start_matches(is_space);
            let Some(g) = g.strip_prefix('\'') else {
                continue;
            };
            let Some(lt) = ident(g) else {
                continue;
            };
            let Some(g) = g[lt.len()..].trim_start_matches(is_space).strip_prefix('>') else {
                continue;
            };
            rest = g;
        }
        let Some(rest) = spaced(rest) else {
            continue;
        };
        if let Some(name) = ident(rest) {
            return Some((kind, name));
        }
    }
    None
}

/// A Rust identifier at the start of `s`.
fn ident(s: &str) -> Option<&str> {
    let first = s.chars().next()?;
    if !word_char(first) || first.is_ascii_digit() {
        return None;
    }
    let end = s
        .char_indices()
        .find(|&(_, c)| !word_char(c))
        .map_or(s.len(), |(i, _)| i);
    Some(&s[..end])
}
