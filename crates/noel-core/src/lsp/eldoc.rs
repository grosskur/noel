//! Documentation at point, as eldoc shows eglot's (design §27.6): after
//! `eldoc-idle-delay` with point still, the diagnostics at point, the
//! signature of the call point is in and the hover text are asked for,
//! and shown together in the echo area (`eldoc-documentation-compose`),
//! in that order, the order of `eldoc-documentation-functions` in an
//! eglot buffer; the symbol's other occurrences are highlighted. `C-h .`
//! shows the whole text in `*eldoc*`.

use std::ops::Range;
use std::time::{Duration, Instant};

use noel_lsp::Value;
use noel_lsp::types;

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::settings::s;

use super::Pending;

/// What an eldoc request was for.
#[derive(Clone, Debug)]
pub struct Asked {
    pub buffer: BufferId,
    pub tick: u64,
    pub pos: usize,
    pub what: What,
    /// The request round this belongs to.
    pub round: u64,
    retried: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Signature,
    Hover,
    Highlight,
}

/// One documentation item: its whole text, and what the echo area shows
/// of it, with faces over parts of the latter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doc {
    pub text: String,
    pub echo: String,
    pub faces: Vec<(Range<usize>, &'static str)>,
}

/// A managed buffer's eldoc state.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The other occurrences of the symbol at point, and the text tick
    /// they are for.
    pub highlights: Vec<Range<usize>>,
    pub highlight_tick: u64,
}

/// What is being gathered for the echo area.
#[derive(Clone, Debug, Default)]
pub struct Round {
    pub id: u64,
    pub buffer: Option<BufferId>,
    pub tick: u64,
    pub pos: usize,
    /// Answers still to come.
    pub waiting: Vec<What>,
    pub diagnostics: Option<Doc>,
    pub signature: Option<Doc>,
    pub hover: Option<Doc>,
    /// Asked for by `M-x eldoc`: shown whatever the last command was,
    /// and in `*eldoc*` too.
    pub interactive: bool,
}

/// eldoc's state across buffers.
#[derive(Clone, Debug, Default)]
pub struct Eldoc {
    /// When to ask next, for which buffer and point.
    pub due: Option<Instant>,
    /// `eldoc--last-request-state`: buffer, tick and point asked about.
    pub last_request: Option<(super::ServerId, BufferId, u64, usize)>,
    pub round: Round,
    /// `eldoc-last-message`, reprinted before an eldoc command.
    pub last_message: Option<String>,
    /// The docs of the last round, for `*eldoc*`.
    pub last_docs: Vec<Doc>,
}

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "eldoc-doc-buffer",
            eldoc_doc_buffer,
            CmdFlags::NONE,
            "&optional INTERACTIVE",
            "Display the ElDoc documentation buffer, with the documentation found\nfor point last."
        ),
        cmd!(
            "display-local-help",
            display_local_help,
            CmdFlags::NONE,
            "&optional ARG",
            "Display local help in the echo area.\nIn a buffer an LSP server manages, `eldoc-doc-buffer' instead, as eglot\nremaps it."
        ),
        cmd!(
            "eldoc",
            eldoc,
            CmdFlags::NONE,
            "&optional INTERACTIVE",
            "Document thing at point: in the echo area, and in the ElDoc\ndocumentation buffer, which is displayed."
        ),
    ]
}

/// `display-local-help` (`C-h .`): eglot's mode map remaps it to
/// `eldoc-doc-buffer` in the buffers it manages. Elsewhere noel's text
/// has no `help-echo` or `kbd-help` to show, so it says there is none.
pub fn display_local_help(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if super::managing(ed, ed.current).is_some() {
        return eldoc_doc_buffer(ed, arg);
    }
    ed.message("No local help at point");
    Ok(())
}

/// `eldoc` (`eldoc-print-current-symbol-info`): asks now, and shows what
/// comes in the echo area and in `*eldoc*`.
pub fn eldoc(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    request_with(ed, true, true);
    Ok(())
}

/// Whether eldoc runs in buffer `b`.
pub fn on(ed: &Editor, b: BufferId) -> bool {
    super::managing(ed, b).is_some() && !super::stays_out_of(ed, "eldoc")
}

/// `eldoc--message-command-p`: commands after which eldoc speaks.
fn message_command(name: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "comment-indent-new-line",
        "delete-char",
        "back-to-indentation",
        "backward-",
        "beginning-of-",
        "delete-other-windows",
        "delete-window",
        "down-list",
        "end-of-",
        "exchange-point-and-mark",
        "forward-",
        "goto-",
        "indent-for-tab-command",
        "left-",
        "mark-page",
        "mark-paragraph",
        "move-",
        "newline",
        "next-",
        "other-window",
        "pop-global-mark",
        "previous-",
        "recenter",
        "right-",
        "scroll-",
        "self-insert-command",
        "split-window-",
        "up-list",
    ];
    PREFIXES.iter().any(|p| name.starts_with(p))
}

/// After a command: the highlights go if the text changed or point left
/// them; the last message stays after an eldoc command
/// (`eldoc-pre-command-refresh-echo-area`), which also restarts the
/// timer.
pub fn post_command(ed: &mut Editor) {
    let b = ed.current;
    let pt = ed.point();
    let tick = ed.buf(b).text.tick();
    if let Some(m) = &mut ed.buf_mut(b).lsp
        && !m.eldoc.highlights.is_empty()
        && (m.eldoc.highlight_tick != tick
            || !m
                .eldoc
                .highlights
                .iter()
                .any(|r| r.start <= pt && pt <= r.end))
    {
        m.eldoc.highlights.clear();
        ed.needs_redisplay = true;
    }
    if on(ed, b) && !ed.in_minibuffer() {
        let delay = Duration::from_millis(ed.get::<s::EldocIdleDelay>().max(0) as u64);
        ed.lsp.eldoc.due = Some(Instant::now() + delay);
    } else {
        ed.lsp.eldoc.due = None;
    }
}

/// `eldoc-pre-command-refresh-echo-area`, on the `pre-command-hook` of
/// a buffer eldoc runs in: before one of eldoc's commands, its last
/// message shows again, which reading the key cleared; before another,
/// it is forgotten. This runs before the command `cmd`, not after the
/// one before: what a server answers while a command runs shows until
/// the next command's key.
pub fn pre_command(ed: &mut Editor, cmd: Option<&str>) {
    if ed.lsp.eldoc.last_message.is_none() || !on(ed, ed.current) || ed.in_minibuffer() {
        return;
    }
    // `eldoc-display-message-no-interference-p`: not in a keyboard macro.
    if cmd.is_some_and(message_command) && ed.kmacro.depth == 0 {
        let msg = ed.lsp.eldoc.last_message.clone().unwrap();
        ed.message_nolog(msg);
    } else {
        ed.lsp.eldoc.last_message = None;
    }
}

/// Runs eldoc if it is due.
pub fn run_timers(ed: &mut Editor) {
    if ed.lsp.eldoc.due.is_some_and(|t| Instant::now() >= t) {
        ed.lsp.eldoc.due = None;
        request(ed, false);
    }
}

/// Asks for the documentation at point in the current buffer, now.
/// Unless `force`, not again for the same buffer, text and point.
pub fn request(ed: &mut Editor, force: bool) {
    request_with(ed, force, false);
}

fn request_with(ed: &mut Editor, force: bool, interactive: bool) {
    let b = ed.current;
    let Some(sid) = super::managing(ed, b) else {
        return;
    };
    if !on(ed, b) {
        return;
    }
    let pt = ed.point();
    let tick = ed.buf(b).text.tick();
    let state = (sid, b, tick, pt);
    if !force && ed.lsp.eldoc.last_request == Some(state) {
        return;
    }
    // Only the newest round can contribute to the echo area. Remove
    // superseded callbacks even if the peer ignores cancellation.
    if let Some((previous, ..)) = ed.lsp.eldoc.last_request
        && let Some(s) = ed.lsp.servers.get(&previous)
    {
        let stale: Vec<_> = s
            .pending
            .iter()
            .filter_map(|(&id, (p, _))| matches!(p, Pending::Eldoc(_)).then_some(id))
            .collect();
        for id in stale {
            super::forget_request(ed, previous, id);
        }
    }
    ed.lsp.eldoc.last_request = Some(state);
    super::flush_server_changes(ed, sid);
    let id = ed.lsp.eldoc.round.id + 1;
    let diagnostics = super::flymake::diagnostics(ed, b)
        .into_iter()
        .filter(|d| d.range.start <= pt && pt < d.range.end.max(d.range.start + 1))
        .collect::<Vec<_>>();
    let diag_doc = (!diagnostics.is_empty() && super::flymake::on(ed, b)).then(|| {
        let mut doc = Doc::default();
        for (i, d) in diagnostics.iter().enumerate() {
            if i > 0 {
                doc.text.push('\n');
                doc.echo.push('\n');
            }
            doc.text.push_str(&d.text(false));
            let start = doc.echo.len();
            doc.echo.push_str(&d.text(true));
            doc.faces.push((start..doc.echo.len(), echo_face(d.kind)));
        }
        doc
    });
    ed.lsp.eldoc.round = Round {
        id,
        buffer: Some(b),
        tick,
        pos: pt,
        waiting: Vec::new(),
        diagnostics: diag_doc,
        signature: None,
        hover: None,
        interactive,
    };
    let params = super::position_params(ed, b, pt);
    for (what, cap, method) in [
        (
            What::Signature,
            "signatureHelpProvider",
            "textDocument/signatureHelp",
        ),
        (What::Hover, "hoverProvider", "textDocument/hover"),
        (
            What::Highlight,
            "documentHighlightProvider",
            "textDocument/documentHighlight",
        ),
    ] {
        if super::server_capable(ed, sid, &[cap]).is_none() {
            continue;
        }
        let asked = Asked {
            buffer: b,
            tick,
            pos: pt,
            what,
            round: id,
            retried: false,
        };
        if super::send_request(ed, sid, method, params.clone(), Pending::Eldoc(asked)).is_some()
            && what != What::Highlight
        {
            ed.lsp.eldoc.round.waiting.push(what);
        }
    }
    if ed.lsp.eldoc.round.waiting.is_empty() {
        display(ed);
    }
}

/// The echo face of a diagnostic of kind `k` (`flymake-error-echo`...).
fn echo_face(k: super::flymake::Kind) -> &'static str {
    match k {
        super::flymake::Kind::Error => "flymake-error-echo",
        super::flymake::Kind::Warning => "flymake-warning-echo",
        super::flymake::Kind::Note => "flymake-note-echo",
    }
}

/// An eldoc request's answer.
pub(super) fn answered(
    ed: &mut Editor,
    sid: super::ServerId,
    mut asked: Asked,
    method: &str,
    result: Result<Value, noel_lsp::ResponseError>,
) {
    let b = asked.buffer;
    if super::managing(ed, b) != Some(sid)
        || asked.round != ed.lsp.eldoc.round.id
        || ed.current != b
        || ed.point() != asked.pos
        || ed.buf(b).text.tick() != asked.tick
    {
        return;
    }
    // While indexing, a server can invalidate its own snapshot even
    // when the editor has not moved. Retry only that request, once.
    if !asked.retried
        && result
            .as_ref()
            .is_err_and(|e| e.code == noel_lsp::ResponseError::CONTENT_MODIFIED)
    {
        asked.retried = true;
        let params = super::position_params(ed, b, asked.pos);
        if super::send_request(ed, sid, method, params, Pending::Eldoc(asked.clone())).is_some() {
            return;
        }
    }
    // An error finishes this part of the round too, so a failed
    // signature request does not hide a successful hover.
    let v = result.unwrap_or(Value::Null);
    match asked.what {
        What::Highlight => {
            let hs: Vec<types::DocumentHighlight> = serde_json::from_value(v).unwrap_or_default();
            let ranges: Vec<Range<usize>> = hs
                .into_iter()
                .map(|h| super::range_of(ed, b, h.range))
                .collect();
            if let Some(m) = &mut ed.buf_mut(b).lsp {
                m.eldoc.highlights = ranges;
                m.eldoc.highlight_tick = asked.tick;
            }
            ed.needs_redisplay = true;
        }
        What::Signature | What::Hover => {
            let doc = match asked.what {
                What::Signature => signature_doc(&v),
                _ => hover_doc(&v),
            };
            let r = &mut ed.lsp.eldoc.round;
            r.waiting.retain(|w| *w != asked.what);
            match asked.what {
                What::Signature => r.signature = doc,
                _ => r.hover = doc,
            }
            if r.waiting.is_empty() {
                display(ed);
            }
        }
    }
}

/// `eglot--hover-info`: the contents as plain text, emacs -Q having no
/// Markdown renderer for them; the echo area shows its first line.
fn hover_doc(v: &Value) -> Option<Doc> {
    if v.is_null() {
        return None;
    }
    let h: types::Hover = serde_json::from_value(v.clone()).ok()?;
    let (text, _) = types::markup_text(&h.contents);
    let text = text.trim().to_string();
    if text.is_empty() {
        return None;
    }
    let echo = text.split('\n').next().unwrap_or("").to_string();
    Some(Doc {
        text,
        echo,
        faces: Vec::new(),
    })
}

/// `eglot--sig-info`: each signature's label, with its documentation and
/// its parameters' on lines of their own; the echo area shows the active
/// signature's label, the function's name and the active parameter
/// highlighted.
fn signature_doc(v: &Value) -> Option<Doc> {
    let h: types::SignatureHelp = serde_json::from_value(v.clone()).ok()?;
    if h.signatures.is_empty() {
        return None;
    }
    let active = (h.active_signature.unwrap_or(0) as usize).min(h.signatures.len() - 1);
    let active_param = h.active_parameter.unwrap_or(0);
    let mut text = String::new();
    for (i, sig) in h.signatures.iter().enumerate() {
        if i > 0 {
            text.push('\n');
        }
        let ap = (i == active).then(|| sig.active_parameter.unwrap_or(active_param));
        text.push_str(&sig_info(sig, ap, false).0);
    }
    let (echo, faces) = sig_info(
        &h.signatures[active],
        Some(
            h.signatures[active]
                .active_parameter
                .unwrap_or(active_param),
        ),
        true,
    );
    Some(Doc { text, echo, faces })
}

/// A parameter label's byte range in a signature label: a string found
/// in it, or offsets (in UTF-16 code units, as the protocol has them by
/// default).
fn param_bounds(label: &str, p: &Value) -> Option<Range<usize>> {
    match p {
        Value::String(s) => label.find(s.as_str()).map(|i| i..i + s.len()),
        Value::Array(a) if a.len() == 2 => {
            let at = |u: u64| {
                let mut n = 0u64;
                for (i, c) in label.char_indices() {
                    if n >= u {
                        return i;
                    }
                    n += c.len_utf16() as u64;
                }
                label.len()
            };
            let (start, end) = (at(a[0].as_u64()?), at(a[1].as_u64()?));
            // A server's offsets the wrong way round mark nothing.
            (start <= end).then_some(start..end)
        }
        _ => None,
    }
}

fn sig_info(
    sig: &types::SignatureInformation,
    active: Option<u32>,
    brief: bool,
) -> (String, Vec<(Range<usize>, &'static str)>) {
    let label = &sig.label;
    let mut text = label.clone();
    let mut faces = Vec::new();
    // The function's name: before the first parameter, or before `(`.
    let name_end = sig
        .parameters
        .first()
        .and_then(|p| match &p.label {
            Value::Array(_) => param_bounds(label, &p.label).map(|r| r.start),
            _ => None,
        })
        .map(|i| {
            label[..i]
                .rfind(|c: char| c.is_alphanumeric() || c == '_')
                .map_or(0, |j| j + 1)
        })
        .or_else(|| label.find('('));
    if let Some(e) = name_end
        && e > 0
    {
        faces.push((0..e, "font-lock-function-name-face"));
    }
    if let Some(a) = active
        && let Some(p) = sig.parameters.get(a as usize)
        && let Some(r) = param_bounds(label, &p.label)
    {
        faces.push((r, "eldoc-highlight-function-argument"));
    }
    if !brief {
        if let Some(d) = &sig.documentation {
            let (doc, _) = types::markup_text(d);
            if !doc.is_empty() {
                text.push('\n');
                text.push_str(
                    &doc.lines()
                        .map(|l| format!("  {l}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
        }
        for p in &sig.parameters {
            if let Some(d) = &p.documentation {
                let (doc, _) = types::markup_text(d);
                if doc.is_empty() {
                    continue;
                }
                let name = match &p.label {
                    Value::String(s) => s.clone(),
                    l => param_bounds(label, l)
                        .map(|r| label[r].to_string())
                        .unwrap_or_default(),
                };
                text.push_str(&format!("\n  {name}: {doc}"));
            }
        }
    }
    (text, faces)
}

/// Shows the round's documentation in the echo area, as
/// `eldoc-display-in-echo-area` does, and keeps it for `*eldoc*`.
fn display(ed: &mut Editor) {
    let r = ed.lsp.eldoc.round.clone();
    let Some(b) = r.buffer else { return };
    if ed.current != b || ed.point() != r.pos || ed.buf(b).text.tick() != r.tick {
        return;
    }
    let docs: Vec<Doc> = [r.diagnostics, r.signature, r.hover]
        .into_iter()
        .flatten()
        .collect();
    ed.lsp.eldoc.last_docs = docs.clone();
    // `eldoc-display-functions`: the echo area, then `*eldoc*`, which
    // `M-x eldoc` displays.
    display_in_echo_area(ed, &docs, r.interactive);
    if r.interactive {
        let _ = eldoc_doc_buffer(ed, PrefixArg::None);
    }
}

/// `eldoc-display-in-echo-area`: unless asked for, only after a command
/// that moves point, and not while the minibuffer or a keyboard macro
/// is in use.
fn display_in_echo_area(ed: &mut Editor, docs: &[Doc], interactive: bool) {
    if !interactive {
        if ed.in_minibuffer() || ed.kmacro.depth > 0 {
            return;
        }
        let cmd = ed.last_command.unwrap_or("");
        if !message_command(cmd) {
            return;
        }
    }
    if docs.is_empty() {
        if ed.lsp.eldoc.last_message.take().is_some() {
            ed.echo.message = None;
            ed.needs_redisplay = true;
        }
        return;
    }
    let echo = docs
        .iter()
        .map(|d| d.echo.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let width = (ed.tree.width as usize).saturating_sub(1);
    let multiline = ed.get::<s::EldocEchoAreaUseMultilineP>();
    let msg = if multiline == "nil" {
        // Truncated brutally to one line.
        let first = echo.split('\n').next().unwrap_or("");
        truncate_to_width(first, width)
    } else {
        // As many lines as `max-mini-window-height` allows, a quarter
        // of the frame.
        let available = ((ed.frontend.size().1 as usize) / 4).max(1);
        let trimmed = echo.trim_start_matches([' ', '\t', '\n']);
        let lines: Vec<&str> = trimmed.lines().collect();
        if lines.len() > available && available > 1 {
            let mut s = lines[..available - 1].join("\n");
            s.push_str("\n(Documentation truncated. Use `C-h .' to see rest)");
            s
        } else {
            lines[..lines.len().min(available)]
                .join("\n")
                .trim_end_matches([' ', '\t', '\n'])
                .to_string()
        }
    };
    ed.message_nolog(msg.clone());
    ed.lsp.eldoc.last_message = Some(msg);
}

fn truncate_to_width(s: &str, width: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    let mut w = 0;
    let mut out = String::new();
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if w + cw > width {
            break;
        }
        w += cw;
        out.push(c);
    }
    out
}

/// `eldoc-doc-buffer` (`C-h .` in a managed buffer): the documentation
/// found last, in `*eldoc*`.
pub fn eldoc_doc_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let docs = ed.lsp.eldoc.last_docs.clone();
    let existing = ed
        .find_buffer("*eldoc*")
        .or_else(|| ed.find_buffer(" *eldoc*"));
    if docs.is_empty() && existing.is_none() {
        return Err(CmdError::user(
            "ElDoc buffer doesn’t exist, maybe ‘M-x eldoc’ to produce one.",
        ));
    }
    let b = match existing {
        Some(b) => b,
        None => ed.create_buffer("*eldoc*", BufferKind::Help, Mode::Help),
    };
    if !docs.is_empty() {
        let text = docs
            .iter()
            .map(|d| d.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n\n");
        let buf = ed.buf_mut(b);
        buf.set_contents(&text);
        buf.text.set_read_only(true);
        buf.text.set_point(0);
    }
    ed.buf_mut(b).name = "*eldoc*".into();
    crate::commands::windows::display_buffer(ed, b);
    Ok(())
}

/// Highlights of the symbol at point in buffer `b`, for redisplay.
pub fn highlights(ed: &Editor, b: BufferId) -> Vec<Range<usize>> {
    ed.buf(b)
        .lsp
        .as_ref()
        .filter(|m| m.eldoc.highlight_tick == ed.buf(b).text.tick())
        .map(|m| m.eldoc.highlights.clone())
        .unwrap_or_default()
}

/// For tests: runs eldoc now, as if it were due.
pub fn idle(ed: &mut Editor) {
    request(ed, true);
}
