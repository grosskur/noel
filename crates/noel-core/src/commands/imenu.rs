//! `M-g i` (`imenu`): goes to a definition in the buffer, chosen by name
//! from its index (design §15.6), which `noel_syntax::imenu` builds.
//! The index is kept, with markers for its positions, until `*Rescan*`.

use std::time::{Duration, Instant};

use noel_syntax::imenu::{Entry, Index};
use noel_text::{Insertion, MarkerId};

use crate::buffer::{BufferId, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, Require, format_prompt};

pub fn commands() -> Vec<CommandSpec> {
    vec![cmd!(
        "imenu",
        imenu,
        CmdFlags::NONE,
        "INDEX-ITEM",
        "Go to a definition in the buffer, chosen by name from its index.\nA submenu's items are chosen after it. *Rescan* builds the index again."
    )]
}

/// A buffer's index as `M-g i` keeps it: its entries at markers, and the
/// mode it was built in.
pub struct Cached {
    mode: Mode,
    entries: Vec<Item>,
}

impl Cached {
    /// The markers the index holds.
    pub fn markers(&self) -> Vec<MarkerId> {
        fn walk(items: &[Item], out: &mut Vec<MarkerId>) {
            for i in items {
                match i {
                    Item::At(_, m) => out.push(*m),
                    Item::Menu(_, items) => walk(items, out),
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.entries, &mut out);
        out
    }
}

#[derive(Clone)]
enum Item {
    At(String, MarkerId),
    Menu(String, Vec<Item>),
}

impl Item {
    fn name(&self) -> &str {
        match self {
            Item::At(n, _) | Item::Menu(n, _) => n,
        }
    }
}

/// The largest buffer parsed for its index alone, as Emacs's tree-sitter
/// modes have it (`treesit-max-buffer-size`).
const PARSE_LIMIT: usize = 40 << 20;

/// How long `M-g i` waits for a parse.
const PARSE_TIME: Duration = Duration::from_secs(60);

/// The entry that builds the index again (`imenu--rescan-item`).
const RESCAN: &str = "*Rescan*";

/// What was chosen.
enum Choice {
    Rescan,
    At(MarkerId),
    Nothing,
}

pub fn imenu(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    loop {
        let entries = index(ed)?;
        match choose(ed, &entries, None)? {
            Choice::Rescan => forget(ed, ed.current),
            Choice::At(m) => {
                let pt = ed.point();
                ed.push_mark(pt, true, false);
                let pos = ed.cur().text.marker_pos(m);
                ed.set_point(pos);
                return Ok(());
            }
            Choice::Nothing => return Ok(()),
        }
    }
}

/// The current buffer's index, built if it has none for its mode.
fn index(ed: &mut Editor) -> Result<Vec<Item>, CmdError> {
    let b = ed.current;
    let mode = ed.cur().mode;
    if let Some(c) = &ed.buf(b).imenu
        && c.mode == mode
    {
        return Ok(c.entries.clone());
    }
    forget(ed, b);
    // A language server's document symbols, as eglot replaces
    // `imenu-create-index-function` (design §27.9).
    if let Some(e) = crate::lsp::imenu_index(ed, b)? {
        if e.is_empty() {
            return Err(CmdError::user(
                "imenu unavailable: \"No items suitable for an index found in this buffer\"",
            ));
        }
        let entries = with_markers(ed, b, e);
        ed.buf_mut(b).imenu = Some(Cached {
            mode,
            entries: entries.clone(),
        });
        return Ok(entries);
    }
    ed.update_syntax();
    let lang = ed.buf(b).mode.lang();
    let uses_tree = noel_syntax::imenu::uses_tree(lang);
    // Large buffers and long lines can disable parsing for redisplay.
    // Give index-only and display parses the same interruptible wait.
    let buf = ed.buf(b);
    let mut fresh = lang
        .filter(|_| uses_tree && buf.syntax.is_none() && buf.text.len() <= PARSE_LIMIT)
        .map(noel_syntax::SyntaxState::new);
    if uses_tree {
        let deadline = Instant::now() + PARSE_TIME;
        loop {
            ed.check_quit()?;
            let buf = ed.buf_mut(b);
            let Some(st) = fresh.as_mut().or(buf.syntax.as_mut()) else {
                break;
            };
            if st.is_current() || Instant::now() >= deadline {
                break;
            }
            st.update(&buf.text, Duration::from_millis(5));
            if !st.is_parsing() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let buf = ed.buf(b);
    let state = fresh
        .as_ref()
        .or(buf.syntax.as_ref())
        .filter(|st| st.is_current() && st.tree_for(&buf.text).is_some());
    let tree = state.and_then(|st| st.tree_for(&buf.text));
    let mhtml = state.and_then(|st| st.mhtml_trees_for(&buf.text));
    let found = noel_syntax::imenu::index(lang, &buf.text, tree, mhtml);
    ed.check_quit()?;
    let entries = match found {
        Index::Unavailable => {
            return Err(CmdError::user(
                "imenu unavailable: \"This buffer cannot use ‘imenu-default-create-index-function’\"",
            ));
        }
        Index::Entries(e) if e.is_empty() => {
            return Err(CmdError::user(
                "imenu unavailable: \"No items suitable for an index found in this buffer\"",
            ));
        }
        Index::Entries(e) => e,
    };
    let entries = with_markers(ed, b, entries);
    ed.buf_mut(b).imenu = Some(Cached {
        mode,
        entries: entries.clone(),
    });
    Ok(entries)
}

fn with_markers(ed: &mut Editor, b: BufferId, entries: Vec<Entry>) -> Vec<Item> {
    entries
        .into_iter()
        .map(|e| match e {
            Entry::Item(n, pos) => {
                let m = ed.buf_mut(b).text.add_marker(pos, Insertion::StayBefore);
                Item::At(n, m)
            }
            Entry::Menu(n, items) => Item::Menu(n, with_markers(ed, b, items)),
        })
        .collect()
}

/// Drops buffer `b`'s index and its markers.
pub fn forget(ed: &mut Editor, b: BufferId) {
    fn free(ed: &mut Editor, b: BufferId, items: &[Item]) {
        for i in items {
            match i {
                Item::At(_, m) => ed.buf_mut(b).text.remove_marker(*m),
                Item::Menu(_, items) => free(ed, b, items),
            }
        }
    }
    if let Some(c) = ed.buf_mut(b).imenu.take() {
        free(ed, b, &c.entries);
    }
}

/// An item's name in completion: spaces become dots
/// (`imenu-space-replacement`).
fn shown(name: &str) -> String {
    name.replace(' ', ".")
}

/// Asks for an entry of `entries`, and for one inside a submenu chosen.
/// The top level offers `*Rescan*` too; a submenu's question is the top
/// level's.
fn choose(ed: &mut Editor, entries: &[Item], prompt: Option<&str>) -> Result<Choice, CmdError> {
    let top = prompt.is_none();
    let mut names: Vec<String> = Vec::new();
    if top {
        names.push(RESCAN.to_string());
    }
    names.extend(entries.iter().map(|e| shown(e.name())));
    // The symbol at point, or a name like it.
    let guess = symbol_at_point(ed).map(|g| find_default(&g, &names).unwrap_or(g));
    let shown_default = guess.clone().filter(|g| offers(entries, g, top));
    let prompt = match prompt {
        Some(p) => p.to_string(),
        None => format_prompt("Index item", shown_default.as_deref()),
    };
    let name = ed.completing_read(
        &prompt,
        names,
        Require::Yes,
        "",
        HistKind::Imenu,
        guess.into_iter().collect(),
    )?;
    if top && name == RESCAN {
        return Ok(Choice::Rescan);
    }
    match entries.iter().find(|e| shown(e.name()) == name) {
        Some(Item::At(_, m)) => Ok(Choice::At(*m)),
        Some(Item::Menu(_, items)) => choose(ed, items, Some(&prompt)),
        None => Ok(Choice::Nothing),
    }
}

/// Whether the question offers an item named `name` (`imenu--in-alist`):
/// at its level by the name shown, `*Rescan*` at the top too, and below
/// by its own.
fn offers(entries: &[Item], name: &str, top: bool) -> bool {
    (top && name == RESCAN)
        || entries.iter().any(|e| match e {
            Item::At(n, _) => shown(n) == name,
            Item::Menu(_, items) => has_item(items, name),
        })
}

/// Whether an item anywhere, not a submenu, is named `name`.
fn has_item(entries: &[Item], name: &str) -> bool {
    entries.iter().any(|e| match e {
        Item::At(n, _) => n == name,
        Item::Menu(_, items) => has_item(items, name),
    })
}

/// The first name like `guess`, ignoring case: the same, then starting,
/// ending, or else containing it (`imenu-find-default`).
fn find_default(guess: &str, names: &[String]) -> Option<String> {
    if names.iter().any(|n| n == guess) {
        return Some(guess.to_string());
    }
    let g = guess.to_lowercase();
    let tests: [&dyn Fn(&str) -> bool; 4] = [
        &|n| n == g,
        &|n| n.starts_with(&g),
        &|n| n.ends_with(&g),
        &|n| n.contains(&g),
    ];
    tests
        .iter()
        .find_map(|t| names.iter().find(|n| t(&n.to_lowercase())).cloned())
}

/// The symbol at or just before point (`thing-at-point 'symbol`).
fn symbol_at_point(ed: &Editor) -> Option<String> {
    let t = &ed.cur().text;
    let mode = ed.cur().mode;
    let sym = |c: char| crate::commands::sexp::symbol_constituent_in(mode, c);
    let pt = ed.point();
    let mut start = pt;
    for (p, c) in t.chars_before(pt) {
        if !sym(c) {
            break;
        }
        start = p;
    }
    let mut end = pt;
    for (p, c) in t.chars_from(pt) {
        if !sym(c) {
            break;
        }
        end = p + c.len_utf8();
    }
    (start < end).then(|| t.slice_string(start..end))
}

#[cfg(test)]
mod tests {
    use crate::testing::Harness;

    #[test]
    fn quit_while_waiting_for_a_parse_leaves_the_index_uncached() {
        // Seed 2027821171. The batch oracle cannot interrupt Noel's
        // background parser while Imenu waits for its result.
        let mut h = Harness::new().file("main.dart", "void main() {}\n");
        h.ed.update_syntax();
        let buf = h.ed.cur_mut();
        let broken = "👍f!".repeat(256);
        buf.text.replace(0..0, &broken).unwrap();
        let st = buf.syntax.as_mut().unwrap();
        st.update(&buf.text, std::time::Duration::ZERO);
        assert!(st.is_parsing());

        h.frontend.state.borrow_mut().quit = true;
        assert!(matches!(
            super::index(&mut h.ed),
            Err(super::CmdError::Quit)
        ));
        assert!(h.ed.cur().imenu.is_none());

        h.ed.cur_mut().text.replace(0..broken.len(), "").unwrap();
        assert!(super::index(&mut h.ed).is_ok());
    }

    #[test]
    fn a_buffer_without_a_tree_is_parsed_for_its_index() {
        // A line longer than `long-line-threshold` keeps the buffer from
        // having a tree; Emacs's json-ts-mode indexes it all the same.
        let keys: Vec<String> = (0..6000).map(|i| format!("\"k{i}\": {i}")).collect();
        let json = format!("{{{}}}\n", keys.join(", "));
        let mut h = Harness::new().file("t.json", &json);
        assert!(h.ed.cur().syntax.is_none());
        h.type_keys("M-g i k5999 RET");
        assert_eq!(h.point(), json.find("\"k5999\"").unwrap());
    }

    #[test]
    fn reverting_builds_the_index_again() {
        // As Emacs's revert runs the mode again. The batch oracle can't
        // show it: its Emacs changes mode when it reverts.
        let mut h = Harness::new().file("t.sh", "usage() {\n  :\n}\n\nmain() {\n  usage\n}\n");
        h.type_keys("M-g i main RET");
        let path = h.dir.path().join("t.sh");
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str("f2() { :; }\n");
        std::fs::write(&path, text).unwrap();
        h.type_keys("M-x revert-buffer RET yes RET M-< M-g i f2 RET");
        assert_eq!(h.point(), h.text().find("f2()").unwrap());
        assert!(h.ed.cur().imenu.is_some());
    }
}
