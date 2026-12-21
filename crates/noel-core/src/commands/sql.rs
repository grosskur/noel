//! Statement motion for sql-mode's default ANSI dialect.

use std::ops::Range;

use noel_text::{Insertion, MarkerId, Text};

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
pub(crate) struct Statements {
    tick: u64,
    accessible: Range<usize>,
    fold: bool,
    starters: Vec<Range<usize>>,
    semis: Vec<(usize, bool)>,
    // A failed search leaves the previous SQL match in place.
    last: Option<(MarkerId, MarkerId)>,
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
    pub(crate) fn markers(&self) -> impl Iterator<Item = MarkerId> {
        self.last.into_iter().flat_map(|(a, b)| [a, b])
    }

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

    /// A failed search leaves the previous match in place. Like the
    /// editor's mark, both ends must track insertions and deletions.
    fn previous(&self, t: &Text) -> Option<Range<usize>> {
        let (a, b) = self.last?;
        Some(t.clip(t.marker(a)?)..t.clip(t.marker(b)?))
    }

    fn remember(&mut self, t: &mut Text, range: Range<usize>) {
        if let Some((a, b)) = self.last {
            t.set_marker(a, range.start);
            t.set_marker(b, range.end);
        } else {
            self.last = Some((
                t.add_marker(range.start, Insertion::StayBefore),
                t.add_marker(range.end, Insertion::StayBefore),
            ));
        }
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

    fn beginning(&mut self, t: &mut Text, pos: usize, mut n: i64) -> (usize, CmdResult) {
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

fn move_statement(ed: &mut Editor, arg: PrefixArg, beginning: bool) -> CmdResult {
    let pos = ed.point();
    let fold = ed.get::<s::CaseFoldSearch>();
    let b = ed.cur_mut();
    let t = &mut b.text;
    let index = b.sql.get_or_insert_with(|| Statements::index(t, fold));
    if index.tick != t.tick()
        || index.accessible != (t.point_min()..t.point_max())
        || index.fold != fold
    {
        *index = Statements {
            last: index.last,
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
