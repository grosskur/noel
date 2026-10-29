//! Terraform, as terraform-mode indexes it: a menu for each kind of
//! block, with an item for each block that starts a line and names itself
//! in quotes: `resource "TYPE" "NAME"` and `data "TYPE" "NAME"` by the
//! second label, `provider`, `module`, `variable` and `output` by the
//! first.

use crate::Structure;

use super::Entry;
use super::generic::{Menus, code_lines};

/// The kinds, in the order terraform-mode looks for them, and how many
/// labels come before the name.
const KINDS: [(&str, usize); 6] = [
    ("resource", 1),
    ("data", 1),
    ("provider", 0),
    ("module", 0),
    ("variable", 0),
    ("output", 0),
];

pub fn index(s: &Structure) -> Vec<Entry> {
    let titles: Vec<Option<&'static str>> = KINDS.iter().map(|k| Some(k.0)).collect();
    let mut menus = Menus::new(&titles);
    let candidate = |l: &str| KINDS.iter().any(|&(kw, _)| l.starts_with(kw));
    for (start, line) in code_lines(s, candidate) {
        for (kind, &(kw, skip)) in KINDS.iter().enumerate() {
            if let Some(name) = block(&line, kw, skip) {
                menus.add(s, kind, name.to_string(), start);
            }
        }
    }
    menus.finish()
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\x0c')
}

/// The label after `skip` others in a line `KEYWORD "LABEL" ...`.
fn block<'a>(line: &'a str, kw: &str, skip: usize) -> Option<&'a str> {
    let mut rest = line.strip_prefix(kw)?;
    for i in 0..=skip {
        let r = rest.trim_start_matches(is_space);
        if r.len() == rest.len() {
            return None;
        }
        let r = r.strip_prefix('"')?;
        let close = r.find('"')?;
        if close == 0 {
            return None;
        }
        if i == skip {
            return Some(&r[..close]);
        }
        rest = &r[close + 1..];
    }
    None
}
