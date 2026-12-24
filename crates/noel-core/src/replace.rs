//! Replacing (design §16): `perform-replace`'s loop for `query-replace`,
//! `query-replace-regexp`, `replace-string` and `replace-regexp`, Emacs's
//! case conversion of replacements, and the line commands that search.

use std::ops::Range;
use std::time::{Duration, Instant};

use noel_text::{Insertion, MarkerId, Match, Regex, Text};

use crate::buffer::{BufferId, Mode};
use crate::command::{CmdError, PrefixArg};
use crate::commands::motion::is_word_char_in;
use crate::editor::{Editor, Input};
use crate::isearch::{RegexpFunction, char_description, regexp_quote};
use crate::key::Key;
use crate::settings::s;
use crate::window::WindowId;

/// How `replace-match` changes a replacement's case to fit the text it
/// replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseAction {
    NoChange,
    AllCaps,
    /// Capitalize the initial of each word, leaving the rest as it is.
    CapInitial,
}

/// Decides the case conversion from the matched text, as Emacs's
/// `replace-match` does with FIXEDCASE nil.
pub fn case_action(matched: &str, punct: &str) -> CaseAction {
    let mut prev_word = false;
    let (mut some_lower, mut some_upper, mut some_nonupper_initial, mut multiletter) =
        (false, false, false, false);
    for c in matched.chars() {
        if c.is_lowercase() {
            some_lower = true;
            if prev_word {
                multiletter = true;
            } else {
                some_nonupper_initial = true;
            }
        } else if c.is_uppercase() {
            some_upper = true;
            if prev_word {
                multiletter = true;
            }
        } else if !prev_word {
            // A caseless word initial counts as lowercase.
            some_nonupper_initial = true;
        }
        prev_word = is_word_char_in(c, punct);
    }
    if !some_lower && multiletter {
        CaseAction::AllCaps
    } else if !some_nonupper_initial && multiletter {
        CaseAction::CapInitial
    } else if !some_nonupper_initial && some_upper {
        CaseAction::AllCaps
    } else {
        CaseAction::NoChange
    }
}

/// Applies a case conversion (`upcase-region` or `upcase-initials-region`).
pub fn apply_case(s: &str, action: CaseAction, punct: &str) -> String {
    match action {
        CaseAction::NoChange => s.to_string(),
        CaseAction::AllCaps => s.to_uppercase(),
        CaseAction::CapInitial => {
            let mut out = String::new();
            let mut prev_word = false;
            for c in s.chars() {
                if prev_word {
                    out.push(c);
                } else {
                    out.extend(c.to_uppercase());
                }
                prev_word = is_word_char_in(c, punct);
            }
            out
        }
    }
}

/// Expands `\&`, `\N` and `\\` in a regexp replacement for match `m`.
pub fn substitute(newtext: &str, m: &Match, text: &Text) -> Result<String, CmdError> {
    let mut out = String::new();
    let mut chars = newtext.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('&') => out.push_str(&text.slice_string(m.range())),
            Some('\\') => out.push('\\'),
            Some(d @ '1'..='9') => {
                let g = d.to_digit(10).unwrap() as usize;
                if let Some(r) = m.group(g) {
                    out.push_str(&text.slice_string(r));
                } else if g >= m.len() && g > 0 {
                    // Like Emacs, a group beyond the regexp's is an error;
                    // an unmatched group is empty.
                    if g > m.len() - 1 {
                        return Err(CmdError::user(format!(
                            "replace-match subexpression does not exist: {g}"
                        )));
                    }
                }
            }
            Some('?') => {
                return Err(CmdError::user("noel doesn't support \\? in replacements"));
            }
            Some(',') => {
                return Err(CmdError::user(
                    "noel doesn't support \\, (Lisp expressions) in replacements",
                ));
            }
            _ => return Err(CmdError::user("Invalid use of `\\' in replacement text")),
        }
    }
    Ok(out)
}

/// The text that replaces match `m` (`match-substitute-replacement`).
fn replacement(
    newtext: &str,
    literal: bool,
    fixedcase: bool,
    m: &Match,
    text: &Text,
    punct: &str,
) -> Result<String, CmdError> {
    let s = if literal {
        newtext.to_string()
    } else {
        substitute(newtext, m, text)?
    };
    Ok(if fixedcase {
        s
    } else {
        apply_case(&s, case_action(&text.slice_string(m.range()), punct), punct)
    })
}

/// What `query-replace` highlights while it asks: the current match and
/// its groups, and lazily, the other matches.
#[derive(Clone, Debug)]
pub struct ReplaceHighlight {
    pub buffer: BufferId,
    pub current: Range<usize>,
    pub groups: Vec<Range<usize>>,
    regex: Regex,
    /// Only matches at word or symbol boundaries count (`C-u M-%`, or
    /// `M-%` from a word or symbol search), with the string replaced.
    delimited: Option<(RegexpFunction, String)>,
    /// The region being replaced in, if any.
    range: Option<Range<usize>>,
}

/// An answer to `query-replace`'s question (`query-replace-map`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Act,
    Skip,
    EditReplacement,
    EditReplacementExactCase,
    ActAndShow,
    Exit,
    ActAndExit,
    Edit,
    DeleteAndEdit,
    Recenter,
    Automatic,
    Backup,
    Undo,
    UndoAll,
    Help,
    ScrollUp,
    ScrollDown,
    ScrollOtherWindow,
    ScrollOtherWindowDown,
    /// `Y` replacing many buffers: this and all the rest, unasked.
    AutomaticAll,
    /// `N` replacing many buffers: on to the next.
    ExitCurrent,
}

/// What a key answers; `multi` when replacing many buffers
/// (`multi-query-replace-map`).
fn answer(k: Key, multi: bool) -> Option<Answer> {
    use Answer::*;
    let k = k.to_string();
    if multi {
        match k.as_str() {
            "Y" => return Some(AutomaticAll),
            "N" => return Some(ExitCurrent),
            _ => {}
        }
    }
    Some(match k.as_str() {
        "SPC" | "y" | "Y" => Act,
        "DEL" | "<deletechar>" | "<backspace>" | "n" | "N" => Skip,
        "e" => EditReplacement,
        "E" => EditReplacementExactCase,
        "," => ActAndShow,
        "q" | "RET" => Exit,
        "." => ActAndExit,
        "C-r" => Edit,
        "C-w" => DeleteAndEdit,
        "C-l" => Recenter,
        "!" => Automatic,
        "^" => Backup,
        "u" => Undo,
        "U" => UndoAll,
        "C-h" | "<f1>" | "?" => Help,
        "C-v" | "<next>" => ScrollUp,
        "M-v" | "<prior>" => ScrollDown,
        "C-M-v" | "M-<next>" => ScrollOtherWindow,
        "C-M-S-v" | "M-<prior>" => ScrollOtherWindowDown,
        _ => return None,
    })
}

/// One match `perform-replace` passed: where point was, whether it was
/// replaced, its range (of the replacement, if replaced), the text that
/// matched and what replaced it.
#[derive(Clone, Debug)]
struct StackEntry {
    point: usize,
    replaced: bool,
    m: Match,
    search_str: String,
    next_repl: String,
}

/// What the next iteration starts from.
enum Again {
    /// Search again, accepting a match right at point.
    Accept,
    /// Move one character before searching (after an empty match).
    No,
    /// This match, found before the replacement changed the text.
    Next(Match),
}

/// The arguments of `perform-replace`.
pub struct Replace {
    pub from: String,
    pub to: String,
    pub query: bool,
    pub regexp: bool,
    /// Match whole words (`C-u M-%`), or the words or symbols of a word or
    /// symbol search that `M-%` in isearch continues.
    pub delimited: Option<RegexpFunction>,
    /// The region to replace in.
    pub region: Option<Range<usize>>,
    pub backward: bool,
    /// Case folding when the caller decided it (isearch's `M-%`).
    pub case_fold: Option<bool>,
    /// One of many buffers replaced in turn (`C-x p r`), where `Y` and `N`
    /// answer for the rest too.
    pub multi: bool,
}

/// How replacing in one of many buffers ended.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReplaceOutcome {
    /// Go on to the next buffer: not quit, or `Y` or `N` answered
    /// (`perform-replace`'s value).
    pub go_on: bool,
    /// `Y`: the rest are replaced unasked.
    pub all: bool,
}

/// Whether match `m` is at the word or symbol boundaries a delimited
/// replace needs in a buffer in `mode`.
/// As in Emacs, which searches with `isearch-nonincremental`, the last
/// word's end is never lax.
fn at_bounds(delimited: Option<(RegexpFunction, &str)>, t: &Text, m: &Match, mode: Mode) -> bool {
    delimited.is_none_or(|(f, from)| f.at_bounds(from, false, mode, t, m))
}

impl Editor {
    /// The replacement in buffer `b` of match `m` by `text` (already
    /// substituted); point goes to the end of the new text, or its start
    /// going backward. Returns the new text's range.
    fn replace_range(
        &mut self,
        r: Range<usize>,
        text: &str,
        backward: bool,
    ) -> Result<Range<usize>, CmdError> {
        let start = r.start;
        // As in Emacs's `replace-match`, markers at the end of a match end
        // up after the new text, and those in it at its start; the text
        // for an empty match is inserted, which moves only the markers
        // that advance on insertion.
        self.cur_mut()
            .text
            .replace(r, text)
            .map_err(|e| CmdError::Internal(e.into()))?;
        let end = start + text.len();
        self.set_point(if backward { start } else { end });
        Ok(start..end)
    }

    /// Searches for the next match from point, bounded by `limit`. With
    /// `delimited`, only matches at word or symbol boundaries count.
    fn replace_search(
        &self,
        re: &Regex,
        limit: Option<usize>,
        backward: bool,
        delimited: Option<(RegexpFunction, &str)>,
    ) -> Option<Match> {
        let t = &self.cur().text;
        let mut pt = self.point();
        loop {
            let m = if backward {
                t.search_backward(re, pt, limit.unwrap_or(t.point_min()))
            } else {
                t.search_forward(re, pt, limit.unwrap_or(t.point_max()).max(pt))
            }?;
            if at_bounds(delimited, t, &m, self.cur().mode) {
                return Some(m);
            }
            pt = if backward {
                if m.end() <= t.point_min() {
                    return None;
                }
                t.prev_char_pos(m.end())
            } else {
                if m.start() >= t.point_max() {
                    return None;
                }
                t.next_char_pos(m.start())
            };
        }
    }

    /// The FROM question and the actual search use the same pattern
    /// and syntax table. An unfinished regexp can be invalid while typed.
    fn replace_regexp(
        &self,
        buffer: BufferId,
        from: &str,
        regexp: bool,
        case_fold: bool,
    ) -> Result<Regex, CmdError> {
        let pattern = if regexp {
            from.to_string()
        } else {
            regexp_quote(from)
        };
        let mode = self.buf(buffer).mode;
        Regex::new_with_syntax(
            &pattern,
            case_fold,
            mode.word_punct(),
            crate::commands::sexp::symbol_chars(mode),
        )
        .map_err(|e| CmdError::user(e.message))
    }

    /// `perform-replace`.
    pub fn perform_replace(&mut self, args: Replace) -> Result<ReplaceOutcome, CmdError> {
        self.perform_replace_with_mark(args, None)
    }

    pub(crate) fn perform_replace_with_mark(
        &mut self,
        args: Replace,
        mark: Option<usize>,
    ) -> Result<ReplaceOutcome, CmdError> {
        let case_fold = args.case_fold.unwrap_or_else(|| {
            let fold = self.get::<s::CaseFoldSearch>();
            if fold {
                noel_text::regex::no_upper_case(&args.from, args.regexp)
            } else {
                false
            }
        });
        let nocasify = !(self.get::<s::CaseReplace>() && case_fold);
        let literal = !args.regexp;
        let re = match args.delimited {
            Some(f) => f.regex(&args.from, self.cur().mode, case_fold),
            None => self.replace_regexp(self.current, &args.from, args.regexp, case_fold)?,
        };
        let backward = args.backward;
        // Track both ends for redisplay and the search limit, including
        // during recursive edits where the original buffer may be killed.
        let origin = self.current;
        let held = self.held_markers.len();
        let region = args.region.as_ref().map(|r| {
            self.set_point(if backward { r.end } else { r.start });
            self.deactivate_mark_now();
            [r.start, r.end].map(|p| {
                let m = self.cur_mut().text.add_marker(p, Insertion::StayBefore);
                self.held_markers.push((origin, m));
                m
            })
        });
        self.push_mark(mark.unwrap_or_else(|| self.point()), false, false);
        let result = self.perform_replace_loop(&args, &re, region, nocasify, literal);
        self.held_markers.truncate(held);
        if let Some(markers) = region
            && let Some(b) = self.buffers.get_mut(origin)
        {
            for m in markers {
                b.text.remove_marker(m);
            }
        }
        self.replace_highlight = None;
        let (count, outcome) = result?;
        if self.unread.is_empty() {
            let s = if count == 1 { "" } else { "s" };
            self.message(format!("Replaced {count} occurrence{s}"));
        }
        Ok(outcome)
    }

    /// Suspend the query while a command loop can change any part of
    /// the buffer. Both ends stay before insertions. Thus an insertion
    /// at the start belongs to the match, one at the end does not.
    fn edit_match(
        &mut self,
        current: &mut Match,
        stack: &mut Vec<StackEntry>,
    ) -> Result<(), CmdError> {
        let origin = self.current;
        let window = self.selected;
        let held = self.held_markers.len();
        let mut markers = std::collections::BTreeMap::new();
        let point = self.point();
        let mut positions = vec![point];
        for m in std::iter::once(&*current).chain(stack.iter().map(|e| &e.m)) {
            for group in (0..m.len()).filter_map(|i| m.group(i)) {
                positions.extend([group.start, group.end]);
            }
        }
        positions.extend(stack.iter().map(|e| e.point));
        if positions.iter().any(|&p| !self.cur().text.is_valid_pos(p)) {
            return Err(CmdError::user("Match data out of range"));
        }
        for p in positions {
            markers.entry(p).or_insert_with(|| {
                let m = self.cur_mut().text.add_marker(p, Insertion::StayBefore);
                self.held_markers.push((origin, m));
                m
            });
        }
        self.replace_highlight = None;
        self.clear_message();
        self.echo.message_faces = None;
        self.set_point(current.start());
        let result = self.recursive_edit();
        self.held_markers.truncate(held);
        let Some(buf) = self.buffers.get_mut(origin) else {
            return Err(CmdError::user("Marker does not point anywhere"));
        };
        let held_count = markers.len();
        let mut updated = std::collections::BTreeMap::new();
        for (p, m) in markers {
            if let Some(new) = buf.text.marker(m) {
                updated.insert(p, new);
                buf.text.remove_marker(m);
            }
        }
        if self.windows.contains_key(window) && window != self.selected {
            self.select_window(window);
        }
        if self.current != origin {
            crate::commands::buffers::switch_to_buffer_in_selected(self, origin);
        }
        if let Err(e) = result {
            if let Some(&p) = updated.get(&current.start()) {
                self.set_point(p);
            }
            return Err(e);
        }
        let t = &self.cur().text;
        if updated.len() != held_count || updated.values().any(|&p| p != t.clip(p)) {
            return Err(CmdError::user("Match data out of range"));
        }
        let map = |p: usize| updated[&p];
        *current = current.map_positions(map);
        // A recursive edit may have overwritten an earlier replacement.
        // Never undo into text that no longer belongs to the query.
        stack.retain_mut(|entry| {
            entry.point = map(entry.point);
            entry.m = entry.m.map_positions(map);
            let expected = if entry.replaced {
                &entry.next_repl
            } else {
                &entry.search_str
            };
            t.slice_string(entry.m.range()) == *expected
        });
        self.set_point(map(point));
        Ok(())
    }

    fn perform_replace_loop(
        &mut self,
        args: &Replace,
        re: &Regex,
        region: Option<[MarkerId; 2]>,
        nocasify: bool,
        literal: bool,
    ) -> Result<(usize, ReplaceOutcome), CmdError> {
        let backward = args.backward;
        // Word and symbol searches check the match's ends too.
        let bounds = args.delimited.map(|f| (f, args.from.as_str()));
        // How the question names a word or symbol search.
        let delimited = args
            .delimited
            .map_or(String::new(), |f| format!("{} ", f.name()));
        let punct = self.word_punct();
        let mut query = args.query;
        let mut next_replacement = args.to.clone();
        let mut keep_going = true;
        // `Y` or `N` answered, replacing many buffers; or `Y` answered in
        // a buffer before, so that there are no more questions here.
        let mut multi_buffer = args.multi && !args.query;
        let mut all = false;
        let mut stack: Vec<StackEntry> = Vec::new();
        let mut count = 0usize;
        let mut again = Again::Accept;
        let mut last_was_undo = false;
        let mut last_was_act_and_show = false;
        // `C-l` cycles only through consecutive `C-l` answers.
        let mut last_recenter = false;
        self.cur_mut().text.undo_boundary();
        let range = |ed: &Editor| {
            region.map(|[lo, hi]| {
                let t = &ed.cur().text;
                t.clip(t.marker_pos(lo))..t.clip(t.marker_pos(hi))
            })
        };
        while keep_going {
            let pt = self.point();
            let len = self.text_len();
            let l = range(self).map(|r| if backward { r.start } else { r.end });
            if backward {
                if pt == self.point_min() || l.is_some_and(|l| pt <= l) {
                    break;
                }
            } else if pt >= len || l.is_some_and(|l| pt >= l) {
                break;
            }
            let found = match std::mem::replace(&mut again, Again::Accept) {
                Again::Next(m) => {
                    self.set_point(if backward { m.start() } else { m.end() });
                    Some(m)
                }
                Again::Accept => self.replace_search(re, l, backward, bounds),
                Again::No => {
                    let t = &self.cur().text;
                    let can = if backward {
                        pt > t.point_min() + 1 && l.is_none_or(|l| pt - 1 > l)
                    } else {
                        pt + 1 < len && l.is_none_or(|l| pt + 1 < l)
                    };
                    if !can {
                        None
                    } else {
                        let p = if backward {
                            t.prev_char_pos(pt)
                        } else {
                            t.next_char_pos(pt)
                        };
                        self.set_point(p);
                        let m = self.replace_search(re, l, backward, bounds);
                        if m.is_none() {
                            self.set_point(pt);
                        }
                        m
                    }
                }
            };
            let Some(mut real) = found else { break };
            if backward {
                self.set_point(real.start());
            } else {
                self.set_point(real.end());
            }
            let nonempty = real.start() != real.end();
            // A regexp's next match is found now, since the replacement
            // can change whether it's adjacent.
            again = if !nonempty {
                Again::No
            } else if literal || backward {
                Again::Accept
            } else {
                let t = &self.cur().text;
                match t.match_at(re, self.point(), t.point_max()) {
                    Some(m) if m.start() != m.end() => Again::Next(m),
                    _ => Again::No,
                }
            };
            if !query {
                let new = replacement(
                    &next_replacement,
                    literal,
                    nocasify,
                    &real,
                    &self.cur().text,
                    punct,
                )?;
                let old = real.range();
                let r = self.replace_range(old.clone(), &new, backward)?;
                shift_again(&mut again, old, r.end);
                count += 1;
                continue;
            }
            self.cur_mut().text.undo_boundary();
            let mut done = false;
            let mut replaced = false;
            let mut deleted = false;
            let mut update_stack = true;
            let mut search_string_replaced = String::new();
            let mut next_replacement_replaced = String::new();
            while !done {
                if last_was_undo && args.regexp {
                    last_was_undo = false;
                    let t = &self.cur().text;
                    if let Some(m) = t.match_at(re, real.start(), t.point_max()) {
                        real = m;
                    }
                }
                self.replace_highlight = Some(ReplaceHighlight {
                    buffer: self.current,
                    current: real.range(),
                    groups: if args.regexp {
                        (1..real.len()).filter_map(|g| real.group(g)).collect()
                    } else {
                        Vec::new()
                    },
                    regex: re.clone(),
                    delimited: args.delimited.map(|f| (f, args.from.clone())),
                    range: range(self),
                });
                search_string_replaced = self.cur().text.slice_string(real.range());
                let presentation = replacement(
                    &next_replacement,
                    literal,
                    nocasify,
                    &real,
                    &self.cur().text,
                    punct,
                )?;
                next_replacement_replaced = presentation.clone();
                let msg = format!(
                    "Query replacing {}{}{}{} with {}: (? for help) ",
                    if backward { "backward " } else { "" },
                    delimited,
                    if args.regexp { "regexp " } else { "" },
                    char_description(&args.from),
                    char_description(&presentation),
                );
                self.echo.message = Some(msg.clone());
                self.echo.message_faces =
                    Some((msg.clone(), vec![(0..msg.len(), "minibuffer-prompt")]));
                self.needs_redisplay = true;
                let key = self.read_key(None)?;
                let Some(a) = answer(key, args.multi) else {
                    // Any other key ends the replacing and is read again.
                    keep_going = false;
                    self.unread.push_front(Input::Key(key));
                    if self.kmacro.recording.is_some() {
                        // It was recorded when read; the command loop will
                        // read it again.
                        if let Some(rec) = &mut self.kmacro.recording {
                            rec.pop();
                        }
                    }
                    break;
                };
                match a {
                    Answer::Help => {
                        let text = format!(
                            "Query replacing {}{}{}{} with {}.\n\n{}",
                            if backward { "backward " } else { "" },
                            delimited,
                            if args.regexp { "regexp " } else { "" },
                            args.from,
                            next_replacement,
                            HELP
                        );
                        crate::commands::help::show_help(self, &text);
                    }
                    Answer::Exit => {
                        keep_going = false;
                        done = true;
                    }
                    Answer::ExitCurrent => {
                        multi_buffer = true;
                        keep_going = false;
                        done = true;
                    }
                    Answer::Backup => match stack.pop() {
                        Some(elt) => {
                            self.set_point(elt.point);
                            replaced = elt.replaced;
                            real = elt.m;
                        }
                        None => {
                            self.momentary("No previous match");
                        }
                    },
                    Answer::Undo | Answer::UndoAll => {
                        if stack.is_empty() {
                            self.momentary("Nothing to undo");
                        } else {
                            let mut idx = 0;
                            let mut stack_len = stack.len();
                            let mut num = 0;
                            while idx < stack_len
                                && !stack.is_empty()
                                && (!replaced || last_was_act_and_show)
                            {
                                let elt = stack[stack.len() - 1 - idx].clone();
                                idx += 1;
                                replaced = elt.replaced;
                                let (search, last_repl) = if replaced {
                                    (elt.next_repl.clone(), elt.search_str.clone())
                                } else {
                                    (elt.search_str.clone(), elt.next_repl.clone())
                                };
                                last_was_act_and_show = false;
                                if idx == stack_len && !replaced && num == 0 {
                                    self.momentary("Nothing to undo");
                                }
                                if replaced {
                                    let keep = stack.len() - idx;
                                    stack.truncate(keep);
                                    self.set_point(elt.point);
                                    let start = elt.m.start();
                                    let old = start..start + search.len();
                                    let r = self.replace_range(old, &last_repl, backward)?;
                                    count -= 1;
                                    real = Match::from_range(r);
                                    if args.regexp {
                                        next_replacement = elt.next_repl.clone();
                                    }
                                    if a == Answer::UndoAll {
                                        replaced = false;
                                        stack_len -= idx;
                                        idx = 0;
                                        num += 1;
                                    }
                                }
                            }
                            if a == Answer::UndoAll && num > 0 {
                                let s = if num == 1 { "" } else { "s" };
                                self.momentary(&format!("Undid {num} replacement{s}"));
                            }
                        }
                        replaced = false;
                        last_was_undo = true;
                        last_was_act_and_show = false;
                    }
                    Answer::Act | Answer::ActAndExit | Answer::Automatic | Answer::AutomaticAll => {
                        if !replaced {
                            let new = replacement(
                                &next_replacement,
                                literal,
                                nocasify,
                                &real,
                                &self.cur().text,
                                punct,
                            )?;
                            let old = real.range();
                            let r = self.replace_range(old.clone(), &new, backward)?;
                            shift_again(&mut again, old, r.end);
                            real = Match::from_range(r);
                            count += 1;
                        }
                        done = true;
                        replaced = true;
                        match a {
                            Answer::Act => update_stack = !last_was_act_and_show,
                            Answer::ActAndExit => keep_going = false,
                            Answer::AutomaticAll => {
                                query = false;
                                multi_buffer = true;
                                all = true;
                            }
                            _ => query = false,
                        }
                    }
                    Answer::ActAndShow => {
                        if !replaced {
                            let new = replacement(
                                &next_replacement,
                                literal,
                                nocasify,
                                &real,
                                &self.cur().text,
                                punct,
                            )?;
                            let old = real.range();
                            let r = self.replace_range(old.clone(), &new, backward)?;
                            shift_again(&mut again, old, r.end);
                            count += 1;
                            real = Match::from_range(r);
                            replaced = true;
                            last_was_act_and_show = true;
                            stack.push(StackEntry {
                                point: self.point(),
                                replaced,
                                m: real.clone(),
                                search_str: search_string_replaced.clone(),
                                next_repl: next_replacement_replaced.clone(),
                            });
                        }
                    }
                    Answer::Skip => {
                        done = true;
                        update_stack = !last_was_act_and_show;
                    }
                    Answer::Recenter => {
                        let saved = (self.this_command, self.last_command);
                        self.this_command = Some("recenter-top-bottom");
                        self.last_command = last_recenter.then_some("recenter-top-bottom");
                        crate::commands::scroll::recenter_top_bottom(self, PrefixArg::None)?;
                        (self.this_command, self.last_command) = saved;
                    }
                    Answer::Edit | Answer::DeleteAndEdit => {
                        if a == Answer::DeleteAndEdit {
                            let start = real.start();
                            self.replace_range(real.range(), "", false)?;
                            real = real.map_positions(|_| start);
                            replaced = true;
                            deleted = true;
                        }
                        self.edit_match(&mut real, &mut stack)?;
                        // Discard the old lookahead. A previously adjacent
                        // match may have moved or disappeared.
                        again = if !nonempty { Again::No } else { Again::Accept };
                        if args.regexp && nonempty && !backward {
                            let t = &self.cur().text;
                            again = match t.match_at(re, self.point(), t.point_max()) {
                                Some(m) if m.start() != m.end() => Again::Next(m),
                                _ => Again::No,
                            };
                        }
                    }
                    Answer::EditReplacement | Answer::EditReplacementExactCase => {
                        let exact = a == Answer::EditReplacementExactCase;
                        let prompt = format!(
                            "Edit replacement string{}: ",
                            if exact { " (exact case)" } else { "" }
                        );
                        let opts = crate::minibuffer::ReadOpts {
                            initial: next_replacement.clone(),
                            ..Default::default()
                        };
                        next_replacement = self.read_from_minibuffer(&prompt, opts)?;
                        if !replaced {
                            let new = replacement(
                                &next_replacement,
                                literal,
                                exact || nocasify,
                                &real,
                                &self.cur().text,
                                punct,
                            )?;
                            let old = real.range();
                            let r = self.replace_range(old.clone(), &new, backward)?;
                            shift_again(&mut again, old, r.end);
                            real = Match::from_range(r);
                            // Emacs doesn't count an edited replacement.
                            replaced = true;
                        }
                        next_replacement_replaced = next_replacement.clone();
                        done = true;
                    }
                    Answer::ScrollUp => {
                        let _ = crate::commands::scroll::scroll_up_command(self, PrefixArg::None);
                    }
                    Answer::ScrollDown => {
                        let _ = crate::commands::scroll::scroll_down_command(self, PrefixArg::None);
                    }
                    Answer::ScrollOtherWindow => {
                        let _ = crate::commands::scroll::scroll_other_window(self, PrefixArg::None);
                    }
                    Answer::ScrollOtherWindowDown => {
                        let _ = crate::commands::scroll::scroll_other_window_down(
                            self,
                            PrefixArg::None,
                        );
                    }
                }
                last_recenter = a == Answer::Recenter;
            }
            if update_stack && !deleted {
                stack.push(StackEntry {
                    point: self.point(),
                    replaced,
                    m: real.clone(),
                    search_str: search_string_replaced,
                    next_repl: next_replacement_replaced,
                });
            }
            self.replace_highlight = None;
        }
        let go_on = (keep_going && !stack.is_empty()) || multi_buffer;
        Ok((count, ReplaceOutcome { go_on, all }))
    }

    /// A message for a second, with a bell (`(ding 'no-terminate)` and
    /// `(sit-for 1)`).
    fn momentary(&mut self, msg: &str) {
        self.message(msg);
        self.frontend.bell();
        self.echo.temp_message = Some((msg.to_string(), Instant::now() + Duration::from_secs(1)));
    }

    fn replace_preview(&self, w: WindowId) -> Option<ReplaceHighlight> {
        let mini = self.mini.as_ref()?;
        let regexp = mini.replace_regexp?;
        if w != mini.selected_window {
            return None;
        }
        let from = self.minibuffer_contents();
        if from.is_empty() {
            return None;
        }
        let buffer = self.win(w).buffer;
        let case_fold = self.get_in::<s::CaseFoldSearch>(buffer)
            && noel_text::regex::no_upper_case(&from, regexp);
        let regex = self.replace_regexp(buffer, &from, regexp, case_fold).ok()?;
        let range = self
            .buf(buffer)
            .region()
            .filter(|r| !r.is_empty() && self.get_in::<s::TransientMarkMode>(buffer));
        Some(ReplaceHighlight {
            buffer,
            regex,
            range,
            current: 0..0,
            groups: Vec::new(),
            delimited: None,
        })
    }

    /// The faces `query-replace` puts on window `w`'s text.
    pub fn replace_faces(
        &self,
        w: WindowId,
        visible: Range<usize>,
    ) -> Vec<(Range<usize>, &'static str)> {
        let preview = self.replace_preview(w);
        let Some(h) = preview.as_ref().or(self.replace_highlight.as_ref()) else {
            return Vec::new();
        };
        if self.win(w).buffer != h.buffer {
            return Vec::new();
        }
        let t = &self.buf(h.buffer).text;
        let range = match &h.range {
            Some(r) => visible.start.max(r.start)..visible.end.min(r.end),
            None => visible,
        };
        let mut out = Vec::new();
        let mut pos = range.start;
        while pos <= range.end {
            let Some(m) = t.search_forward(&h.regex, pos, range.end.max(pos)) else {
                break;
            };
            if m.start() == m.end() {
                if m.end() >= range.end {
                    break;
                }
                pos = t.next_char_pos(m.end());
                continue;
            }
            let delimited = h.delimited.as_ref().map(|(f, s)| (*f, s.as_str()));
            if at_bounds(delimited, t, &m, self.buf(h.buffer).mode) {
                out.push((m.range(), "lazy-highlight"));
                pos = m.end();
            } else {
                // A match at the boundaries may overlap this one.
                pos = t.next_char_pos(m.start());
            }
        }
        out.push((h.current.clone(), "query-replace"));
        for (i, g) in h.groups.iter().enumerate() {
            let face = if i % 2 == 0 {
                "isearch-group-1"
            } else {
                "isearch-group-2"
            };
            out.push((g.clone(), face));
        }
        out
    }
}

/// After replacing `old` with text ending at `new_end`, moves the next
/// match found before the replacement by the change in length.
fn shift_again(again: &mut Again, old: Range<usize>, new_end: usize) {
    if let Again::Next(m) = again
        && m.start() >= old.end
    {
        let delta = new_end as isize - old.end as isize;
        *m = m.shifted(delta);
    }
}

/// The text `?` shows while replacing.
const HELP: &str = "\
Type SPC or `y' to replace this match and go on to the next,
DEL or `n' to skip it and go on to the next,
RET or `q' to stop,
`.' to replace this match and stop,
`,' to replace this match and stay here,
`!' to replace all the remaining matches without asking,
`^' to go back to the previous match,
`u' to undo the last replacement, `U' to undo them all,
`e' to edit the replacement, `E' to edit it keeping its case,
C-r to edit the buffer here, and C-M-c to go on,
C-w to delete the match and edit the buffer here,
C-l to recenter the window.
Any other key stops replacing and runs as a command.";

/// `C-u M-%` asks for whole words; `M--` replaces backward.
pub fn prefix_flags(arg: PrefixArg) -> (bool, bool) {
    match arg {
        PrefixArg::None => (false, false),
        PrefixArg::Minus => (false, true),
        _ => (true, false),
    }
}
