//! Highlighting what regexps match (hi-lock.el): `M-s h r`
//! (`highlight-regexp`), `M-s h .` (`highlight-symbol-at-point`) and
//! `M-s h u` (`unhighlight-regexp`).
//!
//! In a buffer whose mode highlights syntax, as one with font-lock
//! keywords does in Emacs, the matches are found again at each
//! redisplay, so new text is highlighted too. Otherwise the matches
//! found when the command runs are highlighted, as by overlays, which
//! move with the text and take no new matches; reverting the buffer
//! finds them again.

use noel_text::{Insertion, MarkerId, Regex, Text};

use crate::buffer::{Buffer, BufferId, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, ReadOpts, Require, format_prompt};
use crate::settings::s;
use crate::window::WindowId;

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "highlight-regexp",
            highlight_regexp,
            n,
            "REGEXP &optional FACE SUBEXP LIGHTER",
            "Set face of each match of REGEXP to FACE.\nInteractively, prompt for REGEXP using `read-regexp', then FACE.\nLimit face setting to the corresponding SUBEXP (interactively, the\nprefix argument) of REGEXP.\n\nIf REGEXP contains upper case characters (excluding those preceded by `\\\\')\nand `search-upper-case' is non-nil, the matching is case-sensitive."
        ),
        cmd!(
            "highlight-symbol-at-point",
            highlight_symbol_at_point,
            n,
            "",
            "Highlight each instance of the symbol at point.\nUses the next face from `hi-lock-face-defaults' without prompting,\nunless you use a prefix argument."
        ),
        cmd!(
            "unhighlight-regexp",
            unhighlight_regexp,
            n,
            "REGEXP",
            "Remove highlighting of each match to REGEXP set by hi-lock.\nInteractively, prompt for REGEXP, accepting only regexps\npreviously inserted by hi-lock interactive functions.\nIf REGEXP is t (or if \\\\[universal-argument] was specified interactively),\nthen remove all hi-lock highlighting."
        ),
    ]
}

/// The faces the commands choose from, in order (`hi-lock-face-defaults`).
pub const FACE_DEFAULTS: [&str; 11] = [
    "hi-yellow",
    "hi-pink",
    "hi-green",
    "hi-blue",
    "hi-salmon",
    "hi-aquamarine",
    "hi-black-b",
    "hi-blue-b",
    "hi-red-b",
    "hi-green-b",
    "hi-black-hb",
];

/// How many characters around point the matches are highlighted in, when
/// they are found once (`hi-lock-highlight-range`).
const HIGHLIGHT_RANGE: usize = 2_000_000;

/// A buffer's highlighting.
#[derive(Debug, Default)]
pub struct HiLock {
    /// Newest first (`hi-lock-interactive-patterns`).
    patterns: Vec<Pattern>,
    /// The faces not in use, to take next (`hi-lock--unused-faces`).
    unused: Vec<&'static str>,
    /// `hi-lock-mode`, which the highlighting commands turn on, for its
    /// keys.
    pub mode: bool,
}

#[derive(Debug)]
struct Pattern {
    regexp: String,
    regex: Regex,
    subexp: usize,
    face: &'static str,
    /// The matches highlighted, as start and end markers, if they were
    /// found once rather than at each redisplay.
    overlays: Option<Vec<(MarkerId, MarkerId)>>,
}

impl HiLock {
    /// The markers the highlighting holds.
    pub fn markers(&self) -> impl Iterator<Item = MarkerId> + '_ {
        self.patterns
            .iter()
            .flat_map(|p| p.overlays.iter().flatten())
            .flat_map(|&(a, b)| [a, b])
    }

    /// Whether anything is highlighted, for the mode line's ` Hi`.
    pub fn active(&self) -> bool {
        !self.patterns.is_empty()
    }
}

/// Whether the buffer's mode has font-lock keywords in Emacs, so that
/// hi-lock adds to them rather than making overlays.
fn font_lock(buf: &Buffer) -> bool {
    matches!(buf.mode, Mode::Lang(_) | Mode::Compilation)
}

/// `highlight-regexp` (`M-s h r`).
pub fn highlight_regexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    // The active region is the default, and is then deactivated.
    let region = crate::commands::replace::use_region(ed).map(|r| ed.cur().text.slice_string(r));
    let default = match region {
        Some(r) => {
            ed.deactivate_mark_now();
            Some(r)
        }
        None => ed.histories.get(HistKind::Regexp).first().cloned(),
    };
    let regexp = read_regexp(ed, "Regexp to highlight", default)?;
    regexp_okay(&regexp)?;
    let face = read_face_name(ed, false, !arg.is_none())?;
    // The prefix argument is the group to highlight.
    let subexp = match arg {
        PrefixArg::Num(n) => n.max(0) as usize,
        _ => 0,
    };
    set_pattern(ed, &regexp, face, subexp)
}

/// `highlight-symbol-at-point` (`M-s h .`).
pub fn highlight_symbol_at_point(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let regexp = symbol_regexp(ed).ok_or_else(|| CmdError::user("Regexp cannot match nil"))?;
    regexp_okay(&regexp)?;
    let face = read_face_name(ed, true, !arg.is_none())?;
    set_pattern(ed, &regexp, face, 0)
}

/// `unhighlight-regexp` (`M-s h u`): with a prefix argument, all of it.
pub fn unhighlight_regexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    if !arg.is_none() {
        while !ed.buf(b).hi_lock.patterns.is_empty() {
            remove_pattern(ed, b, 0);
        }
        return Ok(());
    }
    let hl = &ed.buf(b).hi_lock;
    if hl.patterns.is_empty() {
        return Err(CmdError::user("No highlighting to remove"));
    }
    let names: Vec<String> = hl.patterns.iter().map(|p| p.regexp.clone()).collect();
    let mut defaults = regexps_at_point(ed);
    if defaults.is_empty() {
        defaults = names.clone();
    }
    let prompt = format_prompt(
        "Regexp to unhighlight",
        defaults.first().map(String::as_str),
    );
    let answer = ed.completing_read(
        &prompt,
        names,
        Require::Yes,
        "",
        HistKind::Minibuffer,
        defaults.clone(),
    )?;
    let regexp = if answer.is_empty() {
        defaults.into_iter().next().unwrap_or_default()
    } else {
        answer
    };
    if let Some(i) = ed
        .buf(b)
        .hi_lock
        .patterns
        .iter()
        .position(|p| p.regexp == regexp)
    {
        remove_pattern(ed, b, i);
    }
    Ok(())
}

/// Forgets pattern `i` of buffer `b`, whose face is free again.
fn remove_pattern(ed: &mut Editor, b: BufferId, i: usize) {
    let buf = ed.buf_mut(b);
    let p = buf.hi_lock.patterns.remove(i);
    add_unused(&mut buf.hi_lock, p.face);
    for (start, end) in p.overlays.into_iter().flatten() {
        buf.text.remove_marker(start);
        buf.text.remove_marker(end);
    }
    ed.needs_redisplay = true;
}

/// `(add-to-list 'hi-lock--unused-faces face)`: first, unless it's there.
fn add_unused(hl: &mut HiLock, face: &'static str) {
    if !hl.unused.contains(&face) {
        hl.unused.insert(0, face);
    }
}

/// `read-regexp` with a default, which empty input takes: `PROMPT
/// (default D): `, with `M-n` offering it and then what
/// `read-regexp-suggestions` does.
fn read_regexp(ed: &mut Editor, prompt: &str, default: Option<String>) -> Result<String, CmdError> {
    let default = default.filter(|d| !d.is_empty());
    let shown = default
        .as_deref()
        .map(crate::commands::kill::query_replace_descr);
    let mut defaults: Vec<String> = default.iter().cloned().collect();
    for s in regexp_suggestions(ed) {
        if !s.is_empty() && !defaults.contains(&s) {
            defaults.push(s);
        }
    }
    let opts = ReadOpts {
        history: Some(HistKind::Regexp),
        defaults,
        ..Default::default()
    };
    let input = ed.read_from_minibuffer(&format_prompt(prompt, shown.as_deref()), opts)?;
    match (input.is_empty(), default) {
        (true, Some(d)) => {
            let max = ed.get::<s::HistoryLength>() as usize;
            ed.histories.add(HistKind::Regexp, &d, max);
            Ok(d)
        }
        _ => Ok(input),
    }
}

/// `read-regexp-suggestions`: the active region, the symbol at point as a
/// regexp, alone and between symbol boundaries, the last regexp and
/// string searched for, and the last string replaced.
fn regexp_suggestions(ed: &Editor) -> Vec<String> {
    let mut v = Vec::new();
    if let Some(r) = crate::commands::replace::use_region(ed) {
        v.push(ed.cur().text.slice_string(r));
    }
    if let Some(sym) = crate::commands::search::symbol_at_point(ed) {
        let quoted = crate::isearch::regexp_quote(&sym);
        v.push(format!("\\_<{quoted}\\_>"));
        v.insert(v.len() - 1, quoted);
    }
    let first = |k| ed.histories.get(k).first().cloned();
    v.extend(first(HistKind::RegexpSearch));
    v.extend(first(HistKind::Search).map(|s| crate::isearch::regexp_quote(&s)));
    v.extend(first(HistKind::QueryReplace));
    v
}

/// The symbol at point as a regexp between symbol boundaries
/// (`find-tag-default-as-symbol-regexp`).
fn symbol_regexp(ed: &Editor) -> Option<String> {
    let sym = crate::commands::search::symbol_at_point(ed)?;
    Some(format!("\\_<{}\\_>", crate::isearch::regexp_quote(&sym)))
}

/// `hi-lock-regexp-okay`: an error for a regexp that matches the empty
/// string, or isn't one.
fn regexp_okay(regexp: &str) -> CmdResult {
    let re = Regex::new(regexp, false).map_err(|e| crate::commands::replace::invalid_regexp(&e))?;
    let empty = Text::from_str("");
    if empty.search_forward(&re, 0, 0).is_some() {
        return Err(CmdError::user("Regexp cannot match an empty string"));
    }
    Ok(())
}

/// `hi-lock-read-face-name`: the next face not in use, if `auto` and
/// not `ask`; or else one read, with those first among the defaults.
fn read_face_name(ed: &mut Editor, auto: bool, ask: bool) -> Result<&'static str, CmdError> {
    let b = ed.current;
    if ed.buf(b).hi_lock.patterns.is_empty() {
        ed.buf_mut(b).hi_lock.unused = ed.hi_lock_faces.clone();
    }
    let hl = &ed.buf(b).hi_lock;
    // The unused faces, those after the last one used, then all of them.
    let last = hl.patterns.first().map(|p| p.face);
    let after = last
        .and_then(|f| ed.hi_lock_faces.iter().position(|&d| d == f))
        .map_or(&[][..], |i| &ed.hi_lock_faces[i + 1..]);
    let mut defaults: Vec<&'static str> = Vec::new();
    for &f in hl.unused.iter().chain(after).chain(&ed.hi_lock_faces) {
        if !defaults.contains(&f) {
            defaults.push(f);
        }
    }
    if auto && !ask {
        let hl = &mut ed.buf_mut(b).hi_lock;
        let face = if hl.unused.is_empty() {
            defaults.first().copied().unwrap_or("hi-yellow")
        } else {
            hl.unused.remove(0)
        };
        return Ok(face);
    }
    let names = ed.faces.names();
    let prompt = format_prompt("Highlight using face", defaults.first().copied());
    let answer = ed.completing_read(
        &prompt,
        names.iter().map(|n| n.to_string()).collect(),
        Require::Yes,
        "",
        HistKind::FaceName,
        defaults.iter().map(|d| d.to_string()).collect(),
    )?;
    let chosen = if answer.is_empty() {
        defaults.first().copied()
    } else {
        names.iter().copied().find(|n| *n == answer)
    };
    let face = chosen.unwrap_or("hi-yellow");
    ed.buf_mut(b).hi_lock.unused.retain(|&f| f != face);
    if !ed.hi_lock_faces.contains(&face) {
        ed.hi_lock_faces.push(face);
    }
    Ok(face)
}

/// `hi-lock-set-pattern`: highlights what `regexp` matches with `face`,
/// ignoring case unless it has upper case letters, unless it already is.
fn set_pattern(ed: &mut Editor, regexp: &str, face: &'static str, subexp: usize) -> CmdResult {
    let b = ed.current;
    // `(unless hi-lock-mode (hi-lock-mode 1))`.
    ed.buf_mut(b).hi_lock.mode = true;
    if ed
        .buf(b)
        .hi_lock
        .patterns
        .iter()
        .any(|p| p.regexp == regexp)
    {
        add_unused(&mut ed.buf_mut(b).hi_lock, face);
        return Ok(());
    }
    let fold = ed.get::<s::CaseFoldSearch>()
        && (ed.get::<s::SearchUpperCase>() == "nil"
            || noel_text::regex::no_upper_case(regexp, true));
    let mode = ed.buf(b).mode;
    let regex = Regex::new_with_syntax(
        regexp,
        fold,
        mode.word_punct(),
        crate::commands::sexp::symbol_chars(mode),
    )
    .map_err(|e| crate::commands::replace::invalid_regexp(&e))?;
    let mut pattern = Pattern {
        regexp: regexp.to_string(),
        regex,
        subexp,
        face,
        overlays: None,
    };
    if !font_lock(ed.buf(b)) {
        let pt = ed.point();
        let (start, end) = search_range(&ed.buf(b).text, pt);
        let found = overlays(&mut ed.buf_mut(b).text, &pattern, start, end);
        if found.is_empty() {
            add_unused(&mut ed.buf_mut(b).hi_lock, face);
            return Ok(());
        }
        pattern.overlays = Some(found);
        let t = &ed.buf(b).text;
        if start > 0 || end < t.len() {
            let (s, e) = (t.char_index(start) + 1, t.char_index(end) + 1);
            ed.message(format!("Hi-lock added only in range {s}-{e}"));
        }
    }
    ed.buf_mut(b).hi_lock.patterns.insert(0, pattern);
    ed.needs_redisplay = true;
    Ok(())
}

/// The part of the text matches are highlighted in: `HIGHLIGHT_RANGE`
/// characters around `pt`, moved to fit in the text.
fn search_range(t: &Text, pt: usize) -> (usize, usize) {
    let total = t.char_count();
    let at = t.char_index(pt);
    let half = HIGHLIGHT_RANGE / 2;
    let (lo, hi) = (at as i64 - half as i64, (at + half) as i64);
    let start = (lo - (hi - total as i64).max(0)).max(0) as usize;
    let end = ((hi + (-lo).max(0)) as usize).min(total);
    let pos = |c: usize| t.chars_from(0).nth(c).map_or(t.len(), |(p, _)| p);
    if start == 0 && end == total {
        return (0, t.len());
    }
    (pos(start), pos(end))
}

/// Markers around the matches of `p` in `start..end`, as overlays
/// that don't take text inserted at either end.
fn overlays(t: &mut Text, p: &Pattern, start: usize, end: usize) -> Vec<(MarkerId, MarkerId)> {
    let mut out = Vec::new();
    for r in matches(t, p, start, end) {
        out.push((
            t.add_overlay_marker(r.start, Insertion::StayBefore),
            t.add_overlay_marker(r.end, Insertion::StayBefore),
        ));
    }
    out
}

/// The ranges `p` highlights in `start..end`: its group of each match.
fn matches(t: &Text, p: &Pattern, start: usize, end: usize) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut pos = start;
    while pos <= end {
        let Some(m) = t.search_forward(&p.regex, pos, end) else {
            break;
        };
        if let Some(g) = m.group(p.subexp) {
            out.push(g);
        }
        pos = if m.end() > m.start() {
            m.end()
        } else if m.end() < end {
            t.next_char_pos(m.end())
        } else {
            break;
        };
    }
    out
}

/// The regexps highlighted at point, for `unhighlight-regexp`'s default
/// (`hi-lock--regexps-at-point`): the newest overlay's around point; or
/// else, of those found at each redisplay, the oldest with a match
/// around point or ending there.
fn regexps_at_point(ed: &Editor) -> Vec<String> {
    let buf = ed.cur();
    let t = &buf.text;
    let pt = buf.point();
    let hl = &buf.hi_lock;
    // The overlay on top there (`get-char-property`).
    let overlay = overlays_by_precedence(t, hl)
        .into_iter()
        .rfind(|(r, _)| r.start <= pt && pt < r.end);
    if let Some((_, p)) = overlay {
        return vec![p.regexp.clone()];
    }
    let from = t.bol(pt);
    let to = t.eol(pt);
    let mut out: Vec<String> = hl
        .patterns
        .iter()
        .filter(|p| p.overlays.is_none())
        .filter(|p| {
            matches(t, p, from, to)
                .iter()
                .any(|r| r.start <= pt && pt <= r.end && r.start < r.end)
        })
        .map(|p| p.regexp.clone())
        .collect();
    out.reverse();
    out
}

/// The faces hi-lock puts on window `w`'s text in `visible`, oldest
/// pattern first so that newer ones show over them, each with whether it
/// is an overlay's. An overlay's priority puts it over the region, whose
/// overlay has none; one found at each redisplay is a text property,
/// under it.
pub fn faces(
    ed: &Editor,
    w: WindowId,
    visible: std::ops::Range<usize>,
) -> Vec<(std::ops::Range<usize>, &'static str, bool)> {
    let buf = ed.buf(ed.win(w).buffer);
    let t = &buf.text;
    let mut out = Vec::new();
    for p in buf
        .hi_lock
        .patterns
        .iter()
        .rev()
        .filter(|p| p.overlays.is_none())
    {
        // To the end of the last line, so that a match running past the
        // window is found whole.
        let end = t.eol(visible.end);
        for r in matches(t, p, visible.start, end) {
            out.push((r, p.face, false));
        }
    }
    for (r, p) in overlays_by_precedence(t, &buf.hi_lock) {
        if r.start < visible.end && r.end > visible.start {
            out.push((r, p.face, true));
        }
    }
    out
}

/// The overlays, lowest precedence first: all have the same priority, so
/// one that starts later, or with the same start ends sooner, is on top,
/// and then the newer.
fn overlays_by_precedence<'a>(
    t: &Text,
    hl: &'a HiLock,
) -> Vec<(std::ops::Range<usize>, &'a Pattern)> {
    let mut out: Vec<(std::ops::Range<usize>, &Pattern)> = Vec::new();
    for p in hl.patterns.iter().rev() {
        for &(a, b) in p.overlays.iter().flatten() {
            out.push((t.marker_pos(a)..t.marker_pos(b), p));
        }
    }
    // Stable, so that the newer of the same range comes after.
    out.sort_by(|(x, _), (y, _)| x.start.cmp(&y.start).then(y.end.cmp(&x.end)));
    out
}

/// After the buffer is reverted, its matches found once are found again
/// (`hi-lock-revert-buffer-rehighlight`), and patterns that no longer
/// match are dropped.
pub fn rehighlight(ed: &mut Editor, b: BufferId) {
    let pt = ed.buf(b).point();
    let buf = ed.buf_mut(b);
    let mut keep = Vec::new();
    for mut p in std::mem::take(&mut buf.hi_lock.patterns) {
        let Some(old) = p.overlays.take() else {
            keep.push(p);
            continue;
        };
        for (a, z) in old {
            buf.text.remove_marker(a);
            buf.text.remove_marker(z);
        }
        let (start, end) = search_range(&buf.text, pt);
        let found = overlays(&mut buf.text, &p, start, end);
        if found.is_empty() {
            add_unused(&mut buf.hi_lock, p.face);
        } else {
            p.overlays = Some(found);
            keep.push(p);
        }
    }
    buf.hi_lock.patterns = keep;
}

#[cfg(test)]
mod tests {
    use crate::testing::Harness;

    /// What window `w`'s highlighting covers, as text, with whether each
    /// is an overlay's.
    fn highlighted(h: &Harness) -> Vec<(String, &'static str, bool)> {
        let t = &h.ed.cur().text;
        super::faces(&h.ed, h.ed.selected, 0..t.len())
            .into_iter()
            .map(|(r, f, o)| (t.slice_string(r), f, o))
            .collect()
    }

    // The terminal oracle runs text buffers only (hilock-*): these check a
    // buffer whose mode highlights syntax, where Emacs uses font-lock.
    #[test]
    fn a_syntax_buffer_finds_matches_again_as_text_changes() {
        let mut h = Harness::new().file("t.rs", "fn foo() {}\n");
        h.type_keys("M-s h r foo RET RET M-> foo");
        let found = highlighted(&h);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            found
                .iter()
                .all(|(s, f, o)| s == "foo" && *f == "hi-yellow" && !o)
        );
    }

    #[test]
    fn overlays_move_with_the_text_and_revert_finds_them_again() {
        let mut h = Harness::new().file("t.txt", "foo bar\n");
        // Text typed at an overlay's start goes in it (hilock-overlay-ends).
        h.type_keys("M-s h r foo RET RET C-a x M-> foo");
        let found = highlighted(&h);
        assert_eq!(found, [("xfoo".to_string(), "hi-yellow", true)]);
        // The file changes on disk, and the buffer is reverted.
        let path = h.dir.path().join("t.txt");
        std::fs::write(&path, "foo foo\n").unwrap();
        h.type_keys("C-x x g yes RET");
        assert_eq!(h.text(), "foo foo\n");
        assert_eq!(highlighted(&h).len(), 2, "{:?}", highlighted(&h));
        // Killing the buffer frees the overlays' markers.
        let b = h.ed.current;
        assert_eq!(h.ed.leaked_markers(b), 0);
        h.type_keys("C-x k RET");
        assert!(!h.ed.buffers.contains_key(b));
    }
}
