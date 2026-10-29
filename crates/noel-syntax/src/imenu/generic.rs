//! Indexes built line by line, as the modes that use
//! `imenu-generic-expression` build them: each kind of definition has a
//! menu, or none for items at the top, and an item is at the start of the
//! line its name is on.

use tree_sitter::Node;

use crate::Structure;

use super::Entry;

/// An item found: its name and line start.
type Found = (String, usize);

/// The items found so far, by the menu of the kind of definition.
pub struct Menus {
    /// Each kind's menu title, or `None` for the top level, in the order
    /// the kinds are looked for.
    titles: Vec<Option<&'static str>>,
    items: Vec<Vec<Found>>,
}

impl Menus {
    pub fn new(titles: &[Option<&'static str>]) -> Menus {
        Menus {
            titles: titles.to_vec(),
            items: vec![Vec::new(); titles.len()],
        }
    }

    /// Adds an item of kind `kind` named `name`, at the start of the line
    /// `pos` is on.
    pub fn add(&mut self, s: &Structure, kind: usize, name: String, pos: usize) {
        let item = (name, s.text.bol(pos));
        if !self.items[kind].contains(&item) {
            self.items[kind].push(item);
        }
    }

    /// The index: the menus, last kind first, each sorted by position, then
    /// the items without a menu. Kinds with no items have no menu.
    pub fn finish(self) -> Vec<Entry> {
        let mut menus: Vec<(Option<&str>, Vec<Found>)> = Vec::new();
        for (title, items) in self.titles.into_iter().zip(self.items) {
            if items.is_empty() {
                continue;
            }
            match menus.iter_mut().find(|(t, _)| *t == title) {
                Some((_, all)) => all.extend(items),
                None => menus.push((title, items)),
            }
        }
        menus.reverse();
        let mut out = Vec::new();
        let mut top = Vec::new();
        for (title, mut items) in menus {
            items.sort_by_key(|(_, pos)| *pos);
            let entries = items.into_iter().map(|(n, p)| Entry::Item(n, p));
            match title {
                Some(t) => out.push(Entry::Menu(t.to_string(), entries.collect())),
                None => top.extend(entries),
            }
        }
        out.extend(top);
        out
    }
}

/// The lines of the text that `candidate` accepts, as (start, line)
/// pairs, without those that start inside a string or comment, which the
/// modes skip: a line whose text, after its indentation, is a heredoc's
/// body is in a string. `candidate` is a quick test of the line's text.
pub fn code_lines<'a>(
    s: &'a Structure<'a>,
    candidate: impl Fn(&str) -> bool + 'a,
) -> impl Iterator<Item = (usize, String)> + 'a {
    let t = s.text;
    // The strings and comments, gone through as the lines go.
    let segments = s.literal_segments();
    let mut next = 0;
    let mut in_code = move |pos: usize| {
        while next < segments.len() && segments[next].0.end <= pos {
            next += 1;
        }
        segments.get(next).is_none_or(|(r, _)| pos < r.start)
    };
    (0..t.line_count()).filter_map(move |l| {
        let start = t.line_start(l);
        if start >= t.len() && l > 0 {
            return None;
        }
        let end = t.eol(start);
        let line = t.slice_string(start..end);
        let first = start + line.len() - line.trim_start_matches([' ', '\t']).len();
        // Both, to go through the segments in order.
        let code = in_code(start) && in_code(first);
        (code && candidate(&line)).then_some((start, line))
    })
}

/// Whether `c` is in a word (`[[:word:]]`, with multibyte characters).
pub fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || !c.is_ascii()
}

/// The named nodes under `node` that `found` accepts, in order, without
/// those inside them. The walk keeps its own stack, as a deeply nested
/// literal would overflow the thread's.
pub fn outermost<'t>(node: Node<'t>, found: impl Fn(Node) -> bool) -> Vec<Node<'t>> {
    let mut out = Vec::new();
    let mut cur = node.walk();
    if !cur.goto_first_child() {
        return out;
    }
    loop {
        let n = cur.node();
        if n.is_named() && found(n) {
            out.push(n);
        } else if cur.goto_first_child() {
            continue;
        }
        while !cur.goto_next_sibling() {
            if !cur.goto_parent() || cur.node() == node {
                return out;
            }
        }
    }
}
