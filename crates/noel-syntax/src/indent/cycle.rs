//! Cycling (design §15.5, strategy 3): where indentation is part of the
//! syntax, several columns can be right, so a line gets a list of
//! candidates, best first, that repeated `TAB` cycles through. The lists
//! are the ones Emacs's `python-mode` cycles through.
//!
//! Python and Starlark: the best column comes from the line before (one
//! level in after a line ending in `:`, one level out after `return`,
//! `pass`, `raise`, `break` or `continue`, the same otherwise), followed by
//! each level out from it. A line starting with `else`, `elif`, `except`
//! or `finally` gets the columns of the blocks it can close. Inside
//! brackets there is one column: one level in from the bracket's line, or
//! lined up after the bracket when something follows it on its line.
//!
//! YAML: the best column is the line before's, one level in after a line
//! that opens a mapping, a sequence item with a key, or a block scalar,
//! followed by each level out from it.

use noel_text::Text;
use tree_sitter::Node;

use super::{Bracket, Cx, Indentation, bracket, children, generic};

/// Statements after which the next line dedents.
const DEDENTERS: &[&str] = &[
    "return_statement",
    "pass_statement",
    "raise_statement",
    "break_statement",
    "continue_statement",
];

/// Nodes whose children are statements.
const BLOCKS: &[&str] = &["module", "block"];

pub(crate) fn python(cx: &Cx) -> Indentation {
    if generic::inside(cx, &["string", "comment"]).is_some() {
        return Indentation::Keep;
    }
    let level = cx.opts.offset;
    if let Some(open) = open_bracket(cx) {
        let line = cx.text.line_of(open.start_byte());
        // A blank line breaks the hanging indentation in Python,
        // even when the surrounding brackets are still open.
        if cx.lang == crate::Lang::Python
            && line + 1 < cx.line
            && cx.first_nonblank(cx.line - 1) == cx.text.line_end(cx.line - 1)
        {
            return Indentation::Cycle(vec![cx.line_indent(cx.line - 1)]);
        }
        let base = cx.line_indent(line);
        let after = after_bracket(cx, open);
        let closing = !cx.blank && bracket(cx.smallest_at(cx.bol)) == Some(Bracket::Close);
        // With arguments on the opening line python-mode starts a
        // closer just after the opener, then cycles through outer levels.
        if closing && after.is_some() && cx.lang == crate::Lang::Python {
            return Indentation::Cycle(levels(cx.column(open.end_byte()), level));
        }
        // PEP 8 allows a hanging indent after a bracket that something
        // follows, too, one or two levels in.
        let mut cands = match (closing, after) {
            (true, None) => vec![base],
            (true, Some(_)) => vec![cx.column(open.start_byte()), base],
            // A hanging indent in a compound statement header leaves
            // one level free for the body.
            (false, None) if compound_header(cx, line) => levels(base + 2 * level, level),
            (false, None) => vec![base + level],
            (false, Some(col)) => vec![col, base + level, base + 2 * level],
        };
        let mut seen = Vec::new();
        cands.retain(|c| {
            let new = !seen.contains(c);
            seen.push(*c);
            new
        });
        return Indentation::Cycle(cands);
    }
    if !cx.blank
        && let Some(word) = first_word(cx)
        && let Some(openers) = dedenter_openers(word)
    {
        let mut cands: Vec<usize> = blocks(cx, openers).into_iter().map(|(_, c)| c).collect();
        if cands.is_empty() {
            cands.push(0);
        }
        return Indentation::Cycle(cands);
    }
    Indentation::Cycle(levels(python_best(cx), level))
}

fn keyword(cx: &Cx, line: usize) -> String {
    cx.text
        .chars_from(cx.first_nonblank(line))
        .take_while(|&(_, c)| c.is_alphanumeric() || c == '_')
        .map(|(_, c)| c.to_ascii_lowercase())
        .collect()
}

fn compound_header(cx: &Cx, line: usize) -> bool {
    matches!(
        keyword(cx, line).as_str(),
        "def"
            | "class"
            | "if"
            | "elif"
            | "else"
            | "while"
            | "for"
            | "with"
            | "except"
            | "async"
            | "try"
            | "finally"
            | "match"
            | "case"
    )
}

/// The best column for a statement line, from the line before.
fn python_best(cx: &Cx) -> usize {
    let level = cx.opts.offset;
    let Some(prev) = cx.prev_nonblank_line() else {
        return 0;
    };
    let first = cx.first_nonblank(prev);
    if cx.text.byte_at(first) == Some(b'#') {
        return cx.line_indent(prev);
    }
    let Some(t) = generic::last_token_before(cx, cx.root, cx.start) else {
        return cx.line_indent(prev);
    };
    let stmt = statement(t);
    let start = cx.line_indent(cx.text.line_of(stmt.start_byte()));
    // Python's indentation recognizes the opening or closing
    // keyword without regard to case, even as an identifier in the
    // tree. A colon on an annotation does not introduce a block.
    if t.kind() == ":"
        && (compound_header(cx, prev)
            || compound_header(cx, cx.text.line_of(stmt.start_byte()))
            || stmt.kind() == "decorated_definition")
    {
        start + level
    } else if DEDENTERS.contains(&stmt.kind())
        || (cx.lang == crate::Lang::Python
            && (stmt.kind() == "expression_statement"
                || stmt.has_error()
                || t.parent().is_some_and(|p| p.is_error()))
            && matches!(
                keyword(cx, prev).as_str(),
                "return" | "pass" | "break" | "continue" | "raise"
            ))
    {
        start.saturating_sub(level)
    } else if ends_with_backslash(cx, prev) {
        start + level
    } else {
        start
    }
}

/// The statement `token` is part of: its ancestor whose parent holds
/// statements.
fn statement(token: Node) -> Node {
    let mut n = token;
    while let Some(p) = n.parent() {
        if BLOCKS.contains(&p.kind()) || p.is_error() {
            break;
        }
        n = p;
    }
    n
}

fn ends_with_backslash(cx: &Cx, line: usize) -> bool {
    let end = cx.text.line_end(line);
    end > cx.text.line_start(line) && cx.text.byte_at(end - 1) == Some(b'\\')
}

/// `best`, then each level out from it.
fn levels(best: usize, level: usize) -> Vec<usize> {
    let mut v = vec![best];
    if let Some(steps) = best.saturating_sub(1).checked_div(level)
        && best > 0
    {
        v.extend((0..=steps).rev().map(|i| i * level));
    }
    v
}

/// The innermost bracket open around the line.
fn open_bracket<'a>(cx: &Cx<'a>) -> Option<Node<'a>> {
    let pos = if cx.blank { cx.start } else { cx.bol };
    let mut n = Some(cx.smallest_at(pos));
    while let Some(node) = n {
        let mut open: Vec<Node> = Vec::new();
        for c in children(node) {
            if c.start_byte() >= pos {
                break;
            }
            match bracket(c) {
                Some(Bracket::Open) => open.push(c),
                Some(Bracket::Close) => {
                    open.pop();
                }
                None => {}
            }
        }
        if let Some(o) = open.pop()
            && o.start_byte() < cx.start
        {
            return Some(o);
        }
        n = node.parent();
    }
    // In broken code, the brackets alone.
    if !cx.root.has_error() {
        return None;
    }
    let mut stack = Vec::new();
    collect_open(cx.root, cx.start, &mut stack);
    stack.pop()
}

/// The brackets still open at `limit`, outermost first.
fn collect_open<'a>(node: Node<'a>, limit: usize, stack: &mut Vec<Node<'a>>) {
    for c in children(node) {
        if c.start_byte() >= limit {
            break;
        }
        if c.child_count() == 0 {
            match bracket(c) {
                Some(Bracket::Open) => stack.push(c),
                Some(Bracket::Close) => {
                    stack.pop();
                }
                None => {}
            }
        } else if c.has_error() || c.end_byte() > limit {
            collect_open(c, limit, stack);
        }
    }
}

/// The column of what follows `open` on its line, if anything but a
/// comment does.
fn after_bracket(cx: &Cx, open: Node) -> Option<usize> {
    let end = cx.text.eol(open.start_byte());
    let mut pos = open.end_byte();
    while pos < end && matches!(cx.text.byte_at(pos), Some(b' ' | b'\t')) {
        pos += 1;
    }
    (pos < end && cx.text.byte_at(pos) != Some(b'#')).then(|| cx.column(pos))
}

/// The first word of the line.
fn first_word(cx: &Cx) -> Option<String> {
    let end = cx.text.line_end(cx.line);
    let mut pos = cx.bol;
    while pos < end
        && cx
            .text
            .byte_at(pos)
            .is_some_and(|b| b.is_ascii_alphabetic())
    {
        pos += 1;
    }
    (pos > cx.bol).then(|| cx.text.slice_string(cx.bol..pos))
}

/// Whether a colon typed just before `pos` reindents the line, as
/// python-mode's `python-indent-post-self-insert-function` has it: at the
/// end of a line that starts with a dedenter, after anything but another
/// colon.
pub(crate) fn electric_colon(text: &Text, pos: usize) -> bool {
    if pos < 2 || text.byte_at(pos - 2) == Some(b':') || text.eol(pos) != pos {
        return false;
    }
    let bol = super::skip_blanks(text, text.bol(pos));
    let mut end = bol;
    while text.byte_at(end).is_some_and(|b| b.is_ascii_alphabetic()) {
        end += 1;
    }
    let word = text.slice_string(bol..end);
    end > bol
        && !text
            .byte_at(end)
            .is_some_and(|b| b == b'_' || b.is_ascii_alphanumeric())
        && dedenter_openers(word).is_some()
}

/// For a line starting with a dedenter, the keywords of the blocks it can
/// close.
fn dedenter_openers(word: String) -> Option<&'static [&'static str]> {
    Some(match word.as_str() {
        "else" => &["if", "elif", "for", "while", "except"],
        "elif" => &["if", "elif"],
        "except" => &["try", "except"],
        "finally" => &["try", "except", "else"],
        _ => return None,
    })
}

/// For a line starting with a dedenter, the start of the block it closes
/// at its current column: the deepest one not indented more than it.
pub(crate) fn closed_block(cx: &Cx) -> Option<usize> {
    let openers = dedenter_openers(first_word(cx)?)?;
    let col = cx.current();
    blocks(cx, openers)
        .into_iter()
        .find(|&(_, c)| c <= col)
        .map(|(pos, _)| pos)
}

/// The first non-blank positions and columns of the blocks before the
/// line, each level out, that start with one of `openers` and aren't
/// closed yet, deepest first.
fn blocks(cx: &Cx, openers: &[&str]) -> Vec<(usize, usize)> {
    let mut cands = Vec::new();
    let mut limit = usize::MAX;
    for l in (0..cx.line).rev() {
        if cx.is_blank_line(l) {
            continue;
        }
        let first = cx.first_nonblank(l);
        if cx.text.byte_at(first) == Some(b'#') || inside_bracket_or_string(cx, first) {
            continue;
        }
        let indent = cx.line_indent(l);
        if indent >= limit {
            continue;
        }
        limit = indent;
        let end = cx.text.line_end(l);
        let mut pos = first;
        while pos < end
            && cx
                .text
                .byte_at(pos)
                .is_some_and(|b| b.is_ascii_alphabetic())
        {
            pos += 1;
        }
        let word = cx.text.slice_string(first..pos);
        if openers.contains(&word.as_str()) {
            cands.push((first, indent));
        }
        if indent == 0 {
            break;
        }
    }
    cands
}

/// Whether `pos` is inside brackets or a string that started on an
/// earlier line: not the start of a statement.
fn inside_bracket_or_string(cx: &Cx, pos: usize) -> bool {
    let line_start = cx.text.bol(pos);
    let mut n = Some(cx.smallest_at(pos));
    while let Some(node) = n {
        if node.start_byte() < line_start
            && (node.kind() == "string"
                || children(node)
                    .any(|c| bracket(c) == Some(Bracket::Open) && c.start_byte() < line_start))
        {
            return true;
        }
        n = node.parent();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_lists() {
        assert_eq!(levels(8, 4), vec![8, 4, 0]);
        assert_eq!(levels(0, 4), vec![0]);
        assert_eq!(levels(5, 2), vec![5, 4, 2, 0]);
        assert_eq!(levels(6, 4), vec![6, 4, 0]);
    }
}
