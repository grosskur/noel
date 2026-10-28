//! YAML, as yaml-mode indexes it: an item at the top for each key at the
//! left margin made of letters, `_` and `-` only.

use crate::Structure;

use super::Entry;
use super::generic::{Menus, code_lines};

pub fn index(s: &Structure) -> Vec<Entry> {
    let mut menus = Menus::new(&[None]);
    for (start, line) in code_lines(s, |l| l.contains(':')) {
        let body = line.strip_prefix(':').unwrap_or(&line);
        let end = body
            .find(|c: char| !(c.is_ascii_alphabetic() || c == '_' || c == '-'))
            .unwrap_or(body.len());
        if end > 0 && body[end..].starts_with(':') {
            let name_len = line.len() - body.len() + end;
            menus.add(s, 0, line[..name_len].to_string(), start);
        }
    }
    menus.finish()
}
