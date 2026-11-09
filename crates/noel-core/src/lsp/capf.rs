//! Completion at point, with eglot's completion function (design §27.7):
//! `C-M-i` asks the server, completes the symbol before point among its
//! answers with eglot's own style (`eglot--dumb-flex`), and shows several
//! in `*Completions*` while `completion-in-region-mode` is on. Choosing a
//! candidate applies its text edit and additional edits, as eglot's exit
//! function does.

use std::collections::HashMap;

use noel_lsp::types::{self, CompletionItem};
use noel_lsp::{Value, json};

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::command::{CmdError, CmdResult, PrefixArg};
use crate::editor::Editor;
use crate::settings::s;
use crate::window::WindowId;

/// A completion in progress.
#[derive(Clone, Debug)]
pub struct Session {
    pub buffer: BufferId,
    /// Where the symbol being completed starts.
    pub start: usize,
    /// Point, and the symbol's text, when the server answered: a text
    /// edit applies to the buffer as it was then.
    pub orig_pos: usize,
    pub bounds_string: String,
    pub items: Vec<CompletionItem>,
    /// Each item's candidate string, as eglot's proxies.
    pub proxies: Vec<String>,
    /// The answer is complete, so it can be reused while completing the
    /// same symbol (`eglot-cache-session-completions`).
    pub complete: bool,
    /// The candidates shown in `*Completions*`, as indices of `items`.
    pub shown: Vec<usize>,
    pub selected: Option<usize>,
    /// The `*Completions*` window, and whether it was made for this.
    pub window: Option<(WindowId, bool)>,
    /// `completion-in-region-mode` is on.
    pub in_region: bool,
}

/// The symbol at point's bounds, or point (`bounds-of-thing-at-point`).
fn bounds(ed: &Editor, b: BufferId, pt: usize) -> std::ops::Range<usize> {
    super::xref::symbol_at(ed, b, pt).map_or(pt..pt, |(_, r)| r)
}

/// `eglot--dumb-flex`: whether `pat`'s characters appear in `comp` in
/// order, case mattering unless `fold`.
fn dumb_flex(pat: &str, comp: &str, fold: bool) -> bool {
    let mut cs = comp.chars();
    'outer: for p in pat.chars() {
        for c in cs.by_ref() {
            let eq = if fold {
                c.to_lowercase().eq(p.to_lowercase())
            } else {
                c == p
            };
            if eq {
                continue 'outer;
            }
        }
        return false;
    }
    true
}

fn proxy_of(item: &CompletionItem) -> String {
    let insert = item.insert_text.as_deref().unwrap_or("");
    if item.insert_text_format == Some(2) || item.text_edit.is_some() || insert.is_empty() {
        item.label.trim_start().to_string()
    } else {
        insert.to_string()
    }
}

/// Asks the server for completions at point.
fn fetch(
    ed: &mut Editor,
    sid: super::ServerId,
    b: BufferId,
    range: std::ops::Range<usize>,
) -> Result<Session, CmdError> {
    let pt = ed.point();
    let mut params = super::position_params(ed, b, pt);
    params["context"] = json!({"triggerKind": 1});
    let v = super::request(ed, sid, "textDocument/completion", params)?;
    let complete = match &v {
        Value::Object(o) => o.get("isIncomplete").and_then(Value::as_bool) == Some(false),
        _ => false,
    };
    let items = types::completion_items(&v);
    let proxies = items.iter().map(proxy_of).collect();
    Ok(Session {
        buffer: b,
        start: range.start,
        orig_pos: pt,
        bounds_string: ed.buf(b).text.slice_string(range),
        items,
        proxies,
        complete,
        shown: Vec::new(),
        selected: None,
        window: None,
        in_region: false,
    })
}

/// `completion-at-point` (`C-M-i`) in a buffer a server manages.
pub fn complete(ed: &mut Editor) -> CmdResult {
    let b = ed.current;
    let Some(sid) = super::managing(ed, b) else {
        return Ok(());
    };
    if super::server_capable(ed, sid, &["completionProvider"]).is_none() {
        return Ok(());
    }
    let pt = ed.point();
    let range = bounds(ed, b, pt);
    // The answer for the same symbol is reused, as eglot's session cache.
    // eglot's session cache: the same symbol, from the same start, and
    // a complete answer.
    let reuse = ed
        .lsp
        .capf
        .as_ref()
        .is_some_and(|s| s.buffer == b && s.start == range.start && s.complete);
    let mut session = if reuse {
        ed.lsp.capf.take().unwrap()
    } else {
        hide(ed);
        fetch(ed, sid, b, range.clone())?
    };
    let pattern = ed.buf(b).text.slice_string(range.start..pt);
    let fold = false;
    let mut matches: Vec<usize> = (0..session.items.len())
        .filter(|&i| {
            let it = &session.items[i];
            let target = it.filter_text.as_deref().unwrap_or(&session.proxies[i]);
            !session.proxies[i].is_empty() && dumb_flex(&pattern, target, fold)
        })
        .collect();
    // `display-sort-function`: by sortText.
    matches.sort_by(|&x, &y| {
        let k = |i: usize| {
            session.items[i]
                .sort_text
                .clone()
                .unwrap_or_else(|| session.proxies[i].clone())
        };
        k(x).cmp(&k(y))
    });
    let current = ed.buf(b).text.slice_string(range.clone());
    match matches.len() {
        0 => {
            ed.lsp.capf = None;
            hide_window(ed, session.window);
            ed.ding();
            ed.message("No match");
            Ok(())
        }
        1 => {
            let i = matches[0];
            let proxy = session.proxies[i].clone();
            ed.lsp.capf = None;
            hide_window(ed, session.window);
            if proxy == current {
                ed.message("Complete, but not unique");
            } else {
                replace(ed, b, range, &proxy)?;
            }
            exit(ed, &session, i)
        }
        _ => {
            session.shown = matches;
            session.selected = None;
            session.in_region = true;
            show(ed, &mut session);
            ed.lsp.capf = Some(session);
            Ok(())
        }
    }
}

fn replace(ed: &mut Editor, b: BufferId, range: std::ops::Range<usize>, s: &str) -> CmdResult {
    let start = range.start;
    ed.buf_mut(b)
        .text
        .replace(range, s)
        .map_err(|e| ed.text_error(b, e))?;
    ed.buf_mut(b).text.set_point(start + s.len());
    Ok(())
}

/// Shows the session's candidates in `*Completions*`, with each one's
/// detail, or else its kind, after it (`:annotation-function`).
fn show(ed: &mut Editor, session: &mut Session) {
    let names: Vec<String> = session
        .shown
        .iter()
        .map(|&i| session.proxies[i].clone())
        .collect();
    let mut ann = HashMap::new();
    for &i in &session.shown {
        let it = &session.items[i];
        let a = it
            .detail
            .clone()
            .filter(|d| !d.is_empty())
            .or_else(|| types::kind_name(&COMPLETION_KIND_NAMES, it.kind).map(String::from));
        if let Some(a) = a {
            ann.insert(session.proxies[i].clone(), format!(" {a}"));
        }
    }
    let text = crate::minibuffer::completions_buffer_text(&names, &ann, ed.tree.width as usize);
    let cb = ed.get_buffer_create("*Completions*", BufferKind::Completions, Mode::Completions);
    ed.buf_mut(cb).set_contents(&text);
    ed.buf_mut(cb).text.set_read_only(true);
    let lines = text.lines().count();
    let w = match session.window {
        Some((w, made)) if ed.tree.contains(w) => (w, made),
        _ => crate::commands::windows::display_buffer_at_bottom(ed, cb, lines),
    };
    crate::commands::windows::fit_window_to_lines(ed, w.0, lines);
    ed.set_window_start(w.0, 0);
    ed.set_window_point(w.0, 0);
    session.window = Some(w);
    ed.needs_redisplay = true;
}

/// eglot's kind names, as `eglot--kind-names` has them.
const COMPLETION_KIND_NAMES: [&str; 25] = [
    "Text",
    "Method",
    "Function",
    "Constructor",
    "Field",
    "Variable",
    "Class",
    "Interface",
    "Module",
    "Property",
    "Unit",
    "Value",
    "Enum",
    "Keyword",
    "Snippet",
    "Color",
    "File",
    "Reference",
    "Folder",
    "EnumMember",
    "Constant",
    "Struct",
    "Event",
    "Operator",
    "TypeParameter",
];

fn hide_window(ed: &mut Editor, w: Option<(WindowId, bool)>) {
    let Some((w, made)) = w else { return };
    if !ed.tree.contains(w) {
        return;
    }
    if made && !ed.tree.is_single() {
        let min = ed.min_size();
        if ed.tree.delete(w, min).is_ok() {
            ed.free_window(w);
            if ed.selected == w {
                let first = ed.tree.leaves()[0];
                ed.select_window(first);
            }
        }
    } else {
        crate::commands::windows::quit_window_restore(ed, w);
    }
    ed.needs_redisplay = true;
}

/// Ends `completion-in-region-mode`, hiding `*Completions*`.
pub fn hide(ed: &mut Editor) {
    if let Some(s) = ed.lsp.capf.take() {
        hide_window(ed, s.window);
    }
}

/// Whether `completion-in-region-mode` is on for the current buffer.
pub fn in_region(ed: &Editor) -> bool {
    ed.lsp.capf.as_ref().is_some_and(|s| {
        s.in_region && (s.buffer == ed.current || ed.cur().kind == BufferKind::Completions)
    })
}

/// After a command: the mode ends once point is on another symbol, as
/// its predicate says, or after `C-g`.
pub fn post_command(ed: &mut Editor) {
    let Some(s) = &ed.lsp.capf else { return };
    if !s.in_region {
        return;
    }
    let (b, start) = (s.buffer, s.start);
    if ed.cur().kind == BufferKind::Completions {
        return;
    }
    let quit = ed.last_command == Some("keyboard-quit");
    let gone =
        !ed.buffers.contains_key(b) || ed.current != b || bounds(ed, b, ed.point()).start != start;
    if quit || gone {
        hide(ed);
    }
}

/// `minibuffer-next-completion` and `-previous-completion` in the
/// region: selects a candidate in `*Completions*`.
pub fn move_selection(ed: &mut Editor, delta: i64) {
    let Some(s) = &mut ed.lsp.capf else { return };
    let n = s.shown.len() as i64;
    if n == 0 {
        return;
    }
    let next = match s.selected {
        None if delta > 0 => 0,
        None => n - 1,
        Some(i) => (i as i64 + delta).rem_euclid(n),
    } as usize;
    s.selected = Some(next);
    let cand = s.proxies[s.shown[next]].clone();
    if let Some((w, _)) = s.window
        && ed.tree.contains(w)
    {
        let cb = ed.win(w).buffer;
        let text = ed.buf(cb).contents();
        if let Some(pos) = text
            .match_indices(cand.as_str())
            .map(|(i, _)| i)
            .find(|&i| i > 0 && matches!(text.as_bytes()[i - 1], b'\n' | b' '))
        {
            ed.set_window_point(w, pos);
        }
    }
    ed.needs_redisplay = true;
}

/// `minibuffer-choose-completion` in the region: the selected
/// candidate, if one is.
pub fn choose_selected(ed: &mut Editor) -> Result<bool, CmdError> {
    let Some(i) = ed
        .lsp
        .capf
        .as_ref()
        .and_then(|s| s.selected.map(|k| s.shown[k]))
    else {
        return Ok(false);
    };
    choose(ed, i)?;
    Ok(true)
}

/// `choose-completion` in `*Completions*` for the region: the candidate
/// at point there.
pub fn choose_at(ed: &mut Editor, line: &str, col: usize) -> CmdResult {
    let Some(s) = &ed.lsp.capf else { return Ok(()) };
    let found = s.shown.iter().copied().find(|&i| {
        let c = &s.proxies[i];
        line.match_indices(c.as_str()).any(|(k, _)| {
            k <= col && col <= k + c.len() && (k == 0 || line.as_bytes()[k - 1] == b' ')
        })
    });
    if let Some(i) = found {
        choose(ed, i)?;
    }
    Ok(())
}

/// Inserts item `i`'s candidate over the symbol, then runs the exit
/// function with `finished`.
fn choose(ed: &mut Editor, i: usize) -> CmdResult {
    let Some(s) = ed.lsp.capf.take() else {
        return Ok(());
    };
    hide_window(ed, s.window);
    let b = s.buffer;
    if !ed.buffers.contains_key(b) {
        return Ok(());
    }
    // Back in the buffer completed in.
    if ed.win(ed.selected).buffer != b
        && let Some(w) = ed.windows_showing(b).first().copied()
    {
        ed.select_window(w);
    }
    ed.current = b;
    let pt = ed.point();
    let end = bounds(ed, b, pt).end.max(pt);
    let proxy = s.proxies[i].clone();
    replace(ed, b, s.start..end, &proxy)?;
    exit(ed, &s, i)
}

/// eglot's `:exit-function`: resolves the item if it must, then applies
/// its text edit to the buffer as it was when the server answered, and
/// its additional edits; then tells the server.
fn exit(ed: &mut Editor, s: &Session, i: usize) -> CmdResult {
    let b = s.buffer;
    let Some(sid) = super::managing(ed, b) else {
        return Ok(());
    };
    let mut item = s.items[i].clone();
    if item.data.is_some()
        && super::server_capable(ed, sid, &["completionProvider", "resolveProvider"]).is_some()
    {
        let raw = serde_json::to_value(raw_item(&item)).unwrap_or_default();
        if let Ok(v) = super::request(ed, sid, "completionItem/resolve", raw)
            && let Ok(r) = serde_json::from_value::<CompletionItem>(v)
        {
            item = r;
        }
    }
    if let Some(edit) = item.edit() {
        // Back to the text as it was: the symbol before the answer.
        // `delete-region` takes its ends in either order.
        let pt = ed.point();
        let (from, to) = (s.orig_pos.min(pt), s.orig_pos.max(pt));
        let tail = s
            .bounds_string
            .get(
                s.orig_pos
                    .saturating_sub(s.start)
                    .min(s.bounds_string.len())..,
            )
            .unwrap_or("")
            .to_string();
        ed.buf_mut(b)
            .text
            .replace(from..to, &tail)
            .map_err(|e| ed.text_error(b, e))?;
        let range = if ed.get::<s::EglotCompletionReplaceSemantics>() {
            edit.replace
        } else {
            edit.insert
        };
        let r = super::range_of(ed, b, range);
        let start = r.start;
        ed.buf_mut(b)
            .text
            .replace(r, &edit.new_text)
            .map_err(|e| ed.text_error(b, e))?;
        ed.buf_mut(b).text.set_point(start + edit.new_text.len());
    }
    if let Some(more) = &item.additional_text_edits
        && !more.is_empty()
    {
        super::refactor::apply_text_edits(ed, b, more, None)?;
    }
    super::flush_changes(ed, b);
    Ok(())
}

/// An item back as JSON, for `completionItem/resolve`.
fn raw_item(item: &CompletionItem) -> Value {
    let mut v = json!({"label": item.label});
    let o = v.as_object_mut().unwrap();
    let mut put = |k: &str, x: Option<Value>| {
        if let Some(x) = x {
            o.insert(k.to_string(), x);
        }
    };
    put("kind", item.kind.map(|k| json!(k)));
    put("detail", item.detail.clone().map(Value::String));
    put("documentation", item.documentation.clone());
    put("sortText", item.sort_text.clone().map(Value::String));
    put("filterText", item.filter_text.clone().map(Value::String));
    put("insertText", item.insert_text.clone().map(Value::String));
    put(
        "insertTextFormat",
        item.insert_text_format.map(|k| json!(k)),
    );
    put("textEdit", item.text_edit.clone());
    put(
        "additionalTextEdits",
        item.additional_text_edits.as_ref().map(|e| {
            json!(
                e.iter()
                    .map(|t| json!({"range": t.range, "newText": t.new_text}))
                    .collect::<Vec<_>>()
            )
        }),
    );
    put("labelDetails", item.label_details.clone());
    put("command", item.command.clone());
    put("data", item.data.clone());
    v
}

pub fn commands() -> Vec<crate::command::CommandSpec> {
    vec![crate::cmd!(
        "complete-symbol",
        complete_symbol,
        crate::command::CmdFlags::NONE,
        "ARG",
        "Perform completion on the text around point.\nIn a buffer an LSP server manages, the server's completions."
    )]
}

/// `complete-symbol` (`C-M-i`): completion at point in a managed
/// buffer.
pub fn complete_symbol(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let _ = arg;
    if super::managing(ed, ed.current).is_some() {
        return complete(ed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flex() {
        assert!(!dumb_flex("fb", "fooBar", false));
        assert!(dumb_flex("fB", "fooBar", false));
        assert!(dumb_flex("", "x", false));
        assert!(dumb_flex("FB", "fooBar", true));
        assert!(!dumb_flex("xyz", "xy", false));
    }
}
