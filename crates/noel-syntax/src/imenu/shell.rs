//! Shell scripts, as sh-mode indexes them: an item at the top for each
//! function, defined as `function NAME` or `NAME ()` at the start of a
//! line.

use crate::Structure;

use super::Entry;
use super::generic::{Menus, code_lines};

pub fn index(s: &Structure) -> Vec<Entry> {
    let mut menus = Menus::new(&[None]);
    let candidate = |l: &str| l.contains('(') || l.contains("function");
    for (start, line) in code_lines(s, candidate) {
        if let Some(name) = function_name(&line) {
            menus.add(s, 0, name.to_string(), start);
        }
    }
    menus.finish()
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\x0c')
}

/// A function name: a letter or `_`, then letters, digits and `_`.
fn name(s: &str) -> Option<&str> {
    let first = s.chars().next()?;
    if !(first.is_alphabetic() || first == '_') {
        return None;
    }
    let end = s
        .char_indices()
        .find(|&(_, c)| !(c.is_alphanumeric() || c == '_'))
        .map_or(s.len(), |(i, _)| i);
    Some(&s[..end])
}

fn function_name(line: &str) -> Option<&str> {
    let s = line.trim_start_matches(is_space);
    // `function NAME`, with or without `()`.
    if let Some(rest) = s.strip_prefix("function")
        && rest.starts_with(is_space)
        && let Some(n) = name(rest.trim_start_matches(is_space))
    {
        return Some(n);
    }
    // `NAME ()`.
    let n = name(s)?;
    s[n.len()..]
        .trim_start_matches(is_space)
        .starts_with("()")
        .then_some(n)
}
