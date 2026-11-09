//! Semantic tokens and inlay hints, which Emacs 32's eglot turns on in
//! every managed buffer whose server provides them (design §27.9).
//!
//! Tokens are a face layer over tree-sitter highlighting: each gets the
//! faces of its modifiers, then of its type, in front of the syntax
//! face, as `add-face-text-property` puts them one by one. Hints are text
//! shown at a position, in the hint faces, with the server's padding
//! where the text around has none.

use std::ops::Range;

use noel_lsp::types::{self, Position};
use noel_lsp::{Value, json};

use crate::buffer::BufferId;
use crate::editor::Editor;

use super::Pending;

/// eglot's `eglot--semtok-types`: each LSP token type and the font-lock
/// face its `eglot-semantic-TYPE` face inherits.
pub const TOKEN_TYPES: &[(&str, &str)] = &[
    ("namespace", "font-lock-keyword-face"),
    ("type", "font-lock-type-face"),
    ("class", "font-lock-type-face"),
    ("enum", "font-lock-type-face"),
    ("interface", "font-lock-type-face"),
    ("struct", "font-lock-type-face"),
    ("typeParameter", "font-lock-type-face"),
    ("parameter", "font-lock-variable-name-face"),
    ("variable", "font-lock-variable-name-face"),
    ("property", "font-lock-property-use-face"),
    ("enumMember", "font-lock-constant-face"),
    ("event", "font-lock-variable-name-face"),
    ("function", "font-lock-function-name-face"),
    ("method", "font-lock-function-name-face"),
    ("macro", "font-lock-preprocessor-face"),
    ("keyword", "font-lock-keyword-face"),
    ("modifier", "font-lock-function-name-face"),
    ("comment", "font-lock-comment-face"),
    ("string", "font-lock-string-face"),
    ("number", "font-lock-constant-face"),
    ("regexp", "font-lock-string-face"),
    ("operator", "font-lock-function-name-face"),
    ("decorator", "font-lock-type-face"),
];

/// `eglot--semtok-modifiers`.
pub const TOKEN_MODIFIERS: &[(&str, &str)] = &[
    ("declaration", "font-lock-function-name-face"),
    ("definition", "font-lock-function-name-face"),
    ("readonly", "font-lock-constant-face"),
    ("static", "font-lock-keyword-face"),
    ("deprecated", "eglot-diagnostic-tag-deprecated-face"),
    ("abstract", "font-lock-keyword-face"),
    ("async", "font-lock-preprocessor-face"),
    ("modification", "font-lock-function-name-face"),
    ("documentation", "font-lock-doc-face"),
    ("defaultLibrary", "font-lock-builtin-face"),
];

/// The face of a token type or modifier: `eglot-semantic-NAME`.
pub fn face_name(name: &str) -> Option<&'static str> {
    FACE_NAMES.iter().find(|(n, _)| *n == name).map(|(_, f)| *f)
}

static FACE_NAMES: &[(&str, &str)] = &[
    ("namespace", "eglot-semantic-namespace"),
    ("type", "eglot-semantic-type"),
    ("class", "eglot-semantic-class"),
    ("enum", "eglot-semantic-enum"),
    ("interface", "eglot-semantic-interface"),
    ("struct", "eglot-semantic-struct"),
    ("typeParameter", "eglot-semantic-typeParameter"),
    ("parameter", "eglot-semantic-parameter"),
    ("variable", "eglot-semantic-variable"),
    ("property", "eglot-semantic-property"),
    ("enumMember", "eglot-semantic-enumMember"),
    ("event", "eglot-semantic-event"),
    ("function", "eglot-semantic-function"),
    ("method", "eglot-semantic-method"),
    ("macro", "eglot-semantic-macro"),
    ("keyword", "eglot-semantic-keyword"),
    ("modifier", "eglot-semantic-modifier"),
    ("comment", "eglot-semantic-comment"),
    ("string", "eglot-semantic-string"),
    ("number", "eglot-semantic-number"),
    ("regexp", "eglot-semantic-regexp"),
    ("operator", "eglot-semantic-operator"),
    ("decorator", "eglot-semantic-decorator"),
    ("declaration", "eglot-semantic-declaration"),
    ("definition", "eglot-semantic-definition"),
    ("readonly", "eglot-semantic-readonly"),
    ("static", "eglot-semantic-static"),
    ("deprecated", "eglot-semantic-deprecated"),
    ("abstract", "eglot-semantic-abstract"),
    ("async", "eglot-semantic-async"),
    ("modification", "eglot-semantic-modification"),
    ("documentation", "eglot-semantic-documentation"),
    ("defaultLibrary", "eglot-semantic-defaultLibrary"),
];

/// What a decorations request was for.
#[derive(Clone, Debug)]
pub struct Asked {
    pub buffer: BufferId,
    pub docver: i64,
    pub what: What,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Tokens,
    TokensDelta,
    Hints,
}

/// A hint to show at a position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub pos: usize,
    pub text: String,
    pub face: &'static str,
    /// A type hint, shown before the character at `pos` with the cursor
    /// before it; others follow the character before.
    pub before: bool,
}

/// A managed buffer's tokens and hints.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// Token ranges and faces, highest priority first, sorted.
    pub tokens: Vec<(Range<usize>, Vec<&'static str>)>,
    /// The raw token data and its result id, for deltas.
    pub data: Vec<u32>,
    pub result_id: Option<String>,
    pub hints: Vec<Hint>,
    /// The text ticks the ranges and positions are for.
    pub tokens_tick: u64,
    pub hints_tick: u64,
}

fn semtok_on(ed: &Editor, sid: super::ServerId) -> bool {
    super::server_capable(ed, sid, &["semanticTokensProvider"]).is_some()
}

fn hints_on(ed: &Editor, sid: super::ServerId) -> bool {
    super::server_capable(ed, sid, &["inlayHintProvider"]).is_some()
}

/// Asks for a buffer's tokens and hints anew.
pub fn refresh(ed: &mut Editor, b: BufferId) {
    let Some(sid) = super::managing(ed, b) else {
        return;
    };
    let Some(docver) = ed.buf(b).lsp.as_ref().map(|m| m.docver) else {
        return;
    };
    let doc = super::text_document(ed, b);
    if semtok_on(ed, sid) {
        let delta =
            super::server_capable(ed, sid, &["semanticTokensProvider", "full", "delta"]).is_some();
        let prev = ed
            .buf(b)
            .lsp
            .as_ref()
            .and_then(|m| m.decorations.result_id.clone())
            .filter(|_| delta);
        let (method, params, what) = match prev {
            Some(id) => (
                "textDocument/semanticTokens/full/delta",
                json!({"textDocument": doc, "previousResultId": id}),
                What::TokensDelta,
            ),
            None => (
                "textDocument/semanticTokens/full",
                json!({"textDocument": doc}),
                What::Tokens,
            ),
        };
        super::send_request(
            ed,
            sid,
            method,
            params,
            Pending::Decorations(Asked {
                buffer: b,
                docver,
                what,
            }),
        );
    }
    if hints_on(ed, sid) {
        let len = ed.buf(b).len();
        let params = json!({"textDocument": super::text_document(ed, b), "range": super::range(ed, b, 0..len)});
        super::send_request(
            ed,
            sid,
            "textDocument/inlayHint",
            params,
            Pending::Decorations(Asked {
                buffer: b,
                docver,
                what: What::Hints,
            }),
        );
    }
}

/// Changes were sent: the tokens and hints are asked for again
/// (`eglot--semtok-after-send-changes`).
pub fn after_send(ed: &mut Editor, b: BufferId) {
    refresh(ed, b);
}

/// The edits a delta answer makes to the old data
/// (`eglot--semtok-apply-delta-edits`).
fn apply_delta(old: &[u32], edits: &[Value]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut i = 0usize;
    for e in edits {
        let start = e["start"].as_u64().unwrap_or(0) as usize;
        let delete = e["deleteCount"].as_u64().unwrap_or(0) as usize;
        if i < start {
            out.extend_from_slice(&old[i.min(old.len())..start.min(old.len())]);
        }
        if let Some(d) = e["data"].as_array() {
            out.extend(d.iter().filter_map(|x| x.as_u64()).map(|x| x as u32));
        }
        i = start + delete;
    }
    out.extend_from_slice(&old[i.min(old.len())..]);
    out
}

/// Decodes token data into ranges and faces, with the server's legend.
fn decode(
    ed: &Editor,
    b: BufferId,
    sid: super::ServerId,
    data: &[u32],
) -> Vec<(Range<usize>, Vec<&'static str>)> {
    let legend = super::server_capable(ed, sid, &["semanticTokensProvider", "legend"])
        .unwrap_or(Value::Null);
    let names = |k: &str| -> Vec<String> {
        legend[k]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    };
    let (types_, mods) = (names("tokenTypes"), names("tokenModifiers"));
    let mut out = Vec::new();
    let (mut line, mut col) = (0u32, 0u32);
    for t in data.as_chunks::<5>().0 {
        if t[0] > 0 {
            line += t[0];
            col = 0;
        }
        col += t[1];
        let start = super::pos_of(
            ed,
            b,
            Position {
                line,
                character: col,
            },
        );
        let end = super::pos_of(
            ed,
            b,
            Position {
                line,
                character: col + t[2],
            },
        );
        // The modifiers' faces, last first, then the type's, as
        // `add-face-text-property` puts each in front.
        let mut faces = Vec::new();
        for (j, m) in mods.iter().enumerate() {
            if j < 32
                && t[4] & (1 << j) != 0
                && let Some(f) = face_name(m)
            {
                faces.insert(0, f);
            }
        }
        if let Some(f) = types_.get(t[3] as usize).and_then(|n| face_name(n)) {
            faces.push(f);
        }
        if !faces.is_empty() && end > start {
            out.push((start..end, faces));
        }
    }
    out
}

/// A decorations request's answer, for the version it was asked at.
pub fn answered(ed: &mut Editor, asked: Asked, v: Value) {
    let b = asked.buffer;
    let Some(m) = ed.buffers.get(b).and_then(|x| x.lsp.as_ref()) else {
        return;
    };
    if m.docver != asked.docver || ed.buf(b).text.lsp_changes_pending() {
        return;
    }
    let sid = m.server;
    let tick = ed.buf(b).text.tick();
    match asked.what {
        What::Tokens | What::TokensDelta => {
            let old = m.decorations.data.clone();
            let data: Vec<u32> = match (&v.get("edits"), asked.what) {
                (Some(Value::Array(edits)), What::TokensDelta) => apply_delta(&old, edits),
                _ => v["data"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_u64())
                            .map(|x| x as u32)
                            .collect()
                    })
                    .unwrap_or_default(),
            };
            let tokens = decode(ed, b, sid, &data);
            let d = &mut ed.buf_mut(b).lsp.as_mut().unwrap().decorations;
            d.result_id = v.get("resultId").and_then(Value::as_str).map(String::from);
            d.data = data;
            d.tokens = tokens;
            d.tokens_tick = tick;
        }
        What::Hints => {
            let hs: Vec<types::InlayHint> = serde_json::from_value(v).unwrap_or_default();
            let t = &ed.buf(b).text;
            let mut hints: Vec<Hint> = hs
                .iter()
                .map(|h| {
                    let pos = super::pos_of(ed, b, h.position);
                    let blank = |c: Option<char>| matches!(c, Some(' ' | '\t'));
                    let mut text = String::new();
                    if h.padding_left && !blank(t.char_before(pos)) {
                        text.push(' ');
                    }
                    text.push_str(&h.text());
                    if h.padding_right && !blank(t.char_at(pos)) {
                        text.push(' ');
                    }
                    Hint {
                        pos,
                        text,
                        face: match h.kind {
                            Some(types::INLAY_TYPE) => "eglot-type-hint-face",
                            Some(types::INLAY_PARAMETER) => "eglot-parameter-hint-face",
                            _ => "eglot-inlay-hint-face",
                        },
                        before: h.kind == Some(types::INLAY_TYPE),
                    }
                })
                .collect();
            hints.sort_by_key(|h| h.pos);
            let d = &mut ed.buf_mut(b).lsp.as_mut().unwrap().decorations;
            d.hints = hints;
            d.hints_tick = tick;
        }
    }
    ed.needs_redisplay = true;
}

/// The token faces over `visible`, for redisplay, while they are for the
/// text as it is.
pub fn token_faces(
    ed: &Editor,
    b: BufferId,
    visible: Range<usize>,
) -> Vec<(Range<usize>, Vec<&'static str>)> {
    let Some(m) = &ed.buf(b).lsp else {
        return Vec::new();
    };
    let d = &m.decorations;
    if d.tokens_tick != ed.buf(b).text.tick() {
        return Vec::new();
    }
    d.tokens
        .iter()
        .filter(|(r, _)| r.end > visible.start && r.start < visible.end)
        .cloned()
        .collect()
}

/// The hints to show, while they are for the text as it is.
pub fn hints(ed: &Editor, b: BufferId) -> Vec<Hint> {
    let Some(m) = &ed.buf(b).lsp else {
        return Vec::new();
    };
    let d = &m.decorations;
    if d.hints_tick != ed.buf(b).text.tick() {
        return Vec::new();
    }
    d.hints.clone()
}

/// Display texts and hint faces for redisplay: the buffer's own
/// displays (Markdown's hidden markup) with the inlay hints merged in.
/// A hint shows as eglot's overlays do: a type hint before the character
/// at its position, any other after the character before it, or the
/// other way round where that character is a newline; a hint that would
/// fall on hidden text, or between two newlines, isn't shown.
#[allow(clippy::type_complexity)]
pub fn with_hints(
    ed: &Editor,
    b: BufferId,
    markup: crate::buffer::MarkupDisplays,
) -> (
    crate::buffer::MarkupDisplays,
    std::sync::Arc<[(usize, Range<usize>, &'static str)]>,
) {
    let hints = hints(ed, b);
    if hints.is_empty() {
        return (markup, std::sync::Arc::from([]));
    }
    use unicode_segmentation::UnicodeSegmentation;
    let t = &ed.buf(b).text;
    let folds = crate::commands::outline::hidden(ed.buf(b));
    // Per character range: hints before it, and after it.
    let mut hosts: std::collections::BTreeMap<usize, (usize, Vec<&Hint>, Vec<&Hint>)> =
        Default::default();
    for h in &hints {
        let at = t.char_at(h.pos).filter(|&c| c != '\n');
        let before = t.char_before(h.pos).filter(|&c| c != '\n');
        let host = if h.before {
            at.map(|_| (h.pos, true))
                .or_else(|| before.map(|_| (t.prev_char_pos(h.pos), false)))
        } else {
            before
                .map(|_| (t.prev_char_pos(h.pos), false))
                .or_else(|| at.map(|_| (h.pos, true)))
        };
        let Some((start, is_before)) = host else {
            continue;
        };
        let end = t.next_char_pos(start);
        let e = hosts.entry(start).or_insert((end, Vec::new(), Vec::new()));
        if is_before {
            e.1.push(h);
        } else {
            e.2.push(h);
        }
    }
    let mut displays: Vec<(Range<usize>, compact_str::CompactString)> = markup.to_vec();
    let mut faces = Vec::new();
    for (start, (end, befores, afters)) in hosts {
        let r = start..end;
        let hidden = folds.iter().any(|f| f.start < r.end && r.start < f.end)
            || markup
                .iter()
                .any(|(m, _)| m.start < r.end && r.start < m.end);
        if hidden {
            continue;
        }
        let mut text = String::new();
        let mut n = 0;
        for h in &befores {
            let k = h.text.graphemes(true).count();
            faces.push((start, n..n + k, h.face));
            n += k;
            text.push_str(&h.text);
        }
        let ch = t.slice_string(r.clone());
        n += ch.graphemes(true).count();
        text.push_str(&ch);
        for h in &afters {
            let k = h.text.graphemes(true).count();
            faces.push((start, n..n + k, h.face));
            n += k;
            text.push_str(&h.text);
        }
        displays.push((r, text.into()));
    }
    displays.sort_by_key(|(r, _)| r.start);
    (displays.into(), faces.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deltas() {
        let old = vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        let edits = vec![json!({"start": 5, "deleteCount": 5, "data": [0, 1, 2, 3, 4]})];
        assert_eq!(
            apply_delta(&old, &edits),
            vec![1, 2, 3, 4, 5, 0, 1, 2, 3, 4]
        );
        let edits = vec![json!({"start": 0, "deleteCount": 0, "data": [9]})];
        assert_eq!(apply_delta(&[1], &edits), vec![9, 1]);
    }

    #[test]
    fn every_name_has_a_face() {
        for (n, _) in TOKEN_TYPES.iter().chain(TOKEN_MODIFIERS) {
            assert!(face_name(n).is_some(), "{n}");
        }
    }
}
