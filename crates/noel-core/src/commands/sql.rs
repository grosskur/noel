//! Statement motion for sql-mode's default ANSI dialect.

use std::ops::Range;

use noel_syntax::Lang;
use noel_text::Text;

use crate::buffer::Buffer;
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "sql-beginning-of-statement",
            sql_beginning_of_statement,
            CmdFlags::NONE,
            "ARG",
            "Move to the beginning of a SQL statement. A negative ARG moves forward."
        ),
        cmd!(
            "sql-end-of-statement",
            sql_end_of_statement,
            CmdFlags::NONE,
            "ARG",
            "Move to the end of a SQL statement. A negative ARG moves backward."
        ),
    ]
}

/// Boundaries are lexical, including in an incomplete query that the
/// SQL grammar cannot parse. Index them once per buffer revision.
#[derive(Default)]
pub(crate) struct Statements {
    tick: u64,
    accessible: Range<usize>,
    fold: bool,
    starters: Vec<Range<usize>>,
    semis: Vec<(usize, bool)>,
    // A failed search leaves the previous match in place. These are
    // character indices, which stay fixed even across edits.
    last: Option<Range<usize>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Context {
    Code,
    Quote,
    LineComment,
    BlockComment,
}

impl Context {
    // sql-mode excludes strings and -- comments. Its block-comment
    // syntax is a different style and doesn't exclude a terminator.
    fn protected(self) -> bool {
        matches!(self, Self::Quote | Self::LineComment)
    }
}

/// An ANSI statement starter begins in column zero and ends at a word
/// boundary. For example, SELECTED does not begin a SELECT statement.
fn starter(t: &Text, pos: usize, fold: bool) -> Option<Range<usize>> {
    const KEYWORDS: &[&str] = &[
        "select", "insert", "delete", "update", "merge", "create", "drop", "alter", "grant",
        "revoke",
    ];
    let mut word = [0; 6];
    let mut len = 0;
    for (_, c) in t.chars_from(pos).take_while(|&(p, _)| p < t.point_max()) {
        if !super::motion::is_word_char_in(c, "") {
            break;
        }
        if !c.is_ascii() || len == word.len() {
            return None;
        }
        word[len] = if fold { c.to_ascii_lowercase() } else { c } as u8;
        len += 1;
    }
    KEYWORDS
        .iter()
        .any(|s| s.as_bytes() == &word[..len])
        .then_some(pos..pos + len)
}

impl Statements {
    fn index(t: &Text, fold: bool) -> Self {
        let accessible = t.point_min()..t.point_max();
        let mut starters = Vec::new();
        let mut semis = Vec::new();
        let mut context = Context::Code;
        let mut bol = true;
        let mut chars = t
            .chars_from(accessible.start)
            .take_while(|&(p, _)| p < accessible.end)
            .peekable();
        while let Some((pos, c)) = chars.next() {
            if bol
                && c.is_ascii_alphabetic()
                && !context.protected()
                && let Some(range) = starter(t, pos, fold)
            {
                starters.push(range);
            }
            bol = c == '\n';
            if c == ';' {
                semis.push((pos, context.protected()));
            }
            match (context, c) {
                (Context::Quote, '\'') => {
                    // Two adjacent quote characters escape each other.
                    if chars.next_if(|&(_, next)| next == c).is_none() {
                        context = Context::Code;
                    }
                }
                (Context::LineComment, '\n') => context = Context::Code,
                (Context::BlockComment, '*')
                    if chars.next_if(|&(_, next)| next == '/').is_some() =>
                {
                    context = Context::Code
                }
                (Context::Code, '/') if chars.next_if(|&(_, next)| next == '*').is_some() => {
                    context = Context::BlockComment
                }
                (Context::Code, '-') if chars.next_if(|&(_, next)| next == '-').is_some() => {
                    context = Context::LineComment
                }
                (Context::Code, '\'') => context = Context::Quote,
                _ => {}
            }
        }
        Self {
            tick: t.tick(),
            accessible,
            fold,
            starters,
            semis,
            last: None,
        }
    }

    fn previous(&self, t: &Text) -> Option<Range<usize>> {
        let r = self.last.as_ref()?;
        let pos = |i| t.clip(t.pos_of_char_index(i));
        Some(pos(r.start)..pos(r.end))
    }

    fn remember(&mut self, t: &Text, range: Range<usize>) {
        self.last = Some(t.char_index(range.start)..t.char_index(range.end));
    }

    /// Comment normalization searches the delimiter string itself.
    /// Emacs then uses the string's zero-based match offsets as
    /// one-based buffer positions, clipped at the first character.
    fn remember_delimiter(&mut self, delimiter: &str) {
        self.last = Some(0..delimiter.chars().count().saturating_sub(1));
    }

    /// Select the nth terminator in either direction. When point touches
    /// one on the search side, step over it first. An exhausted search
    /// retains the last match, even one passed over in a string.
    fn end(&self, pos: usize, n: i64) -> Option<Range<usize>> {
        let i = self.semis.partition_point(|&(p, _)| p < pos);
        let mut forward = self.semis[i..].iter();
        let mut backward = self.semis[..i].iter().rev();
        let mut remaining = n.unsigned_abs();
        let mut last = None;
        let mut at = Some(pos);
        while remaining != 0 {
            let next = if n > 0 {
                forward.next()
            } else {
                backward.next()
            };
            let Some(&(semi, protected)) = next else {
                break;
            };
            last = Some(semi..semi + 1);
            let (near, far) = if n > 0 {
                (semi, semi + 1)
            } else {
                (semi + 1, semi)
            };
            if at == Some(near) {
                // In a run of consecutive semicolons, only skip the
                // one touching the starting point for this step.
                at = None;
            } else {
                at = Some(far);
                if !protected {
                    remaining -= 1;
                }
            }
        }
        last
    }

    fn beginning(&mut self, t: &Text, pos: usize, mut n: i64) -> (usize, CmdResult) {
        // On an exact start sql-mode expands the search and tries
        // again. Stop when the same boundary pair repeats, without
        // recursing in the editor.
        let mut prior = None;
        loop {
            let before = self
                .end(pos, n.saturating_neg())
                .or_else(|| self.previous(t));
            // Without an earlier statement or a saved search result,
            // the backward motion leaves point where it started.
            let start = before.as_ref().map_or(pos, |r| r.end);
            let end = self.end(start, 1).or(before).unwrap_or(start..start);
            if prior == Some((start, end.end)) {
                let at = if n < 0 {
                    end.end
                } else {
                    let i = self.semis.partition_point(|&(p, _)| p < pos);
                    self.semis[..i].last().map_or(pos, |&(p, _)| p)
                };
                return (
                    at,
                    Err(CmdError::user("Lisp nesting exceeds ‘max-lisp-eval-depth’")),
                );
            }
            prior = Some((start, end.end));
            let i = self.starters.partition_point(|r| r.start < start);
            let found = self
                .starters
                .get(i)
                .filter(|r| r.end <= end.end)
                .cloned()
                .unwrap_or(end);
            let bol = t.line_beginning(found.start);
            self.remember(t, found);
            if bol != pos {
                return (bol, Ok(()));
            }
            n = 2 * n.signum();
        }
    }
}

/// A successful character search leaves its match visible to a subsequent
/// statement command, even when the search itself deletes the character.
pub(super) fn remember_search(b: &mut Buffer, range: Range<usize>) {
    if b.mode.lang() == Some(Lang::Sql) {
        b.sql.get_or_insert_default().remember(&b.text, range);
    }
}

/// Default defun motion looks for an opening bracket at column zero.
/// With no such definition, reindentation scans the first expression
/// instead. Its trailing newline, when present, is the last match.
pub(super) fn remember_defun(b: &mut Buffer, range: &Range<usize>) {
    let t = &b.text;
    if range.end > range.start && t.char_before(range.end) == Some('\n') {
        remember_search(b, range.end - 1..range.end);
    } else if matches!(t.char_at(range.start), Some('(' | '[' | '{')) {
        remember_search(b, range.start..range.start + 1);
    }
}

/// A SQL statement search that runs out of candidates consults Emacs's
/// previous search result. Retain the spans of the line and paragraph
/// searches used by common editing commands in this buffer.
pub(crate) fn after_command(
    b: &mut Buffer,
    name: &str,
    before: usize,
    changed: bool,
    completed: bool,
) {
    // mark-defun finds the opening delimiter before scanning for
    // its close, which can signal a scan error.
    if !completed && name != "mark-defun" {
        return;
    }
    let t = &b.text;
    let p = b.point();
    let prev_line = |pos: usize| (pos > t.point_min()).then(|| t.line_beginning(pos - 1));
    let first = |line: usize| line..t.next_char_pos(line);
    let starter = |start: usize| {
        let limit = t.line_limit(start);
        let (i, _) = t
            .chars_from(start)
            .take_while(|&(i, _)| i < limit)
            .find(|&(i, c)| c == '-' && t.starts_with_at(i, "--"))?;
        Some(i..super::motion::skip_whitespace(t, i + 2, limit))
    };
    let found = match name {
        // indent-relative searches backward for the first character
        // on a nonempty line.
        "indent-for-tab-command" | "indent-relative" => {
            let mut line = t.line_beginning(p);
            while let Some(prev) = prev_line(line) {
                line = prev;
                if t.line_limit(line) > line {
                    break;
                }
            }
            (line < t.line_beginning(p) && t.line_limit(line) > line).then(|| first(line))
        }
        "newline" | "default-indent-new-line" => {
            let line = t.line_beginning(p);
            let Some(prev) = prev_line(line) else { return };
            if super::edit::line_blank(t, prev) {
                Some(prev..t.line_limit(prev))
            } else if name == "default-indent-new-line" {
                // Continuing a repeated marker matches a single dash.
                let next = super::motion::skip_whitespace(t, line, t.line_limit(line));
                let marker = if t.starts_with_at(next, "--") {
                    "-"
                } else {
                    "--"
                };
                b.sql.get_or_insert_default().remember_delimiter(marker);
                return;
            } else {
                None
            }
        }
        "comment-line" if !changed && super::edit::line_blank(t, t.line_beginning(p)) => {
            b.sql.get_or_insert_default().remember_delimiter("--");
            return;
        }
        "comment-line" => b
            .region()
            .map(|r| t.line_beginning(r.start))
            .or_else(|| prev_line(t.line_beginning(p)))
            .map(|line| {
                let indent = super::motion::skip_whitespace(t, line, t.line_limit(line));
                line..indent
            }),
        "prog-fill-reindent-defun" => starter(t.line_beginning(p)),
        "comment-dwim" => {
            let line = t.line_beginning(p);
            let end = t.line_limit(line);
            // Inline alignment examines the comment on the previous
            // line and those below. A comment alone matches itself.
            let indent = super::motion::skip_whitespace(t, line, end);
            if changed && t.starts_with_at(indent, "--") && before == line {
                prev_line(line)
                    .filter(|&q| super::edit::line_blank(t, q))
                    .map(|q| q..t.line_limit(q))
            } else if !changed
                && p == end
                && end >= line + 2
                && end < t.point_max()
                && t.starts_with_at(end - 2, "--")
            {
                Some(end..end + 1)
            } else if !changed || t.starts_with_at(indent, "--") {
                starter(line)
            } else {
                (end < t.point_max())
                    .then(|| starter(end + 1))
                    .flatten()
                    .or_else(|| prev_line(line).and_then(starter))
                    .or(Some(t.point_min()..t.point_min()))
            }
        }
        "delete-blank-lines" => {
            let eol = t.line_limit(p);
            if eol < t.point_max() && t.line_limit(eol + 1) > eol + 1 {
                Some(first(super::motion::skip_whitespace(
                    t,
                    eol + 1,
                    t.line_limit(eol + 1),
                )))
            } else if super::edit::line_blank(t, t.line_beginning(p)) {
                t.chars_before(t.line_beginning(p))
                    .take_while(|&(i, _)| i >= t.point_min())
                    .find(|&(_, c)| !c.is_whitespace())
                    .map(|(i, _)| first(i))
            } else {
                None
            }
        }
        "forward-sentence" | "forward-paragraph" if p > before && p == t.line_limit(p) => {
            let end = if p < t.point_max() && name == "forward-sentence" {
                p + 1
            } else {
                p
            };
            Some(end..end)
        }
        "backward-sentence" | "backward-paragraph"
            if !changed && before == t.line_limit(before) =>
        {
            Some(before..before)
        }
        "delete-indentation" if p == t.line_limit(p) => Some(p..p),
        "mark-paragraph" => b.mark_pos().map(|m| m..m),
        "mark-defun"
            if t.line_beginning(p) == p && matches!(t.char_at(p), Some('(' | '[' | '{')) =>
        {
            Some(first(p))
        }
        "count-words-region" => {
            let end = b.region().map_or(t.point_max(), |r| r.end);
            Some(end..end)
        }
        _ => None,
    };
    if let Some(range) = found {
        remember_search(b, range);
    }
}

fn move_statement(ed: &mut Editor, arg: PrefixArg, beginning: bool) -> CmdResult {
    let pos = ed.point();
    let fold = ed.get::<s::CaseFoldSearch>();
    let b = ed.cur_mut();
    let t = &b.text;
    let index = b.sql.get_or_insert_with(|| Statements::index(t, fold));
    if index.tick != t.tick()
        || index.accessible != (t.point_min()..t.point_max())
        || index.fold != fold
    {
        *index = Statements {
            last: index.last.take(),
            ..Statements::index(t, fold)
        };
    }
    let (p, result) = if beginning {
        index.beginning(t, pos, arg.count())
    } else if let Some(found) = index.end(pos, arg.count()) {
        let p = found.end;
        index.remember(t, found);
        (p, Ok(()))
    } else {
        (index.previous(t).map_or(pos, |r| r.end), Ok(()))
    };
    ed.set_point(p);
    result
}

pub fn sql_beginning_of_statement(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_statement(ed, arg, true)
}

pub fn sql_end_of_statement(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_statement(ed, arg, false)
}
