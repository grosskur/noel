//! `apropos-command` (`C-h a`) and the `*Apropos*` buffer's mode, as
//! Emacs's apropos.el has them for commands.

use crate::buffer::{BufferId, BufferKind, Mode};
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
#[derive(Clone, Debug)]
pub enum Pattern {
    /// Words, as regexps for each (a synonym group's alternatives): a
    /// name must match one if there's one, or else one and then, after
    /// it, another.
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
        noel_text::Regex::new(re, fold).map_err(|e| crate::commands::replace::invalid_regexp(&e))
    };
    let re = match pattern {
        Pattern::Words(ws) => compile(&words_to_regexp(ws))?,
        Pattern::Regexp(r) => compile(r)?,
    };
    let mut out = Vec::new();
    for name in ed.commands.names() {
        let t = noel_text::Text::from_str(&name);
        if t.search_forward(&re, 0, t.len()).is_some()
            && let Some(id) = ed.commands.lookup(&name)
        {
            out.push((name, id));
        }
    }
    Ok(out)
}

/// A regexp matching one of `words` followed by a different one
/// (`apropos-words-to-regexp`), or the word if there's only one. So
/// `kill cut` (`kill` and `kill\|cut`) doesn't match a name with just one
/// `kill` in it.
fn words_to_regexp(words: &[String]) -> String {
    if words.len() == 1 {
        return words[0].clone();
    }
    words
        .iter()
        .map(|w| {
            let others: Vec<&str> = words
                .iter()
                .filter(|o| *o != w)
                .map(String::as_str)
                .collect();
            format!("\\(?:{w}\\).*?\\(?:{}\\)", others.join("\\|"))
        })
        .collect::<Vec<_>>()
        .join("\\|")
}

/// The keys that run `id` in the buffer's mode or globally, last first:
/// `apropos-print` reverses the list `where-is-internal` gives.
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
    out.reverse();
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
    crate::commands::edit::indent_string_with(from, to, tabs, width)
}

/// The listing: a line per command with its keys, and the first line of
/// its documentation under it, filled with two spaces before each line.
/// With `all` (a prefix argument), Emacs lists functions as well as
/// commands and labels each one's documentation with its type, which for
/// noel's commands is always `Command`.
fn listing(ed: &Editor, mut entries: Vec<(String, CommandId)>, all: bool) -> String {
    entries.sort();
    let mut s = format!(
        "Type RET on {} to view its full documentation.\n\n",
        if all { "a type label" } else { "an entry" }
    );
    let label = if all { "  Command: " } else { "  " };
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
            "(not documented)".to_string()
        } else {
            crate::commands::help::strip_command_keys(ed, first)
        };
        // Filled to 77 columns (`emacs-lisp-docstring-fill-column`, 72 in
        // the oracle Emacs, plus 5), each line after the first indented to where
        // the first one's text starts.
        let filled = crate::commands::help::fill(&first, 77 - label.len());
        for (i, line) in filled.split('\n').enumerate() {
            if i == 0 {
                s.push_str(label);
            } else {
                s.push_str(&" ".repeat(label.len()));
            }
            s.push_str(line);
            s.push('\n');
        }
    }
    s
}

pub fn apropos_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    // noel has only commands, so a prefix argument doesn't change what
    // matches, only the prompt and the listing's layout.
    let subject = if arg.is_none() {
        "command"
    } else {
        "command or function"
    };
    let (pattern, quoted) = read_pattern(ed, subject)?;
    show(
        ed,
        Apropos {
            pattern,
            quoted,
            all: !arg.is_none(),
        },
    )
}

/// What an `*Apropos*` buffer lists, so that `g` can list it again
/// (`apropos--current`).
#[derive(Clone, Debug)]
pub struct Apropos {
    pattern: Pattern,
    /// The pattern as messages quote it.
    quoted: String,
    /// With a prefix argument: the layout that lists functions too.
    all: bool,
}

/// `apropos--revert-buffer` (`g` in `*Apropos*`): lists buffer `b`'s
/// commands again, asking first unless `noconfirm`; `None` if `b` isn't
/// such a listing.
pub fn revert(ed: &mut Editor, b: BufferId, noconfirm: bool) -> Option<CmdResult> {
    let a = ed.buf(b).apropos.clone()?;
    if !noconfirm {
        match ed.yes_or_no_p("Revert apropos buffer?") {
            Ok(true) => {}
            Ok(false) => return Some(Ok(())),
            Err(e) => return Some(Err(e)),
        }
    }
    Some(show(ed, a))
}

/// Lists the commands `a` matches in `*Apropos*`.
fn show(ed: &mut Editor, a: Apropos) -> CmdResult {
    let Apropos {
        pattern,
        quoted,
        all,
    } = &a;
    let entries = matching(ed, pattern)?;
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
    let text = listing(ed, entries, *all);
    let buf = ed.buf_mut(b);
    buf.apropos = Some(a.clone());
    buf.set_contents(&text);
    buf.text.set_modified(false);
    buf.text.set_read_only(true);
    buf.local
        .runtime
        .insert(SettingId::TruncateLines, Value::Bool(true));
    let (w, _) = crate::commands::windows::display_buffer(ed, b);
    ed.set_window_start(w, 0);
    ed.set_window_point(w, 0);
    if ed.get::<crate::settings::s::HelpWindowSelect>() {
        ed.select_window(w);
    }
    if let Some(m) = message {
        ed.message(m);
    }
    Ok(())
}

/// The line starts of the entries in `*Apropos*`: the lines after the
/// preamble that don't start with a space.
fn entry_starts(t: &noel_text::Text) -> Vec<usize> {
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
    // `apropos-next-label-button` from the start of the line: the first
    // entry whose name or first documentation line (where its label is)
    // is on this line or after it. So an entry's name line and first
    // documentation line show it, and the lines before the first entry
    // show that one, but a documentation line filled onto a second line
    // shows the next entry, or nothing after the last.
    let entry = entry_starts(t).into_iter().find(|&s| t.eol(s) + 1 >= bol);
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
