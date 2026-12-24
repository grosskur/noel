//! Cross-references, as xref finds them with eglot's backend (design
//! §27.4): `M-.`, `M-,`, `C-M-,`, `M-?`, `C-M-.`, `C-x 4 .` and `M-g .`,
//! a history of where they jumped from, and `*xref*`, whose keys are
//! xref's and which is a `next-error` source.

use std::path::PathBuf;
use std::time::Instant;

use noel_lsp::types::{self, Location};
use noel_lsp::{Value, json};
use noel_text::{ColumnUnit, Insertion, MarkerId};

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::minibuffer::HistKind;

use super::Listing;

/// One location found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    /// 1-based line, and the LSP range within the file.
    pub line: usize,
    pub range: types::Range,
    /// The line's text, and the match's byte range in it.
    pub summary: std::sync::Arc<str>,
    pub matched: std::ops::Range<usize>,
}

/// What `*xref*` shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Results {
    pub items: Vec<Item>,
    /// A project or Dired search already supplies the regexp for `r`.
    regexp: Option<String>,
    /// Start of each project/Dired hit in the listing, including shared rows.
    positions: Vec<usize>,
    /// A writable listing may have invalidated those byte offsets.
    tick: u64,
    /// The item on each line of the buffer.
    pub lines: Vec<Option<usize>>,
    /// The item `next-error` visited last.
    pub current: Option<usize>,
    /// The column unit the ranges count in.
    pub unit: ColumnUnitDef,
}

/// A [`ColumnUnit`] that has a default, for [`Results`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColumnUnitDef(pub Option<ColumnUnit>);

/// Where xref jumped from: `M-,` goes back, `C-M-,` forward again.
#[derive(Clone, Debug, Default)]
pub struct History {
    pub back: Vec<(BufferId, MarkerId)>,
    pub forward: Vec<(BufferId, MarkerId)>,
}

/// `xref-marker-ring-length`.
const HISTORY_MAX: usize = 16;

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "xref-find-definitions",
            find_definitions,
            CmdFlags::NONE,
            "IDENTIFIER",
            "Find the definition of the identifier at point.\nWith prefix argument or when there's no identifier at point, prompt for\nit. One definition is shown in the selected window, several in `*xref*'.\nUse \\[xref-go-back] to return back to where you invoked this command."
        ),
        cmd!(
            "xref-find-definitions-other-window",
            find_definitions_other_window,
            CmdFlags::NONE,
            "IDENTIFIER",
            "Like `xref-find-definitions' but switch to the other window."
        ),
        cmd!(
            "xref-find-references",
            find_references,
            CmdFlags::NONE,
            "IDENTIFIER",
            "Find references to the identifier at point, listed in `*xref*'.\nWith prefix argument, or if there's no identifier at point, prompt for it."
        ),
        cmd!(
            "xref-find-apropos",
            find_apropos,
            CmdFlags::NONE,
            "PATTERN",
            "Find all meaningful symbols that match PATTERN, as the language server\nfinds workspace symbols."
        ),
        cmd!(
            "xref-find-by-kind",
            find_by_kind,
            CmdFlags::NONE,
            "IDENTIFIER KIND",
            "Find some certain kind of definitions of the identifier at point:\nits declaration, implementations or type definition."
        ),
        cmd!(
            "xref-go-back",
            go_back,
            CmdFlags::NONE,
            "",
            "Go back to the previous position in xref history.\nTo undo, use \\[xref-go-forward]."
        ),
        cmd!(
            "xref-go-forward",
            go_forward,
            CmdFlags::NONE,
            "",
            "Go to the point where a previous \\[xref-go-back] was invoked."
        ),
        cmd!(
            "xref-next-line",
            next_line,
            CmdFlags::NONE,
            "",
            "Move to the next xref and display its source in the appropriate window."
        ),
        cmd!(
            "xref-prev-line",
            prev_line,
            CmdFlags::NONE,
            "",
            "Move to the previous xref and display its source in the appropriate window."
        ),
        cmd!(
            "xref-next-group",
            next_group,
            CmdFlags::NONE,
            "",
            "Move to the first item of the next xref group and display its source."
        ),
        cmd!(
            "xref-prev-group",
            prev_group,
            CmdFlags::NONE,
            "",
            "Move to the first item of the previous xref group and display its source."
        ),
        cmd!(
            "xref-goto-xref",
            goto_xref,
            CmdFlags::NONE,
            "&optional QUIT",
            "Jump to the xref on the current line and select its window."
        ),
        cmd!(
            "xref-quit-and-goto-xref",
            quit_and_goto_xref,
            CmdFlags::NONE,
            "",
            "Quit *xref* buffer, then jump to xref on current line."
        ),
        cmd!(
            "xref-show-location-at-point",
            show_location_at_point,
            CmdFlags::NONE,
            "",
            "Display the source of xref at point in the appropriate window, if any."
        ),
        cmd!(
            "xref-quit-and-pop-marker-stack",
            quit_and_pop,
            CmdFlags::NONE,
            "",
            "Quit *xref* buffer, then pop the xref marker stack."
        ),
        cmd!(
            "xref-query-replace-in-results",
            query_replace_in_results,
            CmdFlags::NONE,
            "FROM TO",
            "Perform interactive replacement of FROM with TO in the files of `*xref*'."
        ),
    ]
}

/// The symbol at point (`thing-at-point 'symbol`), and its range.
pub fn symbol_at(ed: &Editor, b: BufferId, pos: usize) -> Option<(String, std::ops::Range<usize>)> {
    let t = &ed.buf(b).text;
    let sym = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut start = pos;
    while let Some(c) = t.char_before(start)
        && sym(c)
    {
        start = t.prev_char_pos(start);
    }
    let mut end = pos;
    while let Some(c) = t.char_at(end)
        && sym(c)
    {
        end = t.next_char_pos(end);
    }
    (end > start).then(|| (t.slice_string(start..end), start..end))
}

/// The managed buffer's server, or the error noel gives where tags
/// tables would be used in Emacs.
fn backend(ed: &Editor) -> Result<super::ServerId, CmdError> {
    super::managing(ed, ed.current)
        .filter(|_| !super::stays_out_of(ed, "xref"))
        .ok_or_else(|| CmdError::user("No xref backend here (start one with M-x eglot)"))
}

/// The identifier a command acts on: the symbol at point, or one read
/// with `prompt` (`xref-read-identifier`), with a prefix argument or
/// none at point. `None` for point's own symbol.
fn read_identifier(ed: &mut Editor, prompt: &str) -> Result<(String, bool), CmdError> {
    let b = ed.current;
    let pt = ed.point();
    let def = symbol_at(ed, b, pt).map(|(s, _)| s);
    if ed.current_prefix_arg.is_none()
        && let Some(d) = def
    {
        return Ok((d, true));
    }
    let base = prompt.trim_end_matches([' ', ':']);
    let p = crate::minibuffer::format_prompt(base, def.as_deref());
    let s = ed.read_string(&p, def.as_deref(), HistKind::Minibuffer)?;
    let at_point = def.is_some_and(|d| d == s);
    Ok((s, at_point))
}

/// The line `line` of a file, from its buffer if one visits it.
fn file_line(ed: &Editor, path: &std::path::Path, line: usize) -> Option<String> {
    if let Some(b) = crate::files::find_file_buffer(ed, path) {
        let t = &ed.buf(b).text;
        if line >= t.line_count() {
            return None;
        }
        return Some(t.slice_string(t.line_start(line)..t.line_end(line)));
    }
    let text = std::fs::read_to_string(path).ok()?;
    text.split('\n').nth(line).map(String::from)
}

/// The byte offset of LSP column `col` in `line`.
fn byte_col(line: &str, col: usize, unit: ColumnUnit) -> usize {
    let mut n = 0;
    for (i, c) in line.char_indices() {
        if n >= col {
            return i;
        }
        n += match unit {
            ColumnUnit::Utf8 => c.len_utf8(),
            ColumnUnit::Utf16 => c.len_utf16(),
            ColumnUnit::Utf32 => 1,
        };
    }
    line.len()
}

/// Makes items of locations, as `eglot--xref-make-match` does, with the
/// line's text for a summary.
fn items(ed: &Editor, locs: Vec<Location>, unit: ColumnUnit) -> Vec<Item> {
    locs.into_iter()
        .filter_map(|l| {
            let path = noel_lsp::uri_to_path(&l.uri)?;
            let line = l.range.start.line as usize;
            let summary = file_line(ed, &path, line).unwrap_or_default();
            let a = byte_col(&summary, l.range.start.character as usize, unit);
            let e = if l.range.end.line == l.range.start.line {
                byte_col(&summary, l.range.end.character as usize, unit)
            } else {
                summary.len()
            };
            Some(Item {
                path,
                line: line + 1,
                range: l.range,
                summary: summary.into(),
                matched: a.min(e)..e.max(a),
            })
        })
        .collect()
}

fn symbol_locations(
    ed: &mut Editor,
    sid: super::ServerId,
    id: &str,
) -> Result<Vec<Location>, CmdError> {
    let v = super::request(ed, sid, "workspace/symbol", json!({"query": id}))?;
    let syms: Vec<types::SymbolInformation> = serde_json::from_value(v).unwrap_or_default();
    Ok(syms
        .into_iter()
        .filter(|s| s.name == id)
        .filter_map(|s| serde_json::from_value(s.location).ok())
        .collect())
}

/// Asks the server for the locations of `method` at point, or for a
/// typed identifier, its workspace symbols' locations.
fn locations(
    ed: &mut Editor,
    method: &str,
    capability: &str,
    id: &str,
    at_point: bool,
    extra: Value,
) -> Result<Vec<Location>, CmdError> {
    let sid = backend(ed)?;
    if !at_point {
        return symbol_locations(ed, sid, id);
    }
    if super::server_capable(ed, sid, &[capability]).is_none() {
        return Err(CmdError::user(format!(
            "[eglot] Unsupported or ignored LSP capability ‘:{capability}’"
        )));
    }
    let b = ed.current;
    let pt = ed.point();
    let mut params = super::position_params(ed, b, pt);
    if let (Some(p), Some(e)) = (params.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            p.insert(k.clone(), v.clone());
        }
    }
    let v = super::request(ed, sid, method, params)?;
    Ok(types::locations(&v))
}

/// Pushes where point is onto the history, and the mark
/// (`xref--push-markers`); going on from there forgets the way forward.
fn push_marker(ed: &mut Editor) {
    let b = ed.current;
    let pt = ed.point();
    if !ed.region_active() {
        ed.push_mark(pt, true, false);
    }
    let m = ed.buf_mut(b).text.add_marker(pt, Insertion::StayBefore);
    let h = &mut ed.lsp.xref_history;
    let forward = std::mem::take(&mut h.forward);
    h.back.push((b, m));
    let drop = h.back.len().saturating_sub(HISTORY_MAX);
    let dropped: Vec<_> = h.back.drain(..drop).collect();
    for (b, m) in forward.into_iter().chain(dropped) {
        if let Some(buf) = ed.buffers.get_mut(b) {
            buf.text.remove_marker(m);
        }
    }
}

/// The markers the history holds in buffer `b`.
pub fn markers(ed: &Editor, b: BufferId) -> Vec<MarkerId> {
    let h = &ed.lsp.xref_history;
    h.back
        .iter()
        .chain(&h.forward)
        .filter(|(x, _)| *x == b)
        .map(|(_, m)| *m)
        .collect()
}

/// A buffer is being killed: its places stay in the history, as dead
/// markers do in xref's, so going back to one fails with `The marked
/// buffer has been deleted`; the markers themselves go with the text.
pub fn killed(ed: &mut Editor, b: BufferId) {
    for m in markers(ed, b) {
        ed.buf_mut(b).text.remove_marker(m);
    }
}

/// How a location is displayed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Display {
    /// In the selected window (`switch-to-buffer`).
    Selected,
    /// In another window, selecting it (`pop-to-buffer`).
    Other,
    /// In another window, keeping the selected one.
    Show,
}

/// Goes to an item's location (`xref-pop-to-location`), then recenters
/// and highlights the match until the next command, as
/// `xref-after-jump-hook` does on a terminal.
fn goto_item(ed: &mut Editor, it: &Item, how: Display, unit: ColumnUnit) -> CmdResult {
    let b = crate::files::find_file_noselect(ed, &it.path)?;
    let w = match how {
        Display::Selected => {
            crate::commands::buffers::switch_to_buffer_in_selected(ed, b);
            ed.selected
        }
        Display::Other => {
            let w = crate::commands::windows::pop_to_buffer_other_window(ed, b);
            ed.select_window(w);
            w
        }
        Display::Show => crate::commands::windows::pop_to_buffer_other_window(ed, b),
    };
    // Columns belong to the producer of the results. The target may
    // have started a server with a different encoding in the meantime.
    let t = &ed.buf(b).text;
    let start = t.from_lsp_position(
        it.range.start.line as usize,
        it.range.start.character as usize,
        unit,
    );
    let end = t.from_lsp_position(
        it.range.end.line as usize,
        it.range.end.character as usize,
        unit,
    );
    ed.set_window_point(w, start);
    if w == ed.selected {
        ed.current = b;
        ed.buf_mut(b).text.set_point(start);
        crate::commands::scroll::recenter(ed, None);
    }
    // xref-pulse-momentarily: the match, or the line from its
    // indentation.
    let t = &ed.buf(b).text;
    let range = if end > start && t.line_of(end) == t.line_of(start) {
        start..end
    } else {
        let bol = t.bol(start);
        let mut i = bol;
        while t.char_at(i).is_some_and(|c| c == ' ' || c == '\t') {
            i = t.next_char_pos(i);
        }
        let eol = t.eol(start);
        if i == eol {
            bol..(eol + 1).min(t.len())
        } else {
            i..eol
        }
    };
    ed.next_error_highlight = Some(crate::compile::Highlight {
        buffer: b,
        range,
        until: Instant::now() + std::time::Duration::from_secs(3600),
    });
    ed.needs_redisplay = true;
    Ok(())
}

/// Project searches use byte columns and always present a listing,
/// including for a single occurrence.
pub(crate) fn show_project_matches(ed: &mut Editor, items: Vec<Item>, pattern: &str) -> CmdResult {
    push_marker(ed);
    show_buffer(ed, items, ColumnUnit::Utf8, Some(pattern))?;
    ed.next_error_last_buffer = Some(ed.current);
    Ok(())
}

/// Shows several items in `*xref*`, grouped by file, as
/// `xref--show-xref-buffer` does, and selects its window.
fn show_buffer(
    ed: &mut Editor,
    items: Vec<Item>,
    unit: ColumnUnit,
    regexp: Option<&str>,
) -> CmdResult {
    // `xref-file-name-display`'s `project-relative`: relative to the
    // `project-current`'s root, if there is a project; else absolute.
    let dir = ed.cur().default_directory.clone();
    let root = crate::commands::project::git_root(&dir);
    let xb = ed.get_buffer_create("*xref*", BufferKind::Special, Mode::Xref);
    let mut text = String::new();
    let mut lines: Vec<Option<usize>> = Vec::new();
    let mut positions = Vec::new();
    let mut props: Vec<(std::ops::Range<usize>, crate::buffer::FaceList)> = Vec::new();
    // Groups in order of first appearance, as xref--alistify keeps them.
    let mut groups: Vec<(PathBuf, Vec<usize>)> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        match groups.iter_mut().find(|(p, _)| *p == it.path) {
            Some((_, v)) => v.push(i),
            None => groups.push((it.path.clone(), vec![i])),
        }
    }
    let face = |f: &'static str| -> crate::buffer::FaceList { smallvec::smallvec![f] };
    for (path, idx) in &groups {
        let name = match root.as_ref().and_then(|r| path.strip_prefix(r).ok()) {
            Some(rel) => rel.display().to_string(),
            None => path.display().to_string(),
        };
        let s = text.len();
        text.push_str(&name);
        text.push('\n');
        props.push((s..text.len(), face("xref-file-header")));
        lines.push(None);
        let max = idx.iter().map(|&i| items[i].line).max().unwrap_or(1);
        let w = max.to_string().len();
        let mut prev = None;
        let mut base = 0;
        for &i in idx {
            let it = &items[i];
            if regexp.is_some() {
                positions.push(if prev == Some(it.line) {
                    base + it.matched.start
                } else {
                    text.len()
                });
            }
            // Several matches on one line go together on it.
            if prev == Some(it.line) {
                if !it.matched.is_empty() && it.matched.end <= it.summary.len() {
                    props.push((
                        base + it.matched.start..base + it.matched.end,
                        face("xref-match"),
                    ));
                }
                continue;
            }
            let s = text.len();
            text.push_str(&format!("{:>w$}", it.line));
            props.push((s..text.len(), face("xref-line-number")));
            let s = text.len();
            text.push(':');
            props.push((s..text.len(), face("shadow")));
            base = text.len();
            text.push_str(&it.summary);
            if !it.matched.is_empty() && it.matched.end <= it.summary.len() {
                props.push((
                    base + it.matched.start..base + it.matched.end,
                    face("xref-match"),
                ));
            }
            text.push('\n');
            lines.push(Some(i));
            prev = Some(it.line);
        }
    }
    let n = items.len();
    {
        let buf = ed.buf_mut(xb);
        buf.set_contents(&text);
        buf.text.set_read_only(true);
        buf.text.set_undo_enabled(false);
        buf.props = props;
        buf.mode_line_process = vec![
            (" [".into(), None),
            (n.to_string(), Some("compilation-info")),
            ("]".into(), None),
        ];
        buf.lsp_listing = Some(Listing::Xref(Results {
            items,
            regexp: regexp.map(str::to_owned),
            positions,
            tick: buf.text.tick(),
            lines,
            current: None,
            unit: ColumnUnitDef(Some(unit)),
        }));
        buf.text.set_point(0);
    }
    let w = crate::commands::windows::pop_to_buffer_other_window(ed, xb);
    ed.select_window(w);
    ed.set_window_point(w, 0);
    ed.current = xb;
    ed.set_point(0);
    Ok(())
}

/// `xref--find-definitions`: one definition is jumped to, several are
/// listed.
fn definitions(ed: &mut Editor, how: Display) -> CmdResult {
    let (id, at_point) = read_identifier(ed, "Find definitions of: ")?;
    let locs = locations(
        ed,
        "textDocument/definition",
        "definitionProvider",
        &id,
        at_point,
        json!({}),
    )?;
    let unit = super::unit_of(ed, ed.current);
    show_definitions(ed, &id, locs, how, unit)
}

fn show_definitions(
    ed: &mut Editor,
    id: &str,
    locs: Vec<Location>,
    how: Display,
    unit: ColumnUnit,
) -> CmdResult {
    let found = items(ed, locs, unit);
    if found.is_empty() {
        return Err(CmdError::user(format!("No definitions found for: {id}")));
    }
    push_marker(ed);
    if found.len() == 1 {
        goto_item(ed, &found[0], how, unit)
    } else {
        show_buffer(ed, found, unit, None)
    }
}

/// Ask the block language's project server about just the fenced
/// source. Its temporary document exists only on the server. Map
/// locations in it back to the Markdown buffer before recording xref
/// history, so neither a jump nor a return ever visits a scratch file.
pub(crate) fn block_definition(
    ed: &mut Editor,
    lang: noel_syntax::Lang,
    code: std::ops::Range<usize>,
) -> CmdResult {
    let b = ed.current;
    let root = super::project_root(ed, b);
    let Some(server) = ed
        .lsp
        .servers
        .values()
        .find(|s| {
            s.root == root && s.contact.langs.contains(&lang) && s.state == super::State::Running
        })
        .filter(|_| !super::stays_out_of(ed, "xref"))
    else {
        return Err(CmdError::user(
            "No Xref backend.  Try ‘M-x eglot’, ‘M-x visit-tags-table’, or ‘M-x etags-regen-mode’.",
        ));
    };
    let (sid, unit) = (server.id, server.unit);
    let (id, at_point) = read_identifier(ed, "Find definitions of: ")?;
    if !at_point {
        let locs = symbol_locations(ed, sid, &id)?;
        return show_definitions(ed, &id, locs, Display::Selected, unit);
    }
    if super::server_capable(ed, sid, &["definitionProvider"]).is_none() {
        return Err(CmdError::user(
            "[eglot] Unsupported or ignored LSP capability ‘:definitionProvider’",
        ));
    }
    let suffix = lang
        .info()
        .files
        .iter()
        .find_map(|p| p.strip_prefix("*."))
        .unwrap_or(lang.info().name);
    let path = ed.buf(b).default_directory.join(format!(
        "noel-block-{}-{}.{}",
        std::process::id(),
        code.start,
        suffix
    ));
    let uri = noel_lsp::path_to_uri(&path);
    let language = super::programs::language_id(lang, Mode::Lang(lang).command());
    let source = ed.buf(b).text.slice_string(code.clone());
    let block = noel_text::Text::from_str(&source);
    let (line, character) = block.lsp_position(ed.point() - code.start, unit);
    super::notify(
        ed,
        sid,
        "textDocument/didOpen",
        json!({"textDocument": {
            "uri": uri, "languageId": language, "version": 0, "text": source
        }}),
    );
    let reply = super::request(
        ed,
        sid,
        "textDocument/definition",
        json!({
            "textDocument": {"uri": uri}, "position": {"line": line, "character": character}
        }),
    );
    super::notify(
        ed,
        sid,
        "textDocument/didClose",
        json!({"textDocument": {"uri": uri}}),
    );
    let mut locs = types::locations(&reply?);
    let host = ed.buf(b);
    let absolute = |p: types::Position| {
        code.start + block.from_lsp_position(p.line as usize, p.character as usize, unit)
    };
    if locs.len() == 1 && locs[0].uri == uri && host.file.is_none() {
        let destination = absolute(locs[0].range.start);
        push_marker(ed);
        ed.set_point(destination);
        return Ok(());
    }
    for loc in locs.iter_mut().filter(|l| l.uri == uri) {
        let Some(file) = &host.file else {
            return Err(CmdError::user("Buffer is not visiting a file"));
        };
        loc.uri = noel_lsp::path_to_uri(&file.path);
        for p in [&mut loc.range.start, &mut loc.range.end] {
            let (line, character) = host.text.lsp_position(absolute(*p), unit);
            *p = types::Position {
                line: line as u32,
                character: character as u32,
            };
        }
    }
    show_definitions(ed, &id, locs, Display::Selected, unit)
}

pub fn find_definitions(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    definitions(ed, Display::Selected)
}

pub fn find_definitions_other_window(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    definitions(ed, Display::Other)
}

pub fn find_references(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let (id, at_point) = read_identifier(ed, "Find references of: ")?;
    let locs = locations(
        ed,
        "textDocument/references",
        "referencesProvider",
        &id,
        at_point,
        json!({"context": {"includeDeclaration": true}}),
    )?;
    let unit = super::unit_of(ed, ed.current);
    let found = items(ed, locs, unit);
    if found.is_empty() {
        return Err(CmdError::user(format!("No references found for: {id}")));
    }
    push_marker(ed);
    show_buffer(ed, found, unit, None)
}

pub fn find_apropos(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let sid = backend(ed)?;
    let pattern = ed.read_string(
        "Search for pattern (word list or regexp): ",
        None,
        HistKind::Minibuffer,
    )?;
    if pattern.trim().is_empty() {
        return Err(CmdError::user("No word list given"));
    }
    let v = super::request(ed, sid, "workspace/symbol", json!({"query": pattern}))?;
    let syms: Vec<types::SymbolInformation> = serde_json::from_value(v).unwrap_or_default();
    let locs: Vec<Location> = syms
        .into_iter()
        .filter_map(|s| serde_json::from_value(s.location).ok())
        .collect();
    let unit = super::unit_of(ed, ed.current);
    let found = items(ed, locs, unit);
    if found.is_empty() {
        return Err(CmdError::user(format!("No apropos found for: {pattern}")));
    }
    push_marker(ed);
    show_buffer(ed, found, unit, None)
}

pub fn find_by_kind(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let sid = backend(ed)?;
    let kinds = [
        (
            "declarationProvider",
            "declaration",
            'd',
            "textDocument/declaration",
        ),
        (
            "implementationProvider",
            "implementation",
            'i',
            "textDocument/implementation",
        ),
        (
            "typeDefinitionProvider",
            "type definition",
            't',
            "textDocument/typeDefinition",
        ),
    ];
    let have: Vec<_> = kinds
        .iter()
        .filter(|(cap, ..)| super::server_capable(ed, sid, &[cap]).is_some())
        .collect();
    if have.is_empty() {
        return Err(CmdError::user("Xref kinds not supported by the backend"));
    }
    let choices: Vec<(char, &str, &str)> = have.iter().map(|(_, n, k, _)| (*k, *n, "")).collect();
    let key = ed.read_multiple_choice("Find by kind", &choices)?;
    let Some((cap, name, _, method)) = have.iter().find(|(_, _, k, _)| Some(*k) == key) else {
        return Err(CmdError::user("Have to choose the kind"));
    };
    let (id, at_point) = read_identifier(ed, &format!("Find {name} of: "))?;
    let locs = locations(ed, method, cap, &id, at_point, json!({}))?;
    let unit = super::unit_of(ed, ed.current);
    let found = items(ed, locs, unit);
    if found.is_empty() {
        return Err(CmdError::user(format!("No {name} found for: {id}")));
    }
    push_marker(ed);
    if found.len() == 1 {
        goto_item(ed, &found[0], Display::Selected, unit)
    } else {
        show_buffer(ed, found, unit, None)
    }
}

/// Goes to a history entry, which leaves the history.
fn go_to_marker(ed: &mut Editor, b: BufferId, m: MarkerId) -> CmdResult {
    if !ed.buffers.contains_key(b) {
        return Err(CmdError::user("The marked buffer has been deleted"));
    }
    let pos = ed.buf(b).text.marker_pos(m);
    ed.buf_mut(b).text.remove_marker(m);
    crate::commands::buffers::switch_to_buffer_in_selected(ed, b);
    ed.current = b;
    ed.set_point(pos);
    Ok(())
}

pub fn go_back(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let Some((b, m)) = ed.lsp.xref_history.back.pop() else {
        return Err(CmdError::user("At start of xref history"));
    };
    let here = ed.current;
    let pt = ed.point();
    let fm = ed.buf_mut(here).text.add_marker(pt, Insertion::StayBefore);
    ed.lsp.xref_history.forward.push((here, fm));
    go_to_marker(ed, b, m)?;
    // `xref-after-return-hook`: the line is highlighted.
    let t = &ed.buf(b).text;
    let pt = ed.point();
    let (bol, eol) = (t.bol(pt), t.eol(pt));
    ed.next_error_highlight = Some(crate::compile::Highlight {
        buffer: b,
        range: bol..eol,
        until: Instant::now() + std::time::Duration::from_secs(3600),
    });
    Ok(())
}

pub fn go_forward(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let Some((b, m)) = ed.lsp.xref_history.forward.pop() else {
        return Err(CmdError::user("At end of xref history"));
    };
    let here = ed.current;
    let pt = ed.point();
    let bm = ed.buf_mut(here).text.add_marker(pt, Insertion::StayBefore);
    ed.lsp.xref_history.back.push((here, bm));
    go_to_marker(ed, b, m)
}

// ----------------------------------------------------------------
// In `*xref*`.

fn results(ed: &Editor, b: BufferId) -> Option<&Results> {
    match &ed.buf(b).lsp_listing {
        Some(Listing::Xref(r)) => Some(r),
        _ => None,
    }
}

/// The item on the line at `pos` of `*xref*`.
fn item_at(ed: &Editor, b: BufferId, pos: usize) -> Option<usize> {
    let r = results(ed, b)?;
    let line = ed.buf(b).text.line_of(pos);
    let first = r.lines.get(line).copied().flatten()?;
    Some(if r.regexp.is_some() {
        if r.tick != ed.buf(b).text.tick() {
            return None;
        }
        r.positions.partition_point(|&p| p <= pos).saturating_sub(1)
    } else {
        first
    })
}

fn unit_in(ed: &Editor, b: BufferId) -> ColumnUnit {
    results(ed, b)
        .and_then(|r| r.unit.0)
        .unwrap_or(ColumnUnit::Utf16)
}

/// Moves point `n` items on in `*xref*`, or to the first item of the
/// next or previous group with `group`, then shows the item.
fn move_lines(ed: &mut Editor, n: i64, group: bool) -> CmdResult {
    let b = ed.current;
    let Some(r) = results(ed, b) else {
        return Err(CmdError::user("Not in an xref buffer"));
    };
    let lines = r.lines.clone();
    let cur = ed.buf(b).text.line_of(ed.point());
    let none = || {
        CmdError::user(if n > 0 {
            "No next xref"
        } else {
            "No previous xref"
        })
    };
    let first_item_after = |h: usize| (h + 1..lines.len()).find(|&l| lines[l].is_some());
    if r.regexp.is_some() && r.tick != ed.cur().text.tick() {
        return Err(CmdError::user("Search results changed"));
    }
    if !group && r.regexp.is_some() {
        let pt = ed.point();
        let i = if n > 0 {
            r.positions.partition_point(|&p| p <= pt)
        } else {
            r.positions
                .partition_point(|&p| p < pt)
                .checked_sub(1)
                .ok_or_else(none)?
        };
        let pos = *r.positions.get(i).ok_or_else(none)?;
        ed.set_point(pos);
        return show_location_at_point(ed, PrefixArg::None);
    }
    let target = if group {
        let headers: Vec<usize> = (0..lines.len()).filter(|&l| lines[l].is_none()).collect();
        let h = if n > 0 {
            headers.iter().copied().find(|&h| h > cur)
        } else {
            let mine = headers.iter().rposition(|&h| h <= cur);
            mine.and_then(|i| i.checked_sub(1)).map(|i| headers[i])
        };
        h.and_then(first_item_after).ok_or_else(none)?
    } else {
        let mut l = cur as i64;
        let mut left = n.abs();
        while left > 0 {
            l += n.signum();
            if l < 0 || l as usize >= lines.len() {
                return Err(none());
            }
            if lines[l as usize].is_some() {
                left -= 1;
            }
        }
        l as usize
    };
    let pos = ed.buf(b).text.line_start(target);
    ed.set_point(pos);
    show_location_at_point(ed, PrefixArg::None)
}

pub fn next_line(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    move_lines(ed, 1, false)
}

pub fn prev_line(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    move_lines(ed, -1, false)
}

pub fn next_group(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    move_lines(ed, 1, true)
}

pub fn prev_group(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    move_lines(ed, -1, true)
}

fn item(ed: &Editor, b: BufferId, i: usize) -> Item {
    results(ed, b).unwrap().items[i].clone()
}

pub fn goto_xref(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    let i =
        item_at(ed, b, ed.point()).ok_or_else(|| CmdError::user("Choose a reference to visit"))?;
    let it = item(ed, b, i);
    let unit = unit_in(ed, b);
    goto_item(ed, &it, Display::Other, unit)
}

pub fn quit_and_goto_xref(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    let i =
        item_at(ed, b, ed.point()).ok_or_else(|| CmdError::user("Choose a reference to visit"))?;
    let it = item(ed, b, i);
    let unit = unit_in(ed, b);
    let w = ed.selected;
    crate::commands::windows::quit_window_restore(ed, w);
    ed.current = ed.win(ed.selected).buffer;
    goto_item(ed, &it, Display::Selected, unit)
}

pub fn show_location_at_point(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    let Some(i) = item_at(ed, b, ed.point()) else {
        return Ok(());
    };
    let it = item(ed, b, i);
    let unit = unit_in(ed, b);
    goto_item(ed, &it, Display::Show, unit)
}

pub fn quit_and_pop(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let w = ed.selected;
    crate::commands::windows::quit_window_restore(ed, w);
    ed.current = ed.win(ed.selected).buffer;
    go_back(ed, arg)
}

/// `xref--next-error-function`: the item `n` items after the line point
/// is on in `*xref*`, or before it; from the start with `reset`.
pub fn next_error(ed: &mut Editor, xb: BufferId, n: i64, reset: bool, select: bool) -> CmdResult {
    let Some(r) = results(ed, xb).cloned() else {
        return Err(CmdError::user("No buffers contain error message locations"));
    };
    let here = if reset {
        None
    } else {
        Some(ed.buf(xb).text.line_of(ed.buf(xb).point()))
    };
    let item_lines: Vec<usize> = (0..r.lines.len())
        .filter(|&l| r.lines[l].is_some())
        .collect();
    let target = if n >= 0 {
        let after: Vec<usize> = item_lines
            .iter()
            .copied()
            .filter(|&l| here.is_none_or(|h| l > h))
            .collect();
        match n {
            0 => here.filter(|&h| r.lines.get(h).is_some_and(Option::is_some)),
            n => after.get(n as usize - 1).copied(),
        }
    } else {
        item_lines
            .iter()
            .copied()
            .filter(|&l| here.is_some_and(|h| l < h))
            .rev()
            .nth((-n) as usize - 1)
    };
    let Some(line) = target else {
        return Err(CmdError::user(if n < 0 {
            "No previous xref"
        } else {
            "No next xref"
        }));
    };
    let i = r.lines[line].unwrap();
    if let Some(Listing::Xref(r)) = &mut ed.buf_mut(xb).lsp_listing {
        r.current = Some(i);
    }
    let pos = ed.buf(xb).text.line_start(line);
    ed.buf_mut(xb).text.set_point(pos);
    for w in ed.windows_showing(xb) {
        ed.set_window_point(w, pos);
    }
    let it = r.items[i].clone();
    let unit = r.unit.0.unwrap_or(ColumnUnit::Utf16);
    goto_item(
        ed,
        &it,
        if select {
            Display::Other
        } else {
            Display::Show
        },
        unit,
    )
}

/// `r` in `*xref*`: run `query-replace-regexp` across the files listed in
/// the current `*xref*` buffer (design §27.11).
pub fn query_replace_in_results(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if let Some(r) = results(ed, ed.current)
        && let Some(from) = r.regexp.clone()
    {
        if r.tick != ed.cur().text.tick() {
            return Err(CmdError::user("Search results changed"));
        }
        let start = r.positions.partition_point(|&p| p <= ed.point());
        let to = ed.read_string(
            "Query-replace all matches with: ",
            None,
            HistKind::QueryReplace,
        )?;
        return crate::commands::fileloop::replace_search_results(ed, from, to, start);
    }
    let files: Vec<PathBuf> = match &ed.cur().lsp_listing {
        Some(Listing::Xref(r)) => {
            let mut seen = Vec::new();
            for it in &r.items {
                if !seen.contains(&it.path) {
                    seen.push(it.path.clone());
                }
            }
            seen
        }
        _ => return Err(CmdError::user("Not in an *xref* buffer")),
    };
    if files.is_empty() {
        return Err(CmdError::user("No xref results"));
    }
    let from = ed.read_string(
        "Query replace regexp in matches: ",
        None,
        HistKind::QueryReplace,
    )?;
    if from.is_empty() {
        return Err(CmdError::user("Empty search pattern"));
    }
    let to = ed.read_string(
        &format!("Query replace regexp {from} with: "),
        None,
        HistKind::QueryReplace,
    )?;
    crate::commands::fileloop::replace(ed, from, to, files)
}
