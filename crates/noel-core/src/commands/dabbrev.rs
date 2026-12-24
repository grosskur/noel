//! Dynamic abbreviations: `dabbrev-expand` (`M-/`), with the oracle
//! Emacs's default settings. The text before point is expanded to a word
//! or symbol that starts with it, looking backward from point, then
//! forward, then in the other buffers, and last in the parts of the
//! visited file's name. Typed again, `M-/` replaces the expansion
//! with the next one.

use std::ops::Range;

use noel_text::{Insertion, MarkerId, Text};

use crate::buffer::{BufferId, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::sexp::symbol_constituent_in;
use crate::editor::Editor;
use crate::replace::{CaseAction, apply_case, case_action};
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    vec![cmd!(
        "dabbrev-expand",
        dabbrev_expand,
        CmdFlags::CHANGES | CmdFlags::HANDLES_PROMPT,
        "ARG",
        "Expand the word before point to a word that begins with it.\nThe nearest earlier word is tried first, then words after point, then\nthe words of other buffers. Typed again, it replaces the expansion with\nthe next one. A positive prefix argument N takes the Nth different\nexpansion before point; a negative one looks after point."
    )]
}

/// Buffers dabbrev never looks in (`dabbrev-ignored-buffer-names`).
const IGNORED_BUFFERS: [&str; 2] = ["*Messages*", "*Buffer List*"];

/// A place to look for expansions.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    Buffer(BufferId),
    /// The parts of the visited file's name, one to a line, looked in
    /// after the other buffers, as Emacs puts them in a temporary buffer
    /// it kills once it has looked.
    FileName(String),
}

/// What `dabbrev-expand` remembers between calls.
#[derive(Clone, Debug)]
pub struct Dabbrev {
    /// The buffer the expansions go into.
    buffer: BufferId,
    abbrev: String,
    /// The expansion now in the buffer, ending at point.
    expansion: String,
    /// Where the next search goes (`dabbrev--last-direction`): 1 backward,
    /// 0 backward and then forward, -1 forward.
    direction: i64,
    /// Where the next search starts in the text of the source being
    /// searched (see [`SearchText`]).
    location: Option<usize>,
    /// The expansions found so far, downcased when case doesn't count.
    seen: Vec<String>,
    /// The other source being searched, once `buffer` has nothing left.
    scanning: Option<Source>,
    /// Other sources not searched yet.
    others: Vec<Source>,
    /// An expansion followed by a space can be continued word by word.
    /// The two ends move with edits, including undoing the expansion.
    ends: Option<(MarkerId, BufferId, MarkerId)>,
    /// Uniform case requested by the original abbreviation, if any.
    upper: Option<bool>,
}

impl Dabbrev {
    pub(crate) fn markers(&self, buffer: BufferId) -> impl Iterator<Item = MarkerId> {
        self.ends.into_iter().flat_map(move |(dst, src, end)| {
            [
                (buffer == self.buffer).then_some(dst),
                (buffer == src).then_some(end),
            ]
            .into_iter()
            .flatten()
        })
    }

    /// Release both markers before looking for another expansion, even
    /// when that search fails or either buffer has been killed.
    fn take_ends(&mut self, ed: &mut Editor) -> Option<(usize, BufferId, usize)> {
        let (dst, src, end) = self.ends.take()?;
        let mut take = |b, marker| {
            let t = &mut ed.buffers.get_mut(b)?.text;
            let pos = t.marker(marker);
            t.remove_marker(marker);
            pos
        };
        let pos = take(self.buffer, dst);
        let end = take(src, end);
        Some((pos?, src, end?))
    }

    fn remember_ends(&mut self, ed: &mut Editor, expansion: &str) {
        let src = match self.scanning {
            Some(Source::FileName(_)) => return,
            Some(Source::Buffer(b)) => b,
            None => self.buffer,
        };
        let Some(loc) = self.location else { return };
        // A backward search records the beginning of the match.
        let end = if self.direction < 0 {
            loc
        } else {
            loc + expansion.len()
        };
        let Some(end) = end.checked_sub(prompt(ed, src).len()) else {
            return;
        };
        if ed
            .buffers
            .get(src)
            .is_none_or(|b| !b.text.is_valid_pos(end))
        {
            return;
        }
        let pt = ed.point();
        let dst = ed.cur_mut().text.add_marker(pt, Insertion::StayBefore);
        let end = ed.buf_mut(src).text.add_marker(end, Insertion::StayBefore);
        self.ends = Some((dst, src, end));
    }
}

/// Copy the next word from the previous match. Keep the source's
/// punctuation, but join across indentation and line breaks.
fn next_word(ed: &Editor, st: &mut Dabbrev, src: BufferId, end: usize) -> Result<String, CmdError> {
    let buf = ed.buf(src);
    let t = &buf.text;
    let sym = constituent(buf.mode);
    let start = t
        .chars_from(end)
        .find(|&(_, c)| sym(c))
        .map(|(p, _)| p)
        .ok_or_else(|| CmdError::user(r#"Search failed: "\\(?:\\sw\\|\\s_\\)+""#))?;
    let next = symbol_end(t, start, &sym);
    let mut out = String::new();
    for c in t.slice_string(end..start).chars() {
        if !c.is_whitespace() {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    let word = t.slice_string(start..next);
    out.push_str(&match st.upper {
        Some(true) => word.to_uppercase(),
        Some(false) => word.to_lowercase(),
        None => word,
    });
    st.abbrev = " ".into();
    st.location = Some(next + prompt(ed, src).len());
    st.direction = -1;
    Ok(out)
}

pub fn dabbrev_expand(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.current == ed.minibuffer && ed.mini.as_ref().is_some_and(|m| m.prompt_point == Some(0)) {
        return Err(CmdError::user("No possible abbreviation preceding point"));
    }
    ed.barf_if_read_only()?;
    let ignore_case = ed.get::<s::CaseFoldSearch>();
    let again = arg.is_none() && ed.last_command == Some("dabbrev-expand");
    let mut previous = ed.dabbrev.take();
    let ends = previous.as_mut().and_then(|st| st.take_ends(ed));
    let mut continued = None;
    let (mut st, old, direction) = match (previous, ends) {
        (Some(st), _) if again && st.buffer == ed.current => {
            let (old, direction) = (st.expansion.clone(), st.direction);
            (st, Some(old), direction)
        }
        (Some(mut st), Some((pos, src, end)))
            if st.buffer == ed.current
                && pos + 1 == ed.point()
                && ed.cur().text.char_before(ed.point()) == Some(' ') =>
        {
            match next_word(ed, &mut st, src, end) {
                Ok(word) => continued = Some(word),
                Err(err) => {
                    // A repeated M-/ can still cycle the last expansion.
                    ed.dabbrev = Some(st);
                    return Err(err);
                }
            }
            (st, None, -1)
        }
        _ => {
            let st = Dabbrev {
                buffer: ed.current,
                abbrev: abbrev_at_point(ed)?,
                expansion: String::new(),
                direction: 0,
                location: None,
                seen: Vec::new(),
                scanning: None,
                others: Vec::new(),
                ends: None,
                upper: None,
            };
            let direction = if arg.is_none() { 0 } else { arg.count() };
            (st, None, direction)
        }
    };
    let same_source = continued.is_some();
    let Some(expansion) = continued.or_else(|| find_expansion(ed, &mut st, direction, ignore_case))
    else {
        if let Some(old) = &old {
            // Put the abbreviation back.
            let pt = ed.point();
            let r = replaced_range(ed, old)?;
            ed.cur_mut().text.record_undo_point();
            ed.insert_at(r.start, &st.abbrev)?;
            ed.delete_region(r.start + st.abbrev.len()..r.end + st.abbrev.len())?;
            ed.set_point(pt - r.len() + st.abbrev.len());
        }
        let further = if old.is_some() { " further" } else { "" };
        return Err(CmdError::user(format!(
            "No{further} dynamic expansion for ‘{}’ found",
            st.abbrev
        )));
    };
    match &st.scanning {
        None => ed.clear_message(),
        // Found here after the other buffer being scanned was killed, or
        // in the file name's buffer, which is: Emacs has no name to give.
        Some(Source::Buffer(b)) if same_source || !ed.buffers.contains_key(*b) => {}
        Some(Source::FileName(_)) => {}
        Some(Source::Buffer(b)) => {
            let name = ed.buf(*b).name.clone();
            ed.message(format!("Expansion found in ‘{name}’"));
        }
    }
    let pt = ed.point() + prompt(ed, st.buffer).len();
    let (replaced, new) = substitute(ed, old.as_deref(), &mut st, &expansion, ignore_case)?;
    // A search forward in this buffer goes on after the text replaced.
    if st.scanning.is_none()
        && let Some(loc) = st.location
        && loc > pt
    {
        st.location = Some(loc - replaced.len() + new.len());
    }
    st.remember_ends(ed, &expansion);
    st.expansion = new;
    ed.dabbrev = Some(st);
    Ok(())
}

/// The text dabbrev searches in a source. Emacs keeps the minibuffer's
/// prompt in the minibuffer before the input, so dabbrev searches it too;
/// noel keeps it apart and puts it back here. Positions in this text are
/// the buffer's plus `offset`.
struct SearchText<'a> {
    text: TextRef<'a>,
    mode: Mode,
    /// The length of the prompt.
    offset: usize,
    /// Where a search with no location yet starts: point.
    point: usize,
}

enum TextRef<'a> {
    Borrowed(&'a Text),
    Owned(Box<Text>),
}

/// The prompt before buffer `b`'s text: the active minibuffer's, or none.
fn prompt(ed: &Editor, b: BufferId) -> &str {
    match &ed.mini {
        Some(m) if b == ed.minibuffer => &m.prompt,
        _ => "",
    }
}

impl<'a> SearchText<'a> {
    fn new(ed: &'a Editor, src: &Source) -> SearchText<'a> {
        match src {
            Source::Buffer(b) => {
                let buf = ed.buf(*b);
                let prompt = prompt(ed, *b);
                let text = if prompt.is_empty() {
                    TextRef::Borrowed(&buf.text)
                } else {
                    TextRef::Owned(Box::new(Text::from_str(&format!(
                        "{prompt}{}",
                        buf.contents()
                    ))))
                };
                SearchText {
                    text,
                    mode: buf.mode,
                    offset: prompt.len(),
                    point: buf.point() + prompt.len(),
                }
            }
            Source::FileName(parts) => SearchText {
                text: TextRef::Owned(Box::new(Text::from_str(parts))),
                mode: Mode::Fundamental,
                offset: 0,
                point: 0,
            },
        }
    }

    fn text(&self) -> &Text {
        match &self.text {
            TextRef::Borrowed(t) => t,
            TextRef::Owned(t) => t,
        }
    }
}

/// The characters dabbrev expands (`\sw\|\s_`) in a buffer in `mode`.
fn constituent(mode: Mode) -> impl Fn(char) -> bool {
    move |c| symbol_constituent_in(mode, c)
}

/// `dabbrev--abbrev-at-point`: the text from the start of the last word
/// or symbol before point up to point. Any punctuation between that word
/// and point is part of the abbreviation. In the minibuffer, the word
/// doesn't extend into the prompt, but with no word in the input before
/// point, the last one in the prompt ends the abbreviation.
fn abbrev_at_point(ed: &mut Editor) -> Result<String, CmdError> {
    if ed.cur().mode.lang() == Some(noel_syntax::Lang::Mhtml) {
        ed.scan_page_syntax();
        let t = &ed.cur().text;
        let sym = |&(at, c): &(usize, char)| {
            ed.cur()
                .word_mode_at(at)
                .is_some_and(|mode| symbol_constituent_in(mode, c))
        };
        let mut chars = t.chars_before(t.point()).skip_while(|v| !sym(v));
        let Some((end, _)) = chars.next() else {
            return Err(CmdError::user("No possible abbreviation preceding point"));
        };
        let start = chars.take_while(sym).last().map_or(end, |(at, _)| at);
        return Ok(t.slice_string(start..t.point()));
    }
    let st = SearchText::new(ed, &Source::Buffer(ed.current));
    let t = st.text();
    let sym = constituent(st.mode);
    let Some(end) = t
        .chars_before(st.point)
        .find(|&(_, c)| sym(c))
        .map(|(p, c)| p + c.len_utf8())
    else {
        return Err(CmdError::user("No possible abbreviation preceding point"));
    };
    let start = symbol_start(t, end, &sym, st.offset);
    Ok(t.slice_string(start..st.point))
}

/// `dabbrev--find-expansion`: the next expansion, searching the source
/// being scanned (or the buffer `M-/` was typed in) backward and forward
/// as `direction` says, then the other sources.
fn find_expansion(ed: &mut Editor, st: &mut Dabbrev, direction: i64, ic: bool) -> Option<String> {
    let distinct_fold = ic && ed.get::<s::CaseReplace>();
    let here = match &st.scanning {
        Some(Source::Buffer(b)) if ed.buffers.contains_key(*b) => *b,
        _ => st.buffer,
    };
    let scanning_live = here != st.buffer;
    let src = Source::Buffer(here);
    if direction >= 0 {
        st.direction = direction.min(1);
        if let Some(e) = try_find(ed, st, &src, true, direction.max(1), ic, distinct_fold) {
            return Some(e);
        }
    }
    if direction <= 0 {
        st.direction = -1;
        if let Some(e) = try_find(ed, st, &src, false, (-direction).max(1), ic, distinct_fold) {
            return Some(e);
        }
    }
    // The other sources, each from its start.
    st.direction = -1;
    if !scanning_live && st.others.is_empty() {
        st.others = other_buffers(ed, st.buffer)
            .into_iter()
            .map(Source::Buffer)
            .collect();
    }
    // The file name's parts, last, each time (`file-name-split`).
    if let Some(f) = &ed.buf(st.buffer).file {
        let name = f.path.to_string_lossy();
        let parts: String = name.split('/').map(|p| format!("{p}\n")).collect();
        st.others.push(Source::FileName(parts));
    }
    let mut found = None;
    while found.is_none() && !st.others.is_empty() {
        let src = st.others.remove(0);
        if matches!(src, Source::Buffer(b) if !ed.buffers.contains_key(b)) {
            continue;
        }
        st.scanning = Some(src.clone());
        st.location = Some(0);
        found = try_find(ed, st, &src, false, 1, ic, distinct_fold);
    }
    ed.message("Scanning for dabbrevs...done");
    st.others
        .retain(|s| matches!(s, Source::Buffer(b) if ed.buffers.contains_key(*b)));
    found
}

/// The buffers to search after `orig` (`dabbrev--make-friend-buffer-list`):
/// those in the same major mode, then the rest, in `buffer-list` order,
/// except that buffers shown in other windows come first. In the
/// minibuffer, the buffer it was entered from comes first of all.
fn other_buffers(ed: &Editor, orig: BufferId) -> Vec<BufferId> {
    let mode = ed.buf(orig).mode.command();
    let (mut list, rest): (Vec<BufferId>, Vec<BufferId>) = ed
        .buffer_list
        .iter()
        .copied()
        .filter(|&b| b != orig && !IGNORED_BUFFERS.contains(&ed.buf(b).name.as_str()))
        .partition(|&b| ed.buf(b).mode.command() == mode);
    list.extend(rest);
    // `walk-windows` from the selected window, each buffer moving to the
    // front in turn.
    let mut cycle = ed.tree.leaves();
    if ed.mini.is_some() {
        cycle.push(ed.mini_window);
    }
    if let Some(i) = cycle.iter().position(|&w| w == ed.selected) {
        cycle.rotate_left(i);
    }
    for &w in cycle.iter().filter(|&&w| w != ed.selected) {
        let b = ed.win(w).buffer;
        if let Some(i) = list.iter().position(|&x| x == b) {
            list.remove(i);
            list.insert(0, b);
        }
    }
    if ed.in_minibuffer()
        && let Some(m) = &ed.mini
    {
        let origin = ed.win(m.selected_window).buffer;
        list.retain(|&b| b != origin);
        list.insert(0, origin);
    }
    list
}

/// `dabbrev--try-find`: searches `src` from the last location (or point)
/// for the `n`th new expansion, recording each one found.
fn try_find(
    ed: &Editor,
    st: &mut Dabbrev,
    src: &Source,
    reverse: bool,
    n: i64,
    ic: bool,
    distinct_fold: bool,
) -> Option<String> {
    let text = SearchText::new(ed, src);
    let t = text.text();
    let abbrev: Vec<char> = st.abbrev.chars().map(|c| fold(c, ic)).collect();
    let search = Search {
        t,
        abbrev: &abbrev,
        ic,
        sym: &constituent(text.mode),
        floor: text.offset,
    };
    let mut pos = match st.location {
        Some(l) => t.rope().floor_char_boundary(l.min(t.len())),
        None => text.point,
    };
    let mut expansion = None;
    for _ in 0..n {
        let (e, p) = search.next(pos, reverse, distinct_fold, &mut st.seen)?;
        expansion = Some(e);
        pos = p;
    }
    st.location = Some(pos);
    expansion
}

/// A search for expansions of `abbrev` (folded) in `t`.
struct Search<'a, F: Fn(char) -> bool> {
    t: &'a Text,
    abbrev: &'a [char],
    ic: bool,
    /// Word and symbol characters.
    sym: &'a F,
    /// Words don't extend back past this (the end of a prompt).
    floor: usize,
}

impl<F: Fn(char) -> bool> Search<'_, F> {
    /// `dabbrev--search`: the nearest word or symbol from `from` in the
    /// direction given that starts with the abbreviation, is longer than
    /// it, and isn't in `seen`, which it is added to. Returns it with
    /// where the next search starts: its start going backward, its end
    /// going forward.
    fn next(
        &self,
        from: usize,
        reverse: bool,
        distinct_fold: bool,
        seen: &mut Vec<String>,
    ) -> Option<(String, usize)> {
        let t = self.t;
        let mut pos = from;
        loop {
            let m = if reverse {
                self.backward(pos)?
            } else {
                self.forward(pos)?
            };
            // A match inside a word counts only if the word starts with
            // the abbreviation too.
            let start = symbol_start(t, m.start, self.sym, self.floor);
            let word = self
                .match_at(start)
                .filter(|&e| t.char_at(e).is_some_and(self.sym))
                .map(|e| start..symbol_end(t, e, self.sym));
            let Some(word) = word else {
                pos = if reverse { m.start } else { m.end };
                continue;
            };
            let s = t.slice_string(word.clone());
            pos = if reverse { word.start } else { word.end };
            let key = if distinct_fold {
                s.to_lowercase()
            } else {
                s.clone()
            };
            if !seen.contains(&key) {
                seen.push(key);
                return Some((s, pos));
            }
        }
    }

    /// Where the abbreviation ends if it matches at `pos`.
    fn match_at(&self, pos: usize) -> Option<usize> {
        match_at(self.t, pos, self.abbrev, self.ic)
    }

    /// The end of a match of the abbreviation and one more word or symbol
    /// character at `pos`.
    fn match_with_constituent(&self, pos: usize) -> Option<usize> {
        let e = self.match_at(pos)?;
        let c = self.t.char_at(e).filter(|&c| (self.sym)(c))?;
        Some(e + c.len_utf8())
    }

    /// Whether a match can start with `c`. An empty abbreviation (the
    /// prompt's last word ending where the input starts) matches before
    /// any word or symbol character.
    fn may_start(&self, c: char) -> bool {
        self.abbrev.first().is_none_or(|&f| fold(c, self.ic) == f)
    }

    /// The match ending by `from` that starts last (`re-search-backward`).
    fn backward(&self, from: usize) -> Option<Range<usize>> {
        self.t
            .chars_before(from)
            .filter(|&(_, c)| self.may_start(c))
            .find_map(|(p, _)| {
                let e = self.match_with_constituent(p)?;
                (e <= from).then_some(p..e)
            })
    }

    /// The first match at or after `from` (`re-search-forward`).
    fn forward(&self, from: usize) -> Option<Range<usize>> {
        self.t
            .chars_from(from)
            .filter(|&(_, c)| self.may_start(c))
            .find_map(|(p, _)| self.match_with_constituent(p).map(|e| p..e))
    }
}

/// `c` as case-insensitive matching compares it.
fn fold(c: char, ic: bool) -> char {
    if !ic {
        return c;
    }
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(x), None) => x,
        _ => c,
    }
}

/// Where `s` (folded) ends if it matches the text at `pos`.
fn match_at(t: &Text, pos: usize, s: &[char], ic: bool) -> Option<usize> {
    let mut end = pos;
    let mut chars = t.chars_from(pos);
    for &want in s {
        let (p, c) = chars.next()?;
        if fold(c, ic) != want {
            return None;
        }
        end = p + c.len_utf8();
    }
    Some(end)
}

/// The start of the run of word and symbol characters ending at `pos`,
/// not going back past `floor` (`dabbrev--goto-start-of-abbrev`). From
/// inside a prompt, it doesn't move.
fn symbol_start(t: &Text, pos: usize, sym: &impl Fn(char) -> bool, floor: usize) -> usize {
    if pos <= floor {
        return pos;
    }
    t.chars_before(pos)
        .take_while(|&(p, c)| p >= floor && sym(c))
        .last()
        .map_or(pos, |(p, _)| p)
}

/// The end of the run of word and symbol characters starting at `pos`.
fn symbol_end(t: &Text, pos: usize, sym: &impl Fn(char) -> bool) -> usize {
    t.chars_from(pos)
        .take_while(|&(_, c)| sym(c))
        .last()
        .map_or(pos, |(p, c)| p + c.len_utf8())
}

/// The text `s` that `dabbrev-expand` replaces: the nearest match ending
/// by point in the current buffer (`search-backward`).
fn replaced_range(ed: &Editor, s: &str) -> Result<Range<usize>, CmdError> {
    let ic = ed.get::<s::CaseFoldSearch>();
    let st = SearchText::new(ed, &Source::Buffer(ed.current));
    let t = st.text();
    let folded: Vec<char> = s.chars().map(|c| fold(c, ic)).collect();
    // An empty abbreviation matches at point itself.
    let r = if folded.is_empty() {
        st.point..st.point
    } else {
        t.chars_before(st.point)
            .find_map(|(p, _)| {
                match_at(t, p, &folded, ic)
                    .filter(|&e| e <= st.point)
                    .map(|e| p..e)
            })
            .ok_or_else(|| CmdError::user(format!("Search failed: \"{s}\"")))?
    };
    // An abbreviation taken from the prompt can't be replaced.
    if r.start < st.offset {
        return Err(CmdError::user("Text is read-only"));
    }
    Ok(r.start - st.offset..r.end - st.offset)
}

/// `dabbrev--substitute-expansion`: replaces `old` (or the abbreviation)
/// before point with `expansion`, adjusting its case to the
/// abbreviation's. Returns the range replaced and the text put there.
fn substitute(
    ed: &mut Editor,
    old: Option<&str>,
    st: &mut Dabbrev,
    expansion: &str,
    ic: bool,
) -> Result<(Range<usize>, String), CmdError> {
    let abbrev = st.abbrev.as_str();
    let lower = |s: &str| s.to_lowercase();
    let upper = |s: &str| s.to_uppercase();
    let mut case_replace = ic && ed.get::<s::CaseReplace>();
    let abbrev_len = abbrev.chars().count();
    let abbrev_lower = abbrev == lower(abbrev);
    // The expansion keeps its own case if its case is mixed, or if the
    // abbreviation's case is mixed or a single capital, as long as the
    // abbreviation matches its start exactly. An abbreviation without
    // letters leaves it alone too.
    match abbrev.chars().position(char::is_alphabetic) {
        None => case_replace = false,
        Some(first_letter) => {
            let rest: String = expansion.chars().skip(1).collect();
            let rest_one_case = rest == lower(&rest) || rest == upper(&rest);
            let abbrev_plain =
                abbrev_lower || (abbrev == upper(abbrev) && abbrev_len - first_letter > 1);
            let prefix: String = expansion.chars().take(abbrev_len).collect();
            if !(rest_one_case && abbrev_plain) && prefix == abbrev {
                case_replace = false;
            }
        }
    }
    if abbrev_lower && expansion == lower(expansion) {
        case_replace = false;
    }
    let range = replaced_range(ed, old.unwrap_or(abbrev))?;
    // Downcased, then cased like the text it replaces (`replace-match`).
    let mut new = if case_replace {
        lower(expansion)
    } else {
        expansion.to_string()
    };
    // dabbrev saves point even when it coincides with the insertion.
    // Undo in a region starting just after the expansion can select
    // the position without selecting any of the replaced text.
    ed.cur_mut().text.record_undo_point();
    let action = case_replace.then(|| case_action(&ed.slice(range.clone()), ed.word_punct()));
    ed.replace(range.clone(), &new)?;
    if let Some(action) = action {
        st.upper = match action {
            CaseAction::AllCaps => Some(true),
            CaseAction::NoChange if abbrev_lower => Some(false),
            _ => None,
        };
        if action != CaseAction::NoChange {
            // Case conversion is a separate change. Undoing it puts
            // the expansion marker before the restored abbreviation.
            let end = range.start + new.len();
            new = apply_case(&new, action, ed.word_punct());
            ed.replace_in_place(range.start..end, &new)?;
        }
    }
    ed.set_point(range.start + new.len());
    Ok((range, new))
}

#[cfg(test)]
mod tests {
    use super::{Search, constituent};
    use crate::buffer::Mode;
    use crate::testing::Harness;
    use noel_text::Text;

    // In the minibuffer, a prompt ending in a word character with no
    // input before point leaves an empty abbreviation, which matches any
    // word, as Emacs's regexp for it does. No noel prompt ends so, so
    // neither oracle can show it.
    #[test]
    fn an_empty_abbreviation_matches_any_word() {
        let t = Text::from_str("foo bar ");
        let search = Search {
            t: &t,
            abbrev: &[],
            ic: true,
            sym: &constituent(Mode::Text),
            floor: 0,
        };
        let mut seen = Vec::new();
        assert_eq!(
            search.next(t.len(), true, true, &mut seen),
            Some(("bar".to_string(), 4))
        );
        assert_eq!(
            search.next(0, false, true, &mut seen),
            Some(("foo".to_string(), 3))
        );
    }

    // The batch oracle puts every buffer but the first file's in text
    // mode, so it can't show that dabbrev searches the buffers in the
    // same major mode before the others.
    #[test]
    fn same_mode_buffers_first() {
        let h = Harness::new()
            .file("a.rs", "fo")
            .file("c.rs", "foo_rust\n")
            .file("b.txt", "foo_text\n")
            .keys("C-x C-f c.rs RET C-x C-f b.txt RET C-x b a.rs RET C-e M-/");
        let names: Vec<&str> =
            h.ed.buffer_list
                .iter()
                .map(|&b| h.ed.buf(b).name.as_str())
                .collect();
        assert_eq!(names[..3], ["a.rs", "b.txt", "c.rs"]);
        assert_eq!(h.text(), "foo_rust");
        assert_eq!(h.message().as_deref(), Some("Expansion found in ‘c.rs’"));
        let h = h.keys("M-/");
        assert_eq!(h.text(), "foo_text");
        assert_eq!(h.message().as_deref(), Some("Expansion found in ‘b.txt’"));
    }
}
