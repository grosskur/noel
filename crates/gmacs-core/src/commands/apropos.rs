//! `apropos-command` (`C-h a`) and the `*Apropos*` buffer's mode, as
//! Emacs's apropos.el has them for commands.

use crate::buffer::{BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandId, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::key::describe_keys;
use crate::minibuffer::HistKind;
use crate::settings::{SettingId, Value, s};

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "apropos-command",
            apropos_command,
            n,
            "PATTERN &optional DO-ALL VAR-PREDICATE",
            "Show the commands whose names match PATTERN, with their keys.\nPATTERN is a word, a list of words separated by spaces, of which a name\nmust contain two or more, or a regexp."
        ),
        cmd!(
            "apropos-follow",
            apropos_follow,
            n,
            "",
            "Show the full documentation of the entry at point."
        ),
        cmd!(
            "apropos-next-symbol",
            apropos_next_symbol,
            n,
            "",
            "Move to the next entry."
        ),
        cmd!(
            "apropos-previous-symbol",
            apropos_previous_symbol,
            n,
            "",
            "Move to the previous entry."
        ),
    ]
}

const BUFFER: &str = "*Apropos*";

/// Alternative words for some of Emacs's terms (`apropos-synonyms`). A
/// group's first word is the standard term; giving another one searches
/// for any of the group.
const SYNONYMS: &[&[&str]] = &[
    &["find", "open", "edit"],
    &["kill", "cut"],
    &["yank", "paste"],
    &["region", "selection"],
];

/// What to search command names for.
enum Pattern {
    /// Words, as regexps for each (a synonym group's alternatives): a
    /// name must match one if there's one, or else two or more.
    Words(Vec<String>),
    Regexp(String),
}

/// Reads the pattern and gives it with the text to quote in messages.
fn read_pattern(ed: &mut Editor, subject: &str) -> Result<(Pattern, String), CmdError> {
    let prompt = format!("Search for {subject} (word list or regexp): ");
    let input = ed.read_string(&prompt, None, HistKind::Minibuffer)?;
    // Input that `regexp-quote` would leave alone is a word list.
    if input.contains(['[', '*', '.', '\\', '?', '+', '^', '$']) {
        return Ok((Pattern::Regexp(input.clone()), input));
    }
    let words: Vec<&str> = input.split([' ', '\t']).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Err(CmdError::user("No word list given"));
    }
    let mut res: Vec<String> = Vec::new();
    for w in &words {
        let re = match SYNONYMS.iter().find(|g| g.contains(w)) {
            Some(g) if g[0] != *w => g.join("\\|"),
            _ => w.to_string(),
        };
        if !res.contains(&re) {
            res.push(re);
        }
    }
    Ok((Pattern::Words(res), words.join(" ")))
}

/// The commands, and aliases, whose names match.
fn matching(ed: &Editor, pattern: &Pattern) -> Result<Vec<(String, CommandId)>, CmdError> {
    let fold = ed.get::<s::CaseFoldSearch>();
    let compile = |re: &str| {
        gmacs_text::Regex::new(re, fold)
            .map_err(|e| CmdError::user(format!("Invalid regexp: \"{}\"", e.message)))
    };
    let regexps = match pattern {
        Pattern::Words(ws) => ws
            .iter()
            .map(|w| compile(w))
            .collect::<Result<Vec<_>, _>>()?,
        Pattern::Regexp(r) => vec![compile(r)?],
    };
    let needed = if regexps.len() == 1 { 1 } else { 2 };
    let mut out = Vec::new();
    for name in ed.commands.names() {
        let t = gmacs_text::Text::from_str(&name);
        let hits = regexps
            .iter()
            .filter(|re| t.search_forward(re, 0, t.len()).is_some())
            .count();
        if hits >= needed
            && let Some(id) = ed.commands.lookup(&name)
        {
            out.push((name, id));
        }
    }
    Ok(out)
}

/// The keys that run `id` in the buffer's mode or globally, as
/// `where-is-internal` lists them.
fn keys_for(ed: &Editor, id: CommandId) -> Vec<String> {
    let mut maps = Vec::new();
    if let Some(m) = crate::keymaps::mode_map(ed, ed.cur().mode) {
        maps.push(m);
    }
    maps.push(ed.global_map);
    let mut out: Vec<String> = Vec::new();
    for m in maps {
        for k in ed.keymaps.where_is(m, id) {
            let d = describe_keys(&k);
            if !out.contains(&d) {
                out.push(d);
            }
        }
    }
    out
}

/// Whitespace from column `from` to `to` (`indent-to`), with tabs if
/// `indent-tabs-mode`'s default is on, as it is in `*Apropos*`.
fn indent(from: usize, to: usize, ed: &Editor) -> String {
    let tabs = matches!(
        ed.settings.default_value(SettingId::IndentTabsMode),
        Value::Bool(true)
    );
    let width = match ed.settings.default_value(SettingId::TabWidth) {
        Value::Int(w) if *w > 0 => *w as usize,
        _ => 8,
    };
    let mut s = String::new();
    let mut col = from;
    if tabs {
        while (col / width + 1) * width <= to {
            s.push('\t');
            col = (col / width + 1) * width;
        }
    }
    s.push_str(&" ".repeat(to - col));
    s
}

/// The listing: a line per command with its keys, and the first line of
/// its documentation under it, filled with two spaces before each line.
fn listing(ed: &Editor, mut entries: Vec<(String, CommandId)>) -> String {
    entries.sort();
    let mut s = String::from("Type RET on an entry to view its full documentation.\n\n");
    for (name, id) in entries {
        s.push_str(&name);
        if name != "self-insert-command" {
            let col = unicode_width::UnicodeWidthStr::width(name.as_str());
            s.push_str(&indent(col, 30.max(col + 1), ed));
            let keys = keys_for(ed, id);
            if keys.is_empty() {
                s.push_str("M-x ... RET");
            } else {
                s.push_str(&keys.join(", "));
            }
        }
        s.push('\n');
        let doc = ed.commands.get(id).doc;
        let first = doc.split('\n').next().unwrap_or("");
        let first = if first.is_empty() {
            "(not documented)"
        } else {
            first
        };
        // Filled to Emacs's 70 columns, less the two spaces.
        let filled = crate::commands::help::fill(first, 68);
        for line in filled.split('\n') {
            s.push_str("  ");
            s.push_str(line);
            s.push('\n');
        }
    }
    s
}

pub fn apropos_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    // gmacs has only commands, so a prefix argument changes only the
    // prompt.
    let subject = if arg.is_none() {
        "command"
    } else {
        "command or function"
    };
    let (pattern, quoted) = read_pattern(ed, subject)?;
    let entries = matching(ed, &pattern)?;
    let b = ed.get_buffer_create(BUFFER, BufferKind::Help, Mode::Apropos);
    // The message is chosen before the buffer is shown, as Emacs's
    // `help-print-return-message` chooses it.
    let message = if !ed.windows_showing(b).is_empty() {
        None
    } else if ed.tree.leaves().len() > 1 {
        Some("Type C-x 4 C-o RET to restore the other window.  ")
    } else {
        Some("Type C-x 1 to remove help window.  ")
    };
    if entries.is_empty() {
        ed.message(format!("No apropos matches for ‘{quoted}’"));
        return Ok(());
    }
    let text = listing(ed, entries);
    let buf = ed.buf_mut(b);
    buf.set_contents(&text);
    buf.text.set_modified(false);
    buf.text.set_read_only(true);
    buf.local
        .runtime
        .insert(SettingId::TruncateLines, Value::Bool(true));
    let (w, _) = crate::commands::windows::display_buffer(ed, b);
    ed.set_window_start(w, 0);
    ed.set_window_point(w, 0);
    if let Some(m) = message {
        ed.message(m);
    }
    Ok(())
}

/// The line starts of the entries in `*Apropos*`: the lines after the
/// preamble that don't start with a space.
fn entry_starts(t: &gmacs_text::Text) -> Vec<usize> {
    let mut out = Vec::new();
    let mut pos = 0;
    let mut line = 0;
    while pos < t.len() {
        let e = t.eol(pos);
        if line >= 2 && e > pos && t.char_at(pos) != Some(' ') {
            out.push(pos);
        }
        pos = e + 1;
        line += 1;
    }
    out
}

pub fn apropos_follow(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let t = &ed.cur().text;
    let bol = t.bol(ed.point());
    let starts = entry_starts(t);
    // An entry's own lines show it; the preamble shows the first entry.
    let entry = match starts.iter().rposition(|&s| s <= bol) {
        Some(i) if t.eol(bol) > bol => Some(starts[i]),
        Some(_) => None,
        None => starts.first().copied(),
    };
    let Some(start) = entry else {
        return Err(CmdError::user("There is nothing to follow here"));
    };
    let line = t.slice_string(start..t.eol(start));
    let name = line.split([' ', '\t']).next().unwrap_or("");
    let id = ed
        .commands
        .lookup(name)
        .ok_or_else(|| CmdError::user("There is nothing to follow here"))?;
    crate::commands::help::describe_command(ed, id);
    Ok(())
}

pub fn apropos_next_symbol(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let t = &ed.cur().text;
    let bol = t.bol(ed.point());
    let next = entry_starts(t).into_iter().find(|&s| s > bol);
    let pos = next.unwrap_or(t.len());
    ed.set_point(pos);
    Ok(())
}

pub fn apropos_previous_symbol(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let t = &ed.cur().text;
    let bol = t.bol(ed.point());
    let prev = entry_starts(t).into_iter().rev().find(|&s| s < bol);
    ed.set_point(prev.unwrap_or(0));
    Ok(())
}
