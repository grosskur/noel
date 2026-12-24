//! Incremental search (design §16). As in Emacs, isearch is a mode, not a
//! nested loop: starting it installs `isearch-mode-map` as an overriding
//! keymap, each isearch key runs an ordinary command, and a key the map
//! doesn't bind ends the search before its command runs (Emacs's
//! `isearch-pre-command-hook` with `search-exit-option` t). So
//! `last-command`, prefix arguments and keyboard macros work as they do
//! in Emacs.

use std::ops::Range;
use std::time::{Duration, Instant};

use noel_text::{Match, Regex, Text};

use crate::buffer::{BufferId, Mode};
use crate::command::{CmdError, CmdResult};
use crate::editor::Editor;
use crate::minibuffer::HistKind;
use crate::settings::s;
use crate::window::WindowId;

/// `search-ring-max`.
const SEARCH_RING_MAX: usize = 16;

/// `isearch-case-fold-search`: `t`, `nil`, or `yes` after `M-c` turned
/// folding on, which an uppercase letter doesn't turn off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    T,
    Nil,
    Yes,
}

impl Fold {
    pub fn folds(self) -> bool {
        self != Fold::Nil
    }
}

/// `isearch-adjusted`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adjusted {
    No,
    /// `t`: the prompt says `pending`.
    Pending,
    /// `toggle`, after `M-c` or `M-r`.
    Toggle,
}

/// One entry of the state stack that `DEL` pops (`isearch--state`).
#[derive(Clone, Debug)]
struct State {
    string: String,
    string_props: Option<SearchProps>,
    point: usize,
    success: bool,
    forward: bool,
    other_end: Option<usize>,
    error: Option<String>,
    wrapped: bool,
    barrier: usize,
    case_fold: Fold,
    match_data: Option<Match>,
}

/// The search in progress.
#[derive(Clone, Debug)]
pub struct Isearch {
    pub buffer: BufferId,
    pub window: WindowId,
    pub forward: bool,
    pub regexp: bool,
    /// Word or symbol search (`isearch-regexp-function`).
    pub regexp_function: Option<RegexpFunction>,
    /// The buffer's mode, whose syntax decides where words and symbols
    /// begin and end.
    pub mode: Mode,
    pub string: String,
    /// What the search ring remembers of the string, while it starts with
    /// one taken from the ring (Emacs's text properties on the string).
    pub string_props: Option<SearchProps>,
    pub success: bool,
    pub wrapped: bool,
    /// Where the last `C-s`/`C-r` started, for `\|` in regexps.
    pub barrier: usize,
    /// Point was moved for the next search (`isearch-adjusted`): by a
    /// regexp fallback, shown as `pending`, or by a toggle.
    pub adjusted: Adjusted,
    /// The string just grew by a yank, not typing.
    pub yank_flag: bool,
    pub error: Option<String>,
    /// The other end of the current match: its start searching forward.
    pub other_end: Option<usize>,
    /// Where the search started.
    pub opoint: usize,
    pub case_fold: Fold,
    /// The previous search's folding, for reusing its string.
    pub last_case_fold: Fold,
    pub just_started: bool,
    pub match_data: Option<Match>,
    cmds: Vec<State>,
    /// Where `C-w` continues from after a failure.
    yank_prev_point: Option<usize>,
    /// The search ring entry `M-p`/`M-n` reached.
    pub ring_ptr: Option<usize>,
    /// `RET` with an empty string reads one for a nonincremental search.
    pub nonincremental: bool,
    /// When lazy highlighting is due, and the matches it found.
    pub lazy_due: Option<Instant>,
    pub lazy: Vec<Range<usize>>,
    lazy_key: Option<LazyKey>,
}

/// What lazy highlighting was computed for: the string, regexp, word or
/// symbol, case folding, the window's range, and the text's tick.
type LazyKey = (
    String,
    bool,
    Option<RegexpFunction>,
    bool,
    Range<usize>,
    u64,
);

/// `isearch-text-char-description`: control characters as `^X`.
pub fn char_description(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\u{0}'..='\u{1f}' => {
                out.push('^');
                out.push((c as u8 + 64) as char);
            }
            '\u{7f}' => out.push_str("^?"),
            c => out.push(c),
        }
    }
    out
}

/// `regexp-quote`.
pub fn regexp_quote(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, '[' | '*' | '.' | '\\' | '?' | '+' | '^' | '$') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// What a search ring entry remembers of its search: its case folding,
/// and, in the ring of searches that aren't for regexps, whether it was
/// for words or symbols.
#[derive(Clone, Copy, Debug)]
pub struct SearchProps {
    pub case_fold: Fold,
    pub regexp_function: Option<RegexpFunction>,
}

/// What the search string stands for besides itself
/// (`isearch-regexp-function`): words or symbols separated by anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegexpFunction {
    /// `word-search-regexp` (`M-s w`).
    Word,
    /// `isearch-symbol-regexp` (`M-s _`, `M-s .`).
    Symbol,
}

impl RegexpFunction {
    /// Whether `c` is part of a word or symbol in `mode`.
    fn constituent(self, c: char, mode: Mode) -> bool {
        match self {
            RegexpFunction::Word => crate::commands::motion::is_word_char_in(c, mode.word_punct()),
            RegexpFunction::Symbol => crate::commands::sexp::symbol_constituent_in(mode, c),
        }
    }

    /// The search for `string` in `mode`: its words or symbols, separated
    /// by runs of other characters (`word-search-regexp`,
    /// `isearch-symbol-regexp`), as the mode has them. The boundaries
    /// Emacs puts at the ends are left to [`RegexpFunction::at_bounds`],
    /// as noel's `\<` and `\_<` don't know the mode's syntax.
    pub fn regex(self, string: &str, mode: Mode, case_fold: bool) -> Regex {
        if string.is_empty() {
            return Regex::literal("", case_fold, false);
        }
        let is_sep = |c: char| !self.constituent(c, mode);
        let words: Vec<&str> = string.split(is_sep).filter(|p| !p.is_empty()).collect();
        let mut ascii = mode.word_punct().to_string();
        if self == RegexpFunction::Symbol {
            ascii.push_str(crate::commands::sexp::symbol_chars(mode));
        }
        Regex::separated(
            &words,
            string.starts_with(is_sep),
            string.ends_with(is_sep),
            &ascii,
            self == RegexpFunction::Symbol,
            case_fold,
        )
    }

    /// Whether match `m` of [`RegexpFunction::regex`] starts and ends at
    /// a word or symbol boundary, where the string needs one: at a start
    /// that isn't separation, and at an end that isn't, unless `lax`, as
    /// while typing.
    pub fn at_bounds(self, string: &str, lax: bool, mode: Mode, text: &Text, m: &Match) -> bool {
        let inside = |c: Option<char>| c.is_some_and(|c| self.constituent(c, mode));
        let starts = string
            .chars()
            .next()
            .is_some_and(|c| self.constituent(c, mode));
        let ends = string
            .chars()
            .next_back()
            .is_some_and(|c| self.constituent(c, mode));
        let bad_start = starts && inside(text.char_before(m.start()));
        let bad_end = ends && !lax && inside(text.char_at(m.end()));
        !(bad_start || bad_end)
    }

    /// How prompts name the search (`isearch-message-prefix`'s part).
    pub fn name(self) -> &'static str {
        match self {
            RegexpFunction::Word => "word",
            RegexpFunction::Symbol => "symbol",
        }
    }
}

/// The first match of `re` from `pt` that `ok` accepts, trying again past
/// each one it doesn't.
pub fn search_until(
    text: &Text,
    re: &Regex,
    pt: usize,
    forward: bool,
    ok: impl Fn(&Match) -> bool,
) -> Option<Match> {
    let mut from = pt;
    loop {
        let m = search(text, re, from, forward)?;
        if ok(&m) {
            return Some(m);
        }
        from = if forward {
            if m.start() >= text.point_max() {
                return None;
            }
            text.next_char_pos(m.start())
        } else {
            if m.end() == text.point_min() {
                return None;
            }
            text.prev_char_pos(m.end())
        };
    }
}

impl Isearch {
    fn state(&self, point: usize) -> State {
        State {
            string: self.string.clone(),
            string_props: self.string_props,
            point,
            success: self.success,
            forward: self.forward,
            other_end: self.other_end,
            error: self.error.clone(),
            wrapped: self.wrapped,
            barrier: self.barrier,
            case_fold: self.case_fold,
            match_data: self.match_data.clone(),
        }
    }

    fn restore(&mut self, st: &State) {
        self.string = st.string.clone();
        self.string_props = st.string_props;
        self.success = st.success;
        self.forward = st.forward;
        self.other_end = st.other_end;
        self.error = st.error.clone();
        self.wrapped = st.wrapped;
        self.barrier = st.barrier;
        self.case_fold = st.case_fold;
        self.match_data = st.match_data.clone();
    }

    /// `isearch-fail-pos`: where the failing part of the string starts.
    pub fn fail_pos(&self) -> Option<usize> {
        if self.success && self.error.is_none() {
            return None;
        }
        let ok = self
            .cmds
            .iter()
            .rev()
            .find(|st| st.success && st.error.is_none());
        Some(match ok {
            Some(st)
                if st.string.len() < self.string.len() && self.string.starts_with(&st.string) =>
            {
                st.string.len()
            }
            _ => 0,
        })
    }

    /// Whether a match is at the boundaries a word or symbol search
    /// needs.
    fn at_bounds(&self, text: &Text, m: &Match, lax: bool) -> bool {
        self.regexp_function
            .is_none_or(|f| f.at_bounds(&self.string, lax, self.mode, text, m))
    }

    /// Compiles the search. Literal searches match spaces loosely
    /// (`isearch-lax-whitespace`); regexp searches don't.
    fn compile(&self) -> Result<Regex, noel_text::RegexError> {
        let fold = self.case_fold.folds();
        match self.regexp_function {
            Some(f) => Ok(f.regex(&self.string, self.mode, fold)),
            None if self.regexp => Regex::new_with_syntax(
                &self.string,
                fold,
                self.mode.word_punct(),
                crate::commands::sexp::symbol_chars(self.mode),
            ),
            None => Ok(Regex::literal(&self.string, fold, true)),
        }
    }

    /// `isearch-message-prefix`: `Failing wrapped I-search: `, or with
    /// `nonincremental`, `Search: `.
    pub fn prompt(&self, point: usize, nonincremental: bool) -> String {
        let mut m = String::new();
        if !self.success {
            m.push_str("failing ");
        }
        if self.adjusted == Adjusted::Pending {
            m.push_str("pending ");
        }
        if self.wrapped
            && (if self.forward {
                point > self.opoint
            } else {
                point < self.opoint
            })
        {
            m.push_str("over");
        }
        if self.wrapped {
            m.push_str("wrapped ");
        }
        if !self.success && !self.case_fold.folds() {
            m.push_str("case-sensitive ");
        }
        if let Some(f) = self.regexp_function {
            m.push_str(f.name());
            m.push(' ');
        } else if self.regexp {
            m.push_str("regexp ");
        }
        m.push_str(if nonincremental { "search" } else { "I-search" });
        if !self.forward {
            m.push_str(" backward");
        }
        m.push_str(": ");
        let mut chars = m.chars();
        let first = chars.next().unwrap().to_uppercase().collect::<String>();
        first + chars.as_str()
    }

    /// `isearch-message-suffix`.
    pub fn suffix(&self) -> String {
        self.error
            .as_ref()
            .map_or(String::new(), |e| format!(" [{e}]"))
    }
}

impl Editor {
    /// Starts isearch in the selected window (`isearch-mode`).
    pub fn isearch_mode(
        &mut self,
        forward: bool,
        regexp: bool,
        regexp_function: Option<RegexpFunction>,
    ) {
        let case_fold = if self.get::<s::CaseFoldSearch>() {
            Fold::T
        } else {
            Fold::Nil
        };
        let pt = self.point();
        let is = Isearch {
            buffer: self.current,
            window: self.selected,
            forward,
            regexp,
            regexp_function,
            mode: self.cur().mode,
            string: String::new(),
            success: true,
            wrapped: false,
            barrier: pt,
            adjusted: Adjusted::No,
            yank_flag: false,
            error: None,
            other_end: None,
            opoint: pt,
            case_fold,
            last_case_fold: self.last_isearch_case_fold.unwrap_or(case_fold),
            just_started: true,
            match_data: None,
            cmds: Vec::new(),
            yank_prev_point: None,
            ring_ptr: None,
            string_props: None,
            nonincremental: false,
            lazy_due: None,
            lazy: Vec::new(),
            lazy_key: None,
        };
        self.isearch = Some(is);
        self.overriding_map = self.keymaps.by_name("isearch-mode-map");
        self.isearch_push_state();
        self.isearch_update();
    }

    fn is(&mut self) -> &mut Isearch {
        self.isearch.as_mut().expect("isearch is active")
    }

    fn isearch_push_state(&mut self) {
        let pt = self.point();
        let st = self.is().state(pt);
        self.is().cmds.push(st);
    }

    fn isearch_pop_state(&mut self) {
        let is = self.is();
        is.cmds.pop();
        let st = is.cmds.last().cloned().expect("the first state stays");
        is.restore(&st);
        self.set_point(st.point);
    }

    /// Shows the prompt and schedules lazy highlighting (`isearch-update`).
    pub fn isearch_update(&mut self) {
        let pt = self.point();
        let Some(is) = &mut self.isearch else { return };
        // The prompt shows `pending` from this command, then it's reset.
        let prompt = is.prompt(pt, is.nonincremental);
        is.adjusted = Adjusted::No;
        is.yank_flag = false;
        // The message has the string's characters as they are; the echo
        // area shows control characters as `^X`.
        let shown = is.string.clone();
        let fail = is.fail_pos();
        let suffix = is.suffix();
        let text = format!("{prompt}{shown}{suffix}");
        let mut faces = vec![(0..prompt.len(), "minibuffer-prompt")];
        if let Some(f) = fail {
            faces.push((prompt.len() + f..prompt.len() + shown.len(), "isearch-fail"));
        }
        if !suffix.is_empty() {
            faces.push((text.len() - suffix.len()..text.len(), "minibuffer-prompt"));
        }
        // Lazy highlighting starts after `lazy-highlight-initial-delay`,
        // at once for strings of `lazy-highlight-no-delay-length` (3) or
        // more characters.
        let delay = if is.string.chars().count() >= 3 {
            Duration::ZERO
        } else {
            Duration::from_millis(250)
        };
        is.lazy_due = Some(Instant::now() + delay);
        self.echo.message = Some(text.clone());
        self.echo.message_faces = Some((text, faces));
        self.echo.posted_during_read = true;
        self.needs_redisplay = true;
    }

    /// `isearch-search`: searches for the string from point, updating
    /// success, the other end and the match data. A failure goes back to
    /// where the last state was.
    fn isearch_search(&mut self, lax: bool) {
        {
            let is = self.is();
            if is.case_fold == Fold::T && !noel_text::regex::no_upper_case(&is.string, is.regexp) {
                is.case_fold = Fold::Nil;
            }
            is.error = None;
        }
        let pt = self.point();
        let is = self.isearch.as_ref().unwrap();
        let forward = is.forward;
        let result = match is.compile() {
            Err(e) => {
                let msg =
                    if e.message.starts_with("Premature ") || e.message.starts_with("Unmatched ") {
                        "incomplete input".to_string()
                    } else {
                        e.message
                    };
                Err(msg)
            }
            Ok(re) => {
                let text = &self.buf(is.buffer).text;
                Ok(search_until(text, &re, pt, forward, |m| {
                    is.at_bounds(text, m, lax)
                }))
            }
        };
        let was_success = is.cmds.last().is_some_and(|st| st.success);
        match result {
            Ok(Some(m)) => {
                let (start, end) = (m.start(), m.end());
                let is = self.is();
                is.success = true;
                is.just_started = false;
                is.other_end = Some(if forward { start } else { end });
                is.match_data = Some(m);
                self.set_point(if forward { end } else { start });
            }
            Ok(None) => {
                let is = self.is();
                is.success = false;
                is.just_started = false;
            }
            Err(msg) => {
                let is = self.is();
                is.error = Some(msg);
                is.just_started = false;
            }
        }
        let is = self.isearch.as_ref().unwrap();
        if !is.success {
            // Ding if it failed this time after succeeding last time.
            if was_success {
                self.ding();
            }
            let back = self
                .isearch
                .as_ref()
                .unwrap()
                .cmds
                .last()
                .map(|st| st.point);
            if let Some(p) = back {
                self.set_point(p);
            }
        }
    }

    /// `isearch-search-and-update`, after the string grew.
    fn isearch_search_and_update(&mut self) {
        let pt = self.point();
        let is = self.isearch.as_ref().unwrap();
        if is.success || is.regexp {
            // Searching backward, text added at the end may still match at
            // point without moving, as long as the match doesn't extend
            // past where the search started.
            let mut done = false;
            if !is.forward && is.adjusted == Adjusted::No {
                let mut probe = is.clone();
                if probe.case_fold == Fold::T
                    && !noel_text::regex::no_upper_case(&probe.string, probe.regexp)
                {
                    probe.case_fold = Fold::Nil;
                }
                let text = &self.buf(is.buffer).text;
                if let Ok(re) = probe.compile()
                    && let Some(m) = text.match_at(&re, pt, text.len())
                    && probe.at_bounds(text, &m, true)
                    && (is.yank_flag || m.end() <= is.opoint.min(is.barrier))
                {
                    let end = m.end();
                    let is = self.is();
                    is.success = true;
                    is.error = None;
                    is.other_end = Some(end);
                    is.case_fold = probe.case_fold;
                    is.match_data = Some(m);
                    done = true;
                }
            }
            if !done {
                let is = self.isearch.as_ref().unwrap();
                if let Some(oe) = is.other_end
                    && is.adjusted == Adjusted::No
                {
                    let target = if is.forward {
                        oe
                    } else {
                        let len = self.buf(is.buffer).text.point_max();
                        is.opoint
                            .min(is.barrier)
                            .min(self.buf(is.buffer).text.next_char_pos(oe.min(len)))
                    };
                    self.set_point(target);
                }
                self.isearch_search(true);
            }
        }
        self.isearch_push_state();
        self.isearch_update();
    }

    /// Adds typed or yanked text to the string and searches
    /// (`isearch-process-search-string`).
    pub fn isearch_process_string(&mut self, s: &str) {
        self.is().string.push_str(s);
        self.isearch_search_and_update();
    }

    /// `isearch-process-search-char`: `*`, `?`, `}` and `|` can make a
    /// regexp match sooner, so the search falls back first.
    pub fn isearch_process_char(&mut self, c: char, count: usize) {
        match c {
            '*' | '?' => self.isearch_fallback(false, false, false),
            '}' => self.isearch_fallback(true, true, false),
            '|' => self.isearch_fallback(true, false, true),
            _ => {}
        }
        let s: String = std::iter::repeat_n(c, count.max(1)).collect();
        self.isearch_process_string(&s);
    }

    /// `isearch-fallback`: returns to where the previous successful match
    /// started, or to the barrier, so a liberalized regexp can match
    /// sooner.
    fn isearch_fallback(&mut self, want_backslash: bool, allow_invalid: bool, to_barrier: bool) {
        let is = self.isearch.as_ref().unwrap();
        if !is.regexp {
            return;
        }
        let trailing = is.string.chars().rev().take_while(|&c| c == '\\').count();
        if (trailing % 2 == 1) != want_backslash {
            return;
        }
        let prev_error = is.cmds.len() >= 2 && is.cmds[is.cmds.len() - 2].error.is_some();
        if is.error.is_some() && prev_error && !allow_invalid {
            return;
        }
        if to_barrier {
            let b = is.barrier;
            self.set_point(b);
            self.is().adjusted = Adjusted::Pending;
            return;
        }
        // The most recent valid state whose last term isn't optional, then
        // what matched before it.
        let cmds = &is.cmds;
        let mut i = cmds.len();
        while i > 1 {
            let frame = &cmds[i - 1];
            let optional = frame.error.is_some() || {
                let prev = &cmds[i - 2].string;
                let prev_bs = prev.chars().rev().take_while(|&c| c == '\\').count() % 2 == 1;
                let last = frame.string.chars().last();
                if prev_bs {
                    last == Some('}')
                } else {
                    matches!(last, Some('*' | '?' | '+'))
                }
            };
            if !optional {
                break;
            }
            i -= 1;
        }
        if i == 0 {
            return;
        }
        let last_other_end = if i >= 2 {
            cmds[i - 2].other_end.unwrap_or(is.barrier)
        } else {
            is.barrier
        };
        let target = if is.forward {
            last_other_end.max(is.barrier)
        } else {
            last_other_end.min(is.barrier)
        };
        self.set_point(target);
        self.is().adjusted = Adjusted::Pending;
    }

    /// `isearch-repeat` in `forward`'s direction, `count` times.
    pub fn isearch_repeat(&mut self, forward: bool, count: usize) {
        let is = self.isearch.as_ref().unwrap();
        if is.forward == forward {
            if is.string.is_empty() {
                // Search for the last string again.
                let kind = if is.regexp {
                    HistKind::RegexpSearch
                } else {
                    HistKind::Search
                };
                if self.histories.get(kind).is_empty() {
                    self.is().error = Some("No previous search string".into());
                } else {
                    let is = self.is();
                    is.case_fold = is.last_case_fold;
                    // Emacs takes it through the ring's pointer, which
                    // then points at it.
                    self.isearch_ring_adjust(false);
                }
            } else if !is.success {
                // A failed search wraps around.
                self.is().wrapped = true;
                let target = if forward {
                    self.point_min()
                } else {
                    self.text_len()
                };
                self.set_point(target);
            }
        } else {
            let is = self.is();
            is.forward = !is.forward;
            is.success = true;
        }
        let pt = self.point();
        self.is().barrier = pt;
        if self.isearch.as_ref().unwrap().string.is_empty() {
            self.is().success = true;
        } else {
            // States pushed between repeats are dropped afterwards.
            let saved = self.isearch.as_ref().unwrap().cmds.clone();
            let mut n = count.max(1);
            while n > 0 {
                n -= 1;
                let pt = self.point();
                let is = self.isearch.as_ref().unwrap();
                if is.success && is.other_end == Some(pt) && !is.just_started {
                    // The last match was empty: move on before searching.
                    let fwd = is.forward;
                    let at_edge = if fwd {
                        pt >= self.text_len()
                    } else {
                        pt <= self.point_min()
                    };
                    if at_edge {
                        self.is().success = false;
                        self.ding();
                    } else {
                        let t = &self.cur().text;
                        let p = if fwd {
                            t.next_char_pos(pt)
                        } else {
                            t.prev_char_pos(pt)
                        };
                        self.set_point(p);
                        self.isearch_search(false);
                    }
                } else {
                    self.isearch_search(false);
                }
                if n > 0 {
                    self.isearch_push_state();
                }
                let is = self.isearch.as_ref().unwrap();
                // `isearch-wrap-pause` t: stop at a failure.
                if !is.success || is.error.is_some() {
                    break;
                }
            }
            self.is().cmds = saved;
        }
        self.isearch_push_state();
        self.isearch_update();
    }

    /// After the string was edited in the minibuffer: search again from
    /// point and show the result.
    pub fn isearch_resume(&mut self) {
        self.isearch_search(false);
        self.isearch_push_state();
        self.isearch_update();
    }

    /// `isearch-ring-adjust1`: moves through the search ring.
    pub fn isearch_ring_adjust(&mut self, advance: bool) {
        let is = self.isearch.as_ref().unwrap();
        let kind = if is.regexp {
            HistKind::RegexpSearch
        } else {
            HistKind::Search
        };
        let ring = self.histories.get(kind).to_vec();
        if ring.is_empty() {
            return;
        }
        let len = ring.len() as i64;
        let start = is
            .ring_ptr
            .map_or(if advance { 0 } else { -1 }, |p| p as i64);
        let ptr = (start + if advance { -1 } else { 1 }).rem_euclid(len) as usize;
        let props = self.search_props.get(&(kind, ring[ptr].clone())).copied();
        let is = self.is();
        is.ring_ptr = Some(ptr);
        is.string = ring[ptr].clone();
        is.string_props = props;
        self.isearch_update_from_props();
    }

    /// Takes up what the ring remembers of the string's search
    /// (`isearch-update-from-string-properties`): its case folding and,
    /// for a search that isn't for a regexp, its words or symbols.
    pub fn isearch_update_from_props(&mut self) {
        let is = self.is();
        if let Some(p) = is.string_props {
            is.case_fold = p.case_fold;
            if !is.regexp {
                is.regexp_function = p.regexp_function;
            }
        }
    }

    /// Undo the last input item. Report whether one was present so a
    /// yank-pop following a failed yank can report an empty search state.
    pub fn isearch_delete_char(&mut self) -> bool {
        let popped = self.isearch.as_ref().unwrap().cmds.len() > 1;
        if popped {
            self.isearch_pop_state();
        } else {
            self.ding();
        }
        self.isearch_update();
        popped
    }

    /// `isearch-del-char` (`C-M-d`): deletes the last character of the
    /// string and searches again.
    pub fn isearch_del_char(&mut self, n: usize) {
        let is = self.is();
        if is.string.is_empty() {
            self.ding();
        } else {
            for _ in 0..n.max(1) {
                is.string.pop();
            }
            if is.string.is_empty() {
                is.string_props = None;
            }
        }
        if let Some(oe) = self.isearch.as_ref().unwrap().other_end {
            self.set_point(oe);
        }
        self.isearch_search(true);
        self.isearch_push_state();
        self.isearch_update();
    }

    /// `isearch-abort` (`C-g`): cancels a successful search, or rubs out
    /// the part that fails.
    pub fn isearch_abort(&mut self) -> CmdResult {
        self.discard_input();
        let is = self.isearch.as_ref().unwrap();
        if is.success && is.error.is_none() {
            self.is().success = false;
            return self.isearch_cancel();
        }
        loop {
            let is = self.isearch.as_ref().unwrap();
            if (is.success && is.error.is_none()) || is.cmds.len() <= 1 {
                break;
            }
            self.isearch_pop_state();
        }
        self.isearch_update();
        Ok(())
    }

    /// `isearch-cancel`: back to the start, and quit.
    pub fn isearch_cancel(&mut self) -> CmdResult {
        let opoint = self.isearch.as_ref().unwrap().opoint;
        self.set_point(opoint);
        self.isearch_done(true, false);
        Err(CmdError::Quit)
    }

    /// Ends isearch (`isearch-done`). Unless `nopush`, the string goes on
    /// the search ring. If point moved, the mark goes where the search
    /// started.
    pub fn isearch_done(&mut self, nopush: bool, edit: bool) {
        let Some(is) = self.isearch.take() else {
            return;
        };
        self.overriding_map = None;
        self.echo.message_faces = None;
        self.last_isearch_case_fold = Some(is.case_fold);
        if !is.string.is_empty() && !nopush {
            let kind = if is.regexp {
                HistKind::RegexpSearch
            } else {
                HistKind::Search
            };
            let l = self.histories.lists.entry(kind).or_default();
            l.retain(|s| s != &is.string);
            l.insert(0, is.string.clone());
            l.truncate(SEARCH_RING_MAX);
            self.search_props
                .retain(|(k, s), _| *k != kind || l.contains(s));
            let props = SearchProps {
                case_fold: is.case_fold,
                regexp_function: is.regexp_function,
            };
            self.search_props.insert((kind, is.string.clone()), props);
        }
        let pt = self.point();
        // Emacs's isearch-opoint is a number, which it uses in whatever
        // buffer is current when the search ends: one begun in the
        // minibuffer can end after an error has left it. The same
        // character there, not the same byte, which could be inside one.
        let opoint = if self.current == is.buffer {
            is.opoint
        } else {
            let chars = self.buffers.get(is.buffer).map_or(0, |b| {
                let t = &b.text;
                t.char_index(t.rope().floor_char_boundary(is.opoint.min(t.len())))
            });
            self.cur().text.pos_of_char_index(chars)
        };
        if pt != opoint && !(self.get::<s::TransientMarkMode>() && self.cur().mark_active) {
            self.push_mark(opoint, true, false);
            if self.kmacro.depth == 0 && self.mini.is_none() && !edit {
                self.message("Mark saved where search started");
            }
        }
        self.needs_redisplay = true;
    }

    /// `isearch-exit` (`RET`). With an empty string, the caller reads one
    /// for a nonincremental search instead.
    pub fn isearch_exit(&mut self) {
        self.isearch_done(false, false);
    }

    /// `isearch-yank-string`: adds text from the buffer or the kill ring.
    pub fn isearch_yank_string(&mut self, s: &str) {
        let is = self.is();
        let mut s = s.to_string();
        // With `search-upper-case` `not-yanks`, yanked text doesn't make
        // the search case-sensitive.
        if is.case_fold.folds() {
            s = s.to_lowercase();
        }
        if is.regexp {
            s = regexp_quote(&s);
        }
        is.yank_flag = true;
        self.isearch_process_string(&s);
    }

    /// `isearch-yank-internal`: yanks the text from the end of the match to
    /// where `jump` goes.
    pub fn isearch_yank_internal(
        &mut self,
        jump: impl FnOnce(&Text, usize) -> Result<usize, CmdError>,
    ) -> CmdResult {
        let is = self.isearch.as_ref().unwrap();
        let mut from = self.point();
        if !is.forward
            && let Some(oe) = is.other_end
        {
            from = oe;
        }
        if !is.success
            && let Some(p) = is.yank_prev_point
        {
            from = p;
        }
        let t = &self.buf(is.buffer).text;
        // A failed motion leaves both search string and point intact.
        // C-M-y with a negative prefix pulls the preceding characters.
        let to = jump(t, from)?;
        let s = t.slice_string(from.min(to)..from.max(to));
        let success = is.success;
        self.is().yank_prev_point = if success { None } else { Some(to) };
        self.isearch_yank_string(&s);
        Ok(())
    }

    /// `M-c`: toggles case folding and says so for a second.
    pub fn isearch_toggle_case_fold(&mut self) {
        let is = self.is();
        is.case_fold = if is.case_fold.folds() {
            Fold::Nil
        } else {
            Fold::Yes
        };
        let word = if is.case_fold.folds() {
            "case insensitive"
        } else {
            "case sensitive"
        };
        self.isearch_momentary(word);
        let is = self.is();
        is.success = true;
        is.adjusted = Adjusted::Toggle;
        self.isearch_update();
    }

    /// `M-s w` and `M-s _`: toggles word or symbol search, which turns
    /// regexp search off (`isearch-toggle-word`, `isearch-toggle-symbol`).
    pub fn isearch_toggle_regexp_function(&mut self, f: RegexpFunction) {
        let is = self.is();
        is.regexp_function = if is.regexp_function == Some(f) {
            None
        } else {
            Some(f)
        };
        is.regexp = false;
        is.success = true;
        is.adjusted = Adjusted::Toggle;
        self.isearch_update();
    }

    /// `M-r`: toggles regexp search.
    pub fn isearch_toggle_regexp(&mut self) {
        let is = self.is();
        is.regexp = !is.regexp;
        if is.regexp {
            is.regexp_function = None;
        }
        is.success = true;
        is.adjusted = Adjusted::Toggle;
        self.isearch_update();
    }

    /// `isearch--momentary-message`: the prompt with `[MSG]` after it, for
    /// a second.
    fn isearch_momentary(&mut self, msg: &str) {
        let pt = self.point();
        let is = self.isearch.as_ref().unwrap();
        let text = format!(
            "{}{} [{msg}]",
            is.prompt(pt, false),
            char_description(&is.string)
        );
        self.echo.temp_message = Some((text, Instant::now() + Duration::from_secs(1)));
    }

    /// Lazy highlighting: the other matches of the string in the window,
    /// once it's due.
    pub fn isearch_lazy_matches(&mut self, w: WindowId, range: Range<usize>) -> Vec<Range<usize>> {
        let Some(is) = &self.isearch else {
            return Vec::new();
        };
        if is.window != w || is.error.is_some() || is.string.is_empty() {
            return Vec::new();
        }
        if is.lazy_due.is_none_or(|d| Instant::now() < d) {
            return is.lazy.clone();
        }
        let text = &self.buf(is.buffer).text;
        let key = (
            is.string.clone(),
            is.regexp,
            is.regexp_function,
            is.case_fold.folds(),
            range.clone(),
            text.tick(),
        );
        if is.lazy_key.as_ref() == Some(&key) {
            return is.lazy.clone();
        }
        let mut found = Vec::new();
        if let Ok(re) = is.compile() {
            let mut pos = range.start;
            while let Some(m) = text.search_forward(&re, pos, range.end) {
                if !is.at_bounds(text, &m, false) {
                    pos = text.next_char_pos(m.start());
                    continue;
                }
                if m.start() == m.end() {
                    if m.end() >= range.end {
                        break;
                    }
                    pos = text.next_char_pos(m.end());
                    continue;
                }
                found.push(m.range());
                pos = m.end();
            }
        }
        let is = self.is();
        is.lazy = found.clone();
        is.lazy_key = Some(key);
        found
    }

    /// The faces isearch puts on window `w`'s text: lazy highlighting,
    /// the current match and its groups.
    pub fn isearch_faces(
        &mut self,
        w: WindowId,
        range: Range<usize>,
    ) -> Vec<(Range<usize>, &'static str)> {
        let mut out: Vec<(Range<usize>, &'static str)> = self
            .isearch_lazy_matches(w, range)
            .into_iter()
            .map(|r| (r, "lazy-highlight"))
            .collect();
        let Some(is) = &self.isearch else {
            return out;
        };
        // The current match is visible in every view of the buffer,
        // even after a failed search. Lazy matches are window-local.
        if is.buffer != self.win(w).buffer {
            return out;
        }
        if let Some(oe) = is.other_end {
            let pt = self.buf(is.buffer).point();
            out.push((oe.min(pt)..oe.max(pt), "isearch"));
            if is.regexp
                && let Some(m) = &is.match_data
            {
                let mut face = 0;
                for g in 1..m.len() {
                    if let Some(r) = m.group(g) {
                        out.push((
                            r,
                            if face % 2 == 0 {
                                "isearch-group-1"
                            } else {
                                "isearch-group-2"
                            },
                        ));
                        face += 1;
                    }
                }
            }
        }
        out
    }
}

/// One search in a direction from `pt`, as `re-search-forward` or
/// `re-search-backward` would do it.
fn search(text: &Text, re: &Regex, pt: usize, forward: bool) -> Option<Match> {
    if forward {
        text.search_forward(re, pt, text.len())
    } else {
        text.search_backward(re, pt, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: RegexpFunction = RegexpFunction::Word;
    const S: RegexpFunction = RegexpFunction::Symbol;

    /// The text of the first match of `f`'s search for `string` in `s`.
    fn find(f: RegexpFunction, string: &str, mode: Mode, s: &str) -> Option<String> {
        let t = Text::from_str(s);
        let re = f.regex(string, mode, false);
        search_until(&t, &re, 0, true, |m| {
            f.at_bounds(string, false, mode, &t, m)
        })
        .map(|m| t.slice_string(m.range()))
    }

    /// A search that ends in another buffer than it began in, as one
    /// begun in the minibuffer does once an error has left that, marks
    /// the character its start was the number of, as Emacs's
    /// isearch-opoint is a number. No oracle can see this: there a
    /// position is a character, where the byte the search started at
    /// may be inside one here.
    #[test]
    fn a_search_ending_in_another_buffer_marks_a_character() {
        let mut h = crate::testing::Harness::new()
            .file("a.txt", "0123456789 abc abc\n")
            .file("b.txt", "漢字漢字 text\n")
            .keys("C-x C-f b.txt RET C-x b a.txt RET C-f C-f C-f C-f C-s a b c");
        let search = h.ed.isearch.as_ref().expect("a search going on");
        assert_eq!(search.opoint, 4);
        let other = h.ed.find_buffer("b.txt").unwrap();
        assert_eq!(h.ed.buf(other).point(), 0);
        h.ed.current = other;
        h.ed.isearch_done(false, false);
        // The fifth character, after the four of three bytes each.
        assert_eq!(h.ed.buf(other).mark_pos(), Some(12));
    }

    #[test]
    fn word_and_symbol_searches_separate_the_parts() {
        let text = Mode::Text;
        assert_eq!(find(W, "foo bar", text, "foo-bar"), Some("foo-bar".into()));
        assert_eq!(find(W, " foo.", text, "afoo foo, "), Some(" foo, ".into()));
        assert_eq!(find(W, "...", text, "ab, c"), Some(", ".into()));
        assert_eq!(find(W, "", text, "ab"), Some("".into()));
        // `-` and `_` are symbol characters in text mode, not words.
        assert_eq!(find(W, "a_b", text, "a b"), Some("a b".into()));
        assert_eq!(
            find(S, "a_b c", text, "a_b  c a b c"),
            Some("a_b  c".into())
        );
        assert_eq!(find(S, "a.b", text, "a_b a, b"), Some("a, b".into()));
    }

    #[test]
    fn word_and_symbol_searches_follow_the_mode() {
        let py = Mode::Lang(noel_syntax::Lang::Python);
        let go = Mode::Lang(noel_syntax::Lang::Go);
        // `'` separates words in Python, and is in them in text mode.
        assert_eq!(find(W, "don't", py, "we don't"), Some("don't".into()));
        assert_eq!(
            find(W, "don t", Mode::Text, "don't don t"),
            Some("don t".into())
        );
        // `_` isn't in Go's words, as go-ts-mode has them.
        assert_eq!(
            find(W, "foo bar", go, "foo_bar foo bar"),
            Some("foo_bar".into())
        );
        // Non-ASCII symbols are symbols, and not words.
        assert_eq!(
            find(S, "a → b", Mode::Text, "x a → b"),
            Some("a → b".into())
        );
        assert_eq!(find(W, "a b", Mode::Text, "a → b"), Some("a → b".into()));
    }

    #[test]
    fn matches_need_boundaries_where_the_string_has_them() {
        let text = Text::from_str("xfoo foo_bar foo");
        let re = S.regex("foo", Mode::Text, false);
        let ok = |m: &Match, lax| S.at_bounds("foo", lax, Mode::Text, &text, m);
        let m = search_until(&text, &re, 0, true, |m| ok(m, false)).unwrap();
        assert_eq!(m.range(), 13..16);
        // Typing, the end needn't be at a boundary.
        let m = search_until(&text, &re, 0, true, |m| ok(m, true)).unwrap();
        assert_eq!(m.range(), 5..8);
        let m = search_until(&text, &re, text.len(), false, |m| ok(m, false)).unwrap();
        assert_eq!(m.range(), 13..16);
    }
}
