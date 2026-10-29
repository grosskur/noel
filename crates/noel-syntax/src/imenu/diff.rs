//! Diffs, as diff-mode indexes them: an item at the top for each file a
//! unified diff's `+++` line names, or a context diff's `---` line.

use crate::Structure;

use super::Entry;
use super::generic::Menus;

pub fn index(s: &Structure) -> Vec<Entry> {
    let mut menus = Menus::new(&[None, None]);
    let t = s.text;
    for l in 0..t.line_count() {
        let start = t.line_start(l);
        let end = t.eol(start);
        if end >= t.len() {
            // The name has to end with a tab or newline.
            break;
        }
        let line = t.slice_string(start..end);
        if let Some(i) = line.find("+++ ") {
            let name = &line[i + 4..];
            let name = &name[..name.find('\t').unwrap_or(name.len())];
            if !name.is_empty() {
                menus.add(s, 0, name.to_string(), start);
            }
        }
        if let Some(rest) = line.strip_prefix("--- ")
            && let Some(tab) = rest.find('\t')
            && tab > 0
            && t.char_at(end + 1) == Some('*')
        {
            menus.add(s, 1, rest[..tab].to_string(), start);
        }
    }
    menus.finish()
}
