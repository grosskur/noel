//! Diagnostics, as flymake shows eglot's (design §27.5): faces over their
//! ranges, a mark in the left margin of the line each starts on, counts
//! in the mode line, `flymake-goto-next-error` and `-prev-error`, and the
//! listings in `*Flymake diagnostics for ...*`, through which they reach
//! `next-error`.

use std::ops::Range;
use std::path::PathBuf;

use noel_lsp::types::{self, Severity, TAG_DEPRECATED, TAG_UNNECESSARY};

use crate::buffer::{Buffer, BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::settings::s;

use super::{Listing, ServerId};

/// flymake's diagnostic types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Note,
    Warning,
    Error,
}

impl Kind {
    fn of(s: Severity) -> Kind {
        match s {
            Severity::Error => Kind::Error,
            Severity::Warning => Kind::Warning,
            _ => Kind::Note,
        }
    }

    pub fn face(self) -> &'static str {
        match self {
            Kind::Error => "flymake-error",
            Kind::Warning => "flymake-warning",
            Kind::Note => "flymake-note",
        }
    }

    /// The face of its margin mark and its count in the mode line.
    pub fn mode_line_face(self) -> &'static str {
        match self {
            Kind::Error => "compilation-error",
            Kind::Warning => "compilation-warning",
            Kind::Note => "compilation-info",
        }
    }

    /// `flymake-margin-indicators-string`.
    pub fn margin(self) -> &'static str {
        match self {
            Kind::Error => "‼",
            Kind::Warning | Kind::Note => "!",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Error => "error",
            Kind::Warning => "warning",
            Kind::Note => "note",
        }
    }
}

/// A server may publish one set of diagnostics and offer another
/// through textDocument/diagnostic. Each full report only replaces
/// the channel that sent it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Report {
    Push,
    Pull,
    Both,
}

/// One diagnostic in a buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    report: Report,
    pub range: Range<usize>,
    pub kind: Kind,
    pub origin: Option<String>,
    pub code: Option<String>,
    pub message: String,
    pub tags: Vec<u8>,
}

impl Diag {
    /// `flymake-diagnostic-text` with `(origin code oneliner)`, the
    /// echo area's parts, or `(origin code message)`.
    pub fn text(&self, oneliner: bool) -> String {
        diagnostic_text(
            self.origin.as_deref(),
            self.code.as_deref(),
            &self.message,
            oneliner,
        )
    }

    /// The faces over its text: its type's, or those of its tags, which
    /// eglot puts in their place.
    pub fn faces(&self) -> Vec<&'static str> {
        let mut tags = Vec::new();
        if self.tags.contains(&TAG_UNNECESSARY) {
            tags.push("eglot-diagnostic-tag-unnecessary-face");
        }
        if self.tags.contains(&TAG_DEPRECATED) {
            tags.push("eglot-diagnostic-tag-deprecated-face");
        }
        if tags.is_empty() {
            vec![self.kind.face()]
        } else {
            tags
        }
    }
}

/// `flymake-diagnostic-text`: each part after the first follows a space,
/// even when the part before was empty, and the message follows a colon
/// when an origin or code came before.
pub fn diagnostic_text(
    origin: Option<&str>,
    code: Option<&str>,
    message: &str,
    oneliner: bool,
) -> String {
    let msg = if oneliner {
        message.split('\n').next().unwrap_or("")
    } else {
        message
    };
    let mut out = String::new();
    if let Some(o) = origin {
        out.push_str(o);
    }
    out.push(' ');
    if let Some(c) = code {
        out.push('[');
        out.push_str(c);
        out.push(']');
    }
    if origin.is_some() || code.is_some() {
        out.push(':');
    }
    out.push(' ');
    out.push_str(msg);
    out
}

/// A buffer's diagnostics.
#[derive(Clone, Debug, Default)]
pub struct Diagnostics {
    /// The server has reported (until then the mode line says `Wait`).
    pub reported: bool,
    /// Sorted by start.
    pub list: Vec<Diag>,
    /// The text tick the ranges are for; edits since move them.
    pub tick: u64,
    /// Last `resultId` returned by `textDocument/diagnostic` (pull diagnostics).
    pub result_id: Option<String>,
}

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "flymake-goto-next-error",
            goto_next_error,
            CmdFlags::NONE,
            "&optional N FILTER INTERACTIVE",
            "Go to the Nth next Flymake diagnostic.\nWith a prefix argument, skip any diagnostics with a severity less than\n`:warning'. Goes on from the top past the last (`flymake-wrap-around')."
        ),
        cmd!(
            "flymake-goto-prev-error",
            goto_prev_error,
            CmdFlags::NONE,
            "&optional N FILTER INTERACTIVE",
            "Go to the Nth previous Flymake diagnostic.\nWith a prefix argument, skip any diagnostics with a severity less than\n`:warning'."
        ),
        cmd!(
            "flymake-show-buffer-diagnostics",
            show_buffer_diagnostics,
            CmdFlags::NONE,
            "",
            "Show a listing of the current buffer's Flymake diagnostics."
        ),
        cmd!(
            "flymake-show-project-diagnostics",
            show_project_diagnostics,
            CmdFlags::NONE,
            "",
            "Show a listing of the Flymake diagnostics of the current project."
        ),
        cmd!(
            "flymake-goto-diagnostic",
            goto_diagnostic,
            CmdFlags::NONE,
            "POS",
            "Go to the diagnostic on the line at point, from a Flymake listing."
        ),
        cmd!(
            "flymake-show-diagnostic",
            show_diagnostic,
            CmdFlags::NONE,
            "POS &optional OTHER-WINDOW",
            "Show the source of the diagnostic on the line at point, from a\nFlymake listing, keeping the listing selected."
        ),
    ]
}

/// Whether `next-error` goes through buffer `b`'s own diagnostics, its
/// `next-error-function` being `flymake-goto-next-error`.
pub fn next_error_here(ed: &Editor, b: BufferId) -> bool {
    ed.buffers.get(b).is_some_and(|x| x.lsp.is_some())
        && ed.get_in::<s::NextErrorFunction>(b) == "flymake-goto-next-error"
}

/// Whether flymake is on in buffer `b`.
pub fn on(ed: &Editor, b: BufferId) -> bool {
    ed.buf(b).lsp.is_some() && !super::stays_out_of(ed, "flymake")
}

/// A buffer became managed: flymake starts, waiting for a report.
pub fn managed(ed: &mut Editor, b: BufferId) {
    let tick = ed.buf(b).text.tick();
    if let Some(m) = &mut ed.buf_mut(b).lsp {
        m.diagnostics = Diagnostics {
            reported: false,
            list: Vec::new(),
            tick,
            result_id: None,
        };
    }
}

/// Where a position goes when an edit replaces `start..old_end` with
/// text ending at `new_end`, for a position that stays before text
/// inserted at it, as flymake's overlays' ends do.
fn moved(pos: usize, e: &noel_text::Edit) -> usize {
    if pos <= e.start {
        pos
    } else if pos >= e.old_end {
        pos - e.old_end + e.new_end
    } else {
        e.start
    }
}

/// Brings a buffer's diagnostics up to date with its text, moving them
/// with the edits made since; if the change log no longer reaches back,
/// they go.
pub fn changed(buf: &mut Buffer) {
    let tick = buf.text.tick();
    let Some(m) = &mut buf.lsp else { return };
    let d = &mut m.diagnostics;
    if d.tick == tick {
        return;
    }
    match buf.text.changes_since(d.tick) {
        Some(edits) => {
            for e in edits {
                for diag in &mut d.list {
                    diag.range = moved(diag.range.start, e)..moved(diag.range.end, e);
                }
            }
        }
        None => d.list.clear(),
    }
    d.tick = tick;
}

/// The diagnostics of buffer `b`, up to date.
pub fn diagnostics(ed: &mut Editor, b: BufferId) -> Vec<Diag> {
    changed(ed.buf_mut(b));
    ed.buf(b)
        .lsp
        .as_ref()
        .map(|m| m.diagnostics.list.clone())
        .unwrap_or_default()
}

/// The region of a diagnostic whose range is empty, as
/// `flymake-diag-region` widens it: from its start to the end of the
/// symbol or sexp there, or one character; at a line's start, the line
/// from its indentation.
fn diag_region(ed: &Editor, b: BufferId, pos: usize) -> Range<usize> {
    let t = &ed.buf(b).text;
    let bol = t.bol(pos);
    let symbol = |c: char| c.is_alphanumeric() || c == '_';
    if pos > bol || pos == bol && t.char_at(pos).is_some_and(|c| !c.is_whitespace()) {
        let mut end = pos;
        while let Some(c) = t.char_at(end)
            && symbol(c)
        {
            end = t.next_char_pos(end);
        }
        if end == pos && pos < t.len() && t.char_at(pos) != Some('\n') {
            end = t.next_char_pos(pos);
        }
        if end > pos {
            return pos..end;
        }
    }
    // The line, from its indentation, without trailing blanks.
    let eol = t.eol(pos);
    let mut beg = bol;
    while beg < eol && t.char_at(beg).is_some_and(|c| c == ' ' || c == '\t') {
        beg = t.next_char_pos(beg);
    }
    let mut end = eol;
    while end > beg && t.char_before(end).is_some_and(|c| c == ' ' || c == '\t') {
        end = t.prev_char_pos(end);
    }
    if end == beg {
        end = (eol + 1).min(t.len());
    }
    beg..end
}

/// `textDocument/publishDiagnostics`, as `eglot--flymake-handle-push`
/// takes it: for a buffer at another version than the server was last
/// told of, it is dropped; with no version it counts as current. For a
/// file nobody visits, it is kept for the project listing.
pub fn published(ed: &mut Editor, sid: ServerId, p: types::PublishDiagnosticsParams) {
    let Some(path) = noel_lsp::uri_to_path(&p.uri) else {
        return;
    };
    // By path, as `eglot--find-buffer-visiting` finds it: servers spell
    // URIs their own way (which characters they percent-encode, say).
    let b = crate::files::find_file_buffer(ed, &path)
        .filter(|&b| ed.buf(b).lsp.as_ref().is_some_and(|m| m.server == sid));
    let Some(b) = b else {
        let truename = crate::files::truename(&path);
        if crate::files::find_file_buffer(ed, &path).is_none() {
            if p.diagnostics.is_empty() {
                ed.lsp.unvisited.remove(&truename);
            } else {
                ed.lsp.unvisited.insert(truename, (sid, p.diagnostics));
            }
            update_listings(ed);
        }
        return;
    };
    let m = ed.buf(b).lsp.as_ref().unwrap();
    if let Some(v) = p.version
        && (v != m.docver || ed.buf(b).text.lsp_changes_pending())
    {
        return;
    }
    apply_buffer_diagnostics(ed, b, &p.diagnostics, None);
}

fn apply_buffer_diagnostics(
    ed: &mut Editor,
    b: BufferId,
    raw: &[types::Diagnostic],
    result_id: Option<Option<String>>,
) {
    changed(ed.buf_mut(b));
    let (report, other) = if result_id.is_some() {
        (Report::Pull, Report::Push)
    } else {
        (Report::Push, Report::Pull)
    };
    let mut list: Vec<Diag> = raw
        .iter()
        .map(|d| {
            let mut range = super::range_of(ed, b, d.range);
            if range.is_empty() {
                range = diag_region(ed, b, range.start);
            }
            Diag {
                report,
                range,
                kind: Kind::of(d.severity()),
                origin: d.source.clone(),
                code: d.code_text(),
                message: d.message.clone(),
                tags: d.tags.clone(),
            }
        })
        .collect();
    list.sort_by_key(|d| (d.range.start, std::cmp::Reverse(d.kind)));
    let tick = ed.buf(b).text.tick();
    let m = ed.buf_mut(b).lsp.as_mut().unwrap();
    // Keep a single copy of identical reports, including when one
    // channel clears an entry which the other still reports.
    for mut old in std::mem::take(&mut m.diagnostics.list) {
        if old.report == report {
            continue;
        }
        old.report = report;
        let start = list.partition_point(|d| d.range.start < old.range.start);
        let end = list.partition_point(|d| d.range.start <= old.range.start);
        if let Some(same) = list[start..end].iter_mut().find(|d| **d == old) {
            same.report = Report::Both;
        } else {
            old.report = other;
            m.diagnostics.list.push(old);
        }
    }
    if !m.diagnostics.list.is_empty() {
        list.append(&mut m.diagnostics.list);
        list.sort_by_key(|d| (d.range.start, std::cmp::Reverse(d.kind)));
    }
    let rid = match result_id {
        Some(new_id) => new_id,
        None => m.diagnostics.result_id.clone(),
    };
    m.diagnostics = Diagnostics {
        reported: true,
        list,
        tick,
        result_id: rid,
    };
    update_listings(ed);
    ed.needs_redisplay = true;
}

/// Sends `textDocument/diagnostic` (pull diagnostics, LSP 3.17) for buffer `b`
/// when the managing server advertises `diagnosticProvider`.
pub fn pull(ed: &mut Editor, b: BufferId) {
    if !ed.buffers.contains_key(b) || !on(ed, b) {
        return;
    }
    let Some(sid) = super::managing(ed, b) else {
        return;
    };
    let Some(cap) = super::server_capable(ed, sid, &["diagnosticProvider"]) else {
        return;
    };
    let Some(m) = ed.buf(b).lsp.as_ref() else {
        return;
    };
    let mut params = noel_lsp::json!({
        "textDocument": { "uri": m.uri },
    });
    if let Some(id) = cap.get("identifier").and_then(|v| v.as_str()) {
        params["identifier"] = noel_lsp::Value::String(id.to_string());
    }
    if let Some(rid) = &m.diagnostics.result_id {
        params["previousResultId"] = noel_lsp::Value::String(rid.clone());
    }
    let ver = m.docver;
    super::send_request(
        ed,
        sid,
        "textDocument/diagnostic",
        params,
        super::Pending::Diagnostic(b, ver),
    );
}

/// Handles a `textDocument/diagnostic` reply (`DocumentDiagnosticReport`).
pub fn pulled(ed: &mut Editor, sid: ServerId, b: BufferId, version: i64, val: noel_lsp::Value) {
    if !ed.buffers.contains_key(b) {
        return;
    }
    let Some(m) = ed.buf(b).lsp.as_ref() else {
        return;
    };
    if m.server != sid || m.docver != version || ed.buf(b).text.lsp_changes_pending() {
        return;
    }
    let kind = val.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let rid = val
        .get("resultId")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    match kind {
        "full" => {
            let items: Vec<types::Diagnostic> = val
                .get("items")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
            apply_buffer_diagnostics(ed, b, &items, Some(rid));
        }
        "unchanged" => {
            let m = ed.buf_mut(b).lsp.as_mut().unwrap();
            m.diagnostics.reported = true;
            if rid.is_some() {
                m.diagnostics.result_id = rid;
            }
            update_listings(ed);
            ed.needs_redisplay = true;
        }
        _ => {}
    }
}

/// Faces over the diagnostics in `visible`, for redisplay.
pub fn faces(
    ed: &mut Editor,
    b: BufferId,
    visible: Range<usize>,
) -> Vec<(Range<usize>, &'static str)> {
    if !on(ed, b) {
        return Vec::new();
    }
    changed(ed.buf_mut(b));
    let Some(m) = &ed.buf(b).lsp else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for d in &m.diagnostics.list {
        if d.range.end <= visible.start || d.range.start >= visible.end {
            continue;
        }
        for f in d.faces() {
            out.push((d.range.clone(), f));
        }
    }
    out
}

/// The width of the left margin of a window showing buffer `b`: one
/// column while flymake marks lines there (`flymake-indicator-type`
/// `auto` or `margins` on a terminal).
pub fn margin_width(ed: &Editor, b: BufferId) -> usize {
    let how = ed.get::<s::FlymakeIndicatorType>();
    if matches!(how.as_str(), "auto" | "margins") && on(ed, b) {
        1
    } else {
        0
    }
}

/// The margin mark of the line `line_start..line_end`, if a diagnostic
/// starts on it: the most severe's.
pub fn margin_mark(
    ed: &Editor,
    b: BufferId,
    line: Range<usize>,
) -> Option<(&'static str, &'static str)> {
    let m = ed.buf(b).lsp.as_ref()?;
    let d = &m.diagnostics;
    let i = d.list.partition_point(|x| x.range.start < line.start);
    d.list[i..]
        .iter()
        .take_while(|x| x.range.start <= line.end)
        .map(|x| x.kind)
        .max()
        .map(|k| (k.margin(), k.mode_line_face()))
}

/// flymake's mode-line lighter: ` Flymake`, `:Wait` until the first
/// report, and the counts of errors, warnings and notes, each in its
/// face, those below `flymake-suppress-zero-counters` left out when zero.
pub fn lighter(ed: &Editor, b: BufferId) -> Vec<(String, Option<&'static str>)> {
    if !on(ed, b) {
        return Vec::new();
    }
    let Some(m) = &ed.buf(b).lsp else {
        return Vec::new();
    };
    let d = &m.diagnostics;
    let mut out = vec![(" Flymake".to_string(), None)];
    if !d.reported {
        out.push((":".to_string(), None));
        out.push(("Wait".to_string(), Some("compilation-mode-line-run")));
    }
    let suppress = ed.get::<s::FlymakeSuppressZeroCounters>();
    let shown_if_zero = |k: Kind| match suppress.as_str() {
        "t" => false,
        "nil" => true,
        ":error" => k >= Kind::Error,
        ":note" => k >= Kind::Note,
        _ => k >= Kind::Warning,
    };
    out.push(("[".to_string(), None));
    for k in [Kind::Error, Kind::Warning, Kind::Note] {
        let n = d.list.iter().filter(|x| x.kind == k).count();
        if n > 0 || shown_if_zero(k) {
            if k != Kind::Error {
                out.push((" ".to_string(), None));
            }
            out.push((n.to_string(), Some(k.mode_line_face())));
        }
    }
    out.push(("]".to_string(), None));
    out
}

/// The diagnostic at `pos`, if one covers it: the most severe.
pub fn at(ed: &mut Editor, b: BufferId, pos: usize) -> Option<Diag> {
    diagnostics(ed, b)
        .into_iter()
        .filter(|d| d.range.start <= pos && pos < d.range.end.max(d.range.start + 1))
        .max_by_key(|d| d.kind)
}

fn filter_of(arg: PrefixArg) -> Option<Kind> {
    (!arg.is_none()).then_some(Kind::Warning)
}

/// `flymake-goto-next-error` with N and a severity floor, interactive.
pub fn goto_next(ed: &mut Editor, n: i64, floor: Option<Kind>, interactive: bool) -> CmdResult {
    let b = ed.current;
    let mut diags: Vec<Diag> = diagnostics(ed, b)
        .into_iter()
        .filter(|d| floor.is_none_or(|f| d.kind >= f))
        .collect();
    if n < 0 {
        diags.reverse();
    }
    let pt = ed.point();
    let tail_start = diags.iter().position(|d| {
        if n > 0 {
            d.range.start > pt
        } else {
            d.range.start < pt
        }
    });
    let wrap = ed.get::<s::FlymakeWrapAround>();
    let steps = n.unsigned_abs() as usize;
    let target = if diags.is_empty() || steps == 0 {
        None
    } else {
        match (tail_start, wrap) {
            (Some(i), true) => Some(&diags[(i + steps - 1) % diags.len()]),
            (None, true) => Some(&diags[(steps - 1) % diags.len()]),
            (Some(i), false) => diags.get(i + steps - 1),
            (None, false) => None,
        }
    };
    match target {
        Some(d) => {
            let d = d.clone();
            ed.set_point(d.range.start);
            if interactive {
                ed.message(d.text(true));
            }
            Ok(())
        }
        None if interactive => Err(CmdError::user(match floor {
            Some(_) => "No more Flymake diagnostics of :error, :warning severity".to_string(),
            None => "No more Flymake diagnostics".to_string(),
        })),
        None => Ok(()),
    }
}

pub fn goto_next_error(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    goto_next(ed, 1, filter_of(arg), true)
}

pub fn goto_prev_error(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    goto_next(ed, -1, filter_of(arg), true)
}

// ----------------------------------------------------------------
// Listings.

/// What a listing shows: one buffer's diagnostics, or a project's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Buffer(BufferId),
    Project(PathBuf),
}

/// One row of a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The buffer it is in, or the file nobody visits.
    pub buffer: Option<BufferId>,
    pub path: Option<PathBuf>,
    /// Its place in the buffer's diagnostics, whose ranges follow edits,
    /// as flymake reads a diagnostic's overlay.
    pub index: usize,
    pub line: usize,
    pub col: usize,
    pub kind: Kind,
}

/// A listing's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub source: Source,
    /// The rows, one per line.
    pub rows: Vec<Row>,
    /// `flymake-current-diagnostic-line`: the line of the row shown
    /// last, 1-based, or 0 before any.
    pub current_line: usize,
}

fn listing_name(ed: &Editor, source: &Source) -> String {
    match source {
        Source::Buffer(b) => format!("*Flymake diagnostics for `{}'*", ed.buf(*b).name),
        Source::Project(root) => {
            let mut r = ed.abbreviate(root);
            if !r.ends_with('/') {
                r.push('/');
            }
            format!("*Flymake diagnostics for `{r}'*")
        }
    }
}

/// `flymake--tabulated-list-format-base`: each column's name, its
/// least width once any row has a value in it, and whether it is
/// right-aligned.
const COLUMNS: [(&str, usize, bool); 7] = [
    ("File", 15, false),
    ("Line", 4, true),
    ("Col", 3, true),
    ("Type", 4, false),
    ("Origin", 6, false),
    ("Code", 4, false),
    ("Message", 0, false),
];

/// Lays out `cells` as `tabulated-list-mode` prints a row: each
/// column padded to its width, right-aligned ones on the left, with a
/// space between columns and nothing after the last.
fn tabulated_line(cells: &[(&str, usize, bool)]) -> String {
    let mut out = String::new();
    for (i, &(text, width, right)) in cells.iter().enumerate() {
        let pad = width.saturating_sub(unicode_width::UnicodeWidthStr::width(text));
        if right {
            out.extend(std::iter::repeat_n(' ', pad));
        }
        out.push_str(text);
        if i + 1 < cells.len() {
            if !right {
                out.extend(std::iter::repeat_n(' ', pad));
            }
            out.push(' ');
        }
    }
    out
}

/// A listing's header line and text, and its rows, as
/// `flymake--tabulated-setup-1` lays out its columns: File (for a
/// project's), Line, Col, Type, Origin, Code and Message. A column no
/// row has a value for is left out, and a missing value in one that
/// stays is `-`.
#[allow(clippy::type_complexity)]
fn listing_text(
    ed: &mut Editor,
    source: &Source,
) -> (
    String,
    String,
    Vec<(Range<usize>, crate::buffer::FaceList)>,
    Vec<Row>,
) {
    struct Item {
        file: Option<String>,
        row: Row,
        origin: Option<String>,
        code: Option<String>,
        message: String,
    }
    let project = matches!(source, Source::Project(_));
    let file_name = |p: &std::path::Path| {
        project.then(|| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
    };
    let mut items = Vec::new();
    let add_buffer = |ed: &mut Editor, items: &mut Vec<Item>, b: BufferId| {
        let path = ed
            .buf(b)
            .file
            .as_ref()
            .map(|f| f.path.clone())
            .unwrap_or_default();
        for (index, d) in diagnostics(ed, b).into_iter().enumerate() {
            let t = &ed.buf(b).text;
            let line = t.line_of(d.range.start) + 1;
            let col = t.char_index(d.range.start) - t.char_index(t.bol(d.range.start));
            items.push(Item {
                file: file_name(&path),
                row: Row {
                    buffer: Some(b),
                    path: Some(path.clone()),
                    index,
                    line,
                    col,
                    kind: d.kind,
                },
                origin: d.origin.clone(),
                code: d.code.clone(),
                message: d.message.split('\n').next().unwrap_or("").to_string(),
            });
        }
    };
    match source {
        Source::Buffer(b) => {
            if ed.buffers.contains_key(*b) {
                add_buffer(ed, &mut items, *b);
            }
        }
        Source::Project(root) => {
            // `flymake--project-diagnostics`: the project's visited
            // buffers in the buffer list's order, then the files nobody
            // visits.
            let bufs: Vec<BufferId> = ed
                .buffer_list
                .iter()
                .copied()
                .filter(|&b| {
                    ed.buf(b).lsp.is_some()
                        && ed
                            .buf(b)
                            .file
                            .as_ref()
                            .is_some_and(|f| f.path.starts_with(root))
                })
                .collect();
            // Files with diagnostics in a buffer have them listed from
            // there only (flymake's `annotated-diag-files`).
            let mut annotated = std::collections::HashSet::new();
            for b in bufs {
                let before = items.len();
                add_buffer(ed, &mut items, b);
                if items.len() > before
                    && let Some(f) = &ed.buf(b).file
                {
                    annotated.insert(crate::files::truename(&f.path));
                }
            }
            let mut unvisited: Vec<_> = ed
                .lsp
                .unvisited
                .iter()
                .filter(|(p, _)| p.starts_with(root) && !annotated.contains(*p))
                .map(|(p, (_, d))| (p.clone(), d.clone()))
                .collect();
            unvisited.sort_by(|a, b| a.0.cmp(&b.0));
            for (p, diags) in unvisited {
                for d in diags {
                    // eglot keeps them as the line and character the
                    // server gave, each plus one.
                    items.push(Item {
                        file: file_name(&p),
                        row: Row {
                            buffer: None,
                            path: Some(p.clone()),
                            index: 0,
                            line: d.range.start.line as usize + 1,
                            col: d.range.start.character as usize + 1,
                            kind: Kind::of(d.severity()),
                        },
                        origin: d.source.clone(),
                        code: d.code_text(),
                        message: d.message.split('\n').next().unwrap_or("").to_string(),
                    });
                }
            }
        }
    }
    let cells: Vec<[Option<String>; 7]> = items
        .iter()
        .map(|it| {
            [
                it.file.clone(),
                Some(it.row.line.to_string()),
                Some(it.row.col.to_string()),
                Some(it.row.kind.name().to_string()),
                it.origin.clone(),
                it.code.clone(),
                Some(it.message.clone()),
            ]
        })
        .collect();
    let mut widths: [Option<usize>; 7] = [None; 7];
    for row in &cells {
        for (i, c) in row.iter().enumerate() {
            let len = c.as_deref().map_or(0, |c| c.chars().count());
            if len > 0 {
                widths[i] = Some(len.max(widths[i].unwrap_or(COLUMNS[i].1)));
            }
        }
    }
    let kept: Vec<usize> = (0..7).filter(|&i| widths[i].is_some()).collect();
    let header = tabulated_line(
        &kept
            .iter()
            .map(|&i| (COLUMNS[i].0, widths[i].unwrap(), COLUMNS[i].2))
            .collect::<Vec<_>>(),
    );
    let mut out = String::new();
    let mut props = Vec::new();
    for (item, row) in items.iter().zip(&cells) {
        let line_start = out.len();
        let line = tabulated_line(
            &kept
                .iter()
                .map(|&i| {
                    (
                        row[i].as_deref().unwrap_or("-"),
                        widths[i].unwrap(),
                        COLUMNS[i].2,
                    )
                })
                .collect::<Vec<_>>(),
        );
        // Paint the Type column (index 3) in its compilation severity face.
        if let Some(pos) = kept.iter().position(|&c| c == 3) {
            let mut offset = 0;
            for &c in &kept[..pos] {
                offset += widths[c].unwrap() + 1;
            }
            let type_text = row[3].as_deref().unwrap_or("");
            if !type_text.is_empty()
                && line_start + offset + type_text.len() <= line_start + line.len()
            {
                let mut byte_off = 0;
                for ch in line.chars().take(offset) {
                    byte_off += ch.len_utf8();
                }
                let start = line_start + byte_off;
                let end = start + type_text.len();
                props.push((
                    start..end,
                    smallvec::smallvec![item.row.kind.mode_line_face()],
                ));
            }
        }
        out.push_str(&line);
        out.push('\n');
    }
    (
        header,
        out,
        props,
        items.into_iter().map(|it| it.row).collect(),
    )
}

/// Fills listing buffer `lb` from its source.
fn fill_listing(ed: &mut Editor, lb: BufferId) {
    let Some(Listing::Diagnostics(listed)) = ed.buf(lb).lsp_listing.clone() else {
        return;
    };
    let (header, text, props, rows) = listing_text(ed, &listed.source);
    // Point stays on its line and column, as `tabulated-list-print`
    // keeps it on its entry.
    let t = &ed.buf(lb).text;
    let pt = t.point();
    let (line, col) = (t.line_of(pt), t.char_index(pt) - t.char_index(t.bol(pt)));
    let buf = ed.buf_mut(lb);
    buf.set_contents(&text);
    buf.text.set_read_only(true);
    let t = &buf.text;
    let bol = t.line_start(line.min(t.line_count().saturating_sub(1)));
    let pos = t.pos_of_char_index(t.char_index(bol) + col).min(t.eol(bol));
    buf.text.set_point(pos);
    buf.props = props;
    buf.text.set_modified(false);
    buf.header_line = Some(header);
    buf.lsp_listing = Some(Listing::Diagnostics(Listed { rows, ..listed }));
}

/// Refreshes the listings shown, as flymake does after each report.
pub fn update_listings(ed: &mut Editor) {
    let ls: Vec<BufferId> = ed.lsp.listings.clone();
    for lb in ls {
        if ed.buffers.contains_key(lb) {
            fill_listing(ed, lb);
        }
    }
    ed.lsp.listings.retain(|&b| ed.buffers.contains_key(b));
}

fn show_listing(ed: &mut Editor, source: Source) -> CmdResult {
    let name = listing_name(ed, &source);
    let lb = ed.get_buffer_create(&name, BufferKind::Special, Mode::FlymakeDiagnostics);
    ed.buf_mut(lb).text.set_undo_enabled(false);
    // A buffer's listing keeps its mode, and so its current line; a
    // project's starts its mode again each time.
    let current_line = match (&source, &ed.buf(lb).lsp_listing) {
        (Source::Buffer(_), Some(Listing::Diagnostics(l))) => l.current_line,
        _ => 0,
    };
    ed.buf_mut(lb).lsp_listing = Some(Listing::Diagnostics(Listed {
        source,
        rows: Vec::new(),
        current_line,
    }));
    if !ed.lsp.listings.contains(&lb) {
        ed.lsp.listings.push(lb);
    }
    fill_listing(ed, lb);
    // Emacs's `flymake--fit-diagnostics-window` fits the window to 8..=15
    // total rows (header line + body + mode line).
    let rows = match &ed.buf(lb).lsp_listing {
        Some(Listing::Diagnostics(l)) => l.rows.len(),
        _ => 0,
    };
    let body_plus_header = (rows + 1).clamp(7, 14);
    let (w, _) = crate::commands::windows::display_buffer_at_bottom(ed, lb, body_plus_header);
    ed.win_mut(w).dedicated = false;
    Ok(())
}

pub fn show_buffer_diagnostics(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    show_listing(ed, Source::Buffer(b))
}

pub fn show_project_diagnostics(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    let root = super::project_root(ed, b);
    show_listing(ed, Source::Project(root))
}

/// The row of listing buffer `lb` on the line at `pos`.
fn row_at(ed: &Editor, lb: BufferId, pos: usize) -> Option<(usize, Row)> {
    let Some(Listing::Diagnostics(l)) = &ed.buf(lb).lsp_listing else {
        return None;
    };
    let i = ed.buf(lb).text.line_of(pos);
    l.rows.get(i).cloned().map(|r| (i, r))
}

/// Shows a row's diagnostic in its buffer, in another window, and
/// returns that window and buffer.
fn show_row(ed: &mut Editor, row: &Row) -> Result<(crate::window::WindowId, BufferId), CmdError> {
    let b = match row.buffer.filter(|&b| ed.buffers.contains_key(b)) {
        Some(b) => b,
        None => {
            let p = row
                .path
                .clone()
                .ok_or_else(|| CmdError::user("No diagnostic here"))?;
            crate::files::find_file_noselect(ed, &p)?
        }
    };
    let pos = if row.buffer.is_some() {
        match diagnostics(ed, b).get(row.index) {
            Some(d) => d.range.start,
            // Gone meanwhile: where the listing says it was.
            None => {
                let t = &ed.buf(b).text;
                let bol = t.line_start(row.line.saturating_sub(1));
                t.pos_of_char_index(t.char_index(bol) + row.col)
                    .min(t.eol(bol))
            }
        }
    } else {
        // `flymake-diag-region`: the line, then a column counted from 1.
        let t = &ed.buf(b).text;
        let line = row.line.clamp(1, t.line_count());
        let bol = t.line_start(line - 1);
        let ci = (t.char_index(bol) + row.col.saturating_sub(1)).min(t.char_count());
        t.pos_of_char_index(ci)
    };
    let w = crate::commands::windows::pop_to_buffer_other_window(ed, b);
    ed.set_window_point(w, pos);
    let t = &ed.buf(b).text;
    let end = t.eol(pos);
    ed.next_error_highlight = Some(crate::compile::Highlight {
        buffer: b,
        range: pos..end.max(pos),
        until: std::time::Instant::now() + crate::compile::nav::HIGHLIGHT,
    });
    Ok((w, b))
}

/// The row on point's line in listing `lb`, which becomes the
/// listing's current line, as `flymake-show-diagnostic` makes it.
fn row_here(ed: &mut Editor, lb: BufferId) -> Result<Row, CmdError> {
    let pt = ed.point();
    let (i, row) = row_at(ed, lb, pt).ok_or_else(|| CmdError::user("Nothing at point"))?;
    if let Some(Listing::Diagnostics(l)) = &mut ed.buf_mut(lb).lsp_listing {
        l.current_line = i + 1;
    }
    Ok(row)
}

pub fn goto_diagnostic(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let lb = ed.current;
    let row = row_here(ed, lb)?;
    let (w, b) = show_row(ed, &row)?;
    ed.select_window(w);
    ed.current = b;
    Ok(())
}

pub fn show_diagnostic(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let lb = ed.current;
    let row = row_here(ed, lb)?;
    show_row(ed, &row)?;
    Ok(())
}

/// `flymake--diagnostics-next-error`: `next-error` in a listing, `n`
/// rows from its current line, or from the first with `reset`, kept
/// within the rows.
pub fn next_error(ed: &mut Editor, lb: BufferId, n: i64, reset: bool, select: bool) -> CmdResult {
    let Some(Listing::Diagnostics(l)) = ed.buf(lb).lsp_listing.clone() else {
        return Err(CmdError::user("No buffers contain error message locations"));
    };
    let total = l.rows.len() as i64;
    let line = if reset { 1 } else { l.current_line as i64 };
    let target = (line + n).min(total).max(1);
    let pos = ed.buf(lb).text.line_start(target as usize - 1);
    for w in ed.windows_showing(lb) {
        ed.set_window_point(w, pos);
    }
    ed.buf_mut(lb).text.set_point(pos);
    let Some(row) = l.rows.get(target as usize - 1).cloned() else {
        return Err(CmdError::user("Nothing at point"));
    };
    if let Some(Listing::Diagnostics(l)) = &mut ed.buf_mut(lb).lsp_listing {
        l.current_line = target as usize;
    }
    let (w, b) = show_row(ed, &row)?;
    if select {
        ed.select_window(w);
        ed.current = b;
    }
    Ok(())
}
