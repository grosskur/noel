//! SQL, as sql-mode indexes it: a menu for each kind of object, with an
//! item for each line that creates one, after any words between `create`
//! and the kind (`create or replace view`, `create unique index`), and an
//! optional `if not exists`: named by its name, perhaps dotted. Case
//! doesn't matter. Functions and procedures may start the line without
//! `create`.

use crate::Structure;

use super::Entry;
use super::generic::{Menus, code_lines, word_char};

/// The kinds, in the order sql-mode looks for them: the menu, the
/// keywords, whether `create` may be left out, and whether `body` may
/// follow the keyword.
const KINDS: [(&str, &[&str], bool, bool); 9] = [
    ("Rules/Defaults", &["rule", "default"], false, false),
    ("Sequences", &["sequence"], false, false),
    ("Triggers", &["trigger"], false, false),
    ("Functions", &["function"], true, false),
    ("Procedures", &["procedure", "proc"], true, false),
    ("Packages", &["package"], false, true),
    ("Types", &["type"], false, true),
    ("Indexes", &["index"], false, false),
    ("Tables/Views", &["table", "view"], false, false),
];

pub fn index(s: &Structure) -> Vec<Entry> {
    let titles: Vec<Option<&'static str>> = KINDS.iter().map(|k| Some(k.0)).collect();
    let mut menus = Menus::new(&titles);
    for (start, line) in code_lines(s) {
        let lower = line.to_lowercase();
        // Lowercasing can change lengths outside ASCII; such lines are
        // matched as they are.
        let line = if lower.len() == line.len() {
            lower
        } else {
            line
        };
        for (kind, &(_, keywords, bare, body)) in KINDS.iter().enumerate() {
            if let Some(name) = object(&line, keywords, bare, body, kind == 0) {
                menus.add(s, kind, name, start);
            }
        }
    }
    menus.finish()
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\x0c')
}

/// The words of `s`, each with what follows it up to the next word.
fn word_at(s: &str) -> Option<(&str, &str)> {
    let end = s
        .char_indices()
        .find(|&(_, c)| !word_char(c))
        .map_or(s.len(), |(i, _)| i);
    (end > 0).then(|| (&s[..end], &s[end..]))
}

/// `s` without leading spaces, which there must be some of.
fn spaced(s: &str) -> Option<&str> {
    let r = s.trim_start_matches(is_space);
    (r.len() < s.len()).then_some(r)
}

/// The name of the object a line creates, for a kind with `keywords`.
/// For Rules/Defaults (`rule_kind`), sql-mode's pattern takes no `if not
/// exists`.
fn object(
    line: &str,
    keywords: &[&str],
    bare: bool,
    body: bool,
    rule_kind: bool,
) -> Option<String> {
    let s = line.trim_start_matches(is_space);
    // The words up to the keyword: after `create`, any words; or, where
    // allowed, none at all.
    let mut starts = Vec::new();
    if bare {
        starts.push(s);
    }
    if let Some((w, rest)) = word_at(s)
        && w == "create"
        && let Some(mut rest) = spaced(rest)
    {
        starts.push(rest);
        while let Some((_, after)) = word_at(rest)
            && let Some(r) = spaced(after)
        {
            starts.push(r);
            rest = r;
        }
    }
    // The last place first, as a greedy regexp tries them.
    for &at in starts.iter().rev() {
        let Some((w, rest)) = word_at(at) else {
            continue;
        };
        if !keywords.contains(&w) {
            continue;
        }
        let Some(mut rest) = spaced(rest) else {
            continue;
        };
        if body
            && let Some(("body", r)) = word_at(rest)
            && let Some(r) = spaced(r)
        {
            rest = r;
        }
        if !rule_kind && let Some(r) = if_not_exists(rest) {
            rest = r;
        }
        if let Some(n) = dotted(rest) {
            return Some(n.to_string());
        }
    }
    None
}

fn if_not_exists(s: &str) -> Option<&str> {
    let (w, r) = word_at(s)?;
    if w != "if" {
        return None;
    }
    let (w, r) = word_at(spaced(r)?)?;
    if w != "not" {
        return None;
    }
    let (w, r) = word_at(spaced(r)?)?;
    if w != "exists" {
        return None;
    }
    spaced(r)
}

/// A name, perhaps dotted with spaces around the dots, at the start of
/// `s`.
fn dotted(s: &str) -> Option<&str> {
    let (first, mut rest) = word_at(s)?;
    let mut end = first.len();
    loop {
        let r = rest.trim_start_matches(is_space);
        let Some(r) = r.strip_prefix('.') else {
            break;
        };
        let r = r.trim_start_matches(is_space);
        let Some((w, after)) = word_at(r) else {
            break;
        };
        end = s.len() - after.len();
        let _ = w;
        rest = after;
    }
    Some(&s[..end])
}
