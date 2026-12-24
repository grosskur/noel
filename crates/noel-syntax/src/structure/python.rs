//! python-mode's own navigation, which python-ts-mode keeps on its keys:
//! `M-a` and `M-e` go by blocks (`python-nav-backward-block`,
//! `python-nav-forward-block`), and `C-M-u` out of brackets or out of
//! a block (`python-nav-backward-up-list`). python-mode finds blocks by
//! their keywords at the start of a line and by indentation, not by the
//! syntax tree, and so do these: the tree only says what is in a string,
//! a comment or brackets, as the syntax table does there.

use std::ops::Range;

use noel_text::Text;
use tree_sitter::Node;

use super::syntax::Enclosing;
use super::{ScanError, Structure};

fn skip_blanks(t: &Text, mut pos: usize) -> usize {
    while matches!(t.char_at(pos), Some(' ' | '\t')) {
        pos += 1;
    }
    pos
}

/// Where the keyword ends on a line that starts with a block's, as
/// python-mode's `block-start` has them, after the line's indentation:
/// the keyword as a whole symbol, and `async` before `def`, `for` and
/// `with`.
fn block_start(t: &Text, bol: usize) -> Option<usize> {
    const KEYWORDS: &[&str] = &[
        "def", "class", "if", "elif", "else", "try", "except", "finally", "for", "while", "with",
        "match", "case",
    ];
    let eol = t.eol(bol);
    let start = skip_blanks(t, bol);
    let word = |from: usize| {
        let mut e = from;
        while e < eol
            && t.char_at(e)
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        {
            e = t.next_char_pos(e);
        }
        (t.slice_string(from..e).to_ascii_lowercase(), e)
    };
    let (w, end) = word(start);
    if KEYWORDS.contains(&w.as_str()) {
        return Some(end);
    }
    if w == "async" {
        let next = skip_blanks(t, end);
        let (w, end2) = word(next);
        if next > end && ["def", "for", "with"].contains(&w.as_str()) {
            return Some(end2);
        }
    }
    None
}

/// Whether a block's keyword starts at `pos`, the indentation of its
/// line (`looking-at` the block start, from a statement's start).
fn block_starts_at(t: &Text, pos: usize) -> bool {
    let bol = t.bol(pos);
    skip_blanks(t, bol) == pos && block_start(t, bol).is_some()
}

/// What `python-syntax-context-type` tells apart.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Code,
    /// A string or a comment.
    Literal,
    Brackets,
}

/// Columns and the offset blocks are indented by.
#[derive(Clone, Copy)]
struct Columns {
    tab_width: usize,
    offset: usize,
}

impl<'a> Structure<'a> {
    fn py_context(&self, root: Node<'a>, pos: usize) -> Context {
        if self.py_string(root, pos).is_some()
            || matches!(self.enclosing(pos), Some((_, Enclosing::Comment)))
        {
            Context::Literal
        } else if self.py_brackets(root, pos).is_some() {
            Context::Brackets
        } else {
            Context::Code
        }
    }

    /// The string `pos` is in, as python-mode's syntax has it: between
    /// its quotes. Of three quotes, the one next to the text is the
    /// string's own and the other two are an empty string, so a position
    /// after the first of the three is in a string, and one after the
    /// second isn't.
    fn py_string(&self, root: Node<'a>, pos: usize) -> Option<Range<usize>> {
        let t = self.text;
        let leaf = root.descendant_for_byte_range(pos, pos)?;
        let n = crate::up::chain(root, leaf).find(|n| n.kind() == "string")?;
        let (start, end) = (n.start_byte(), n.end_byte());
        let (quote, c) = t
            .chars_from(start)
            .take_while(|&(i, _)| i < end)
            .find(|&(_, c)| c == '"' || c == '\'')?;
        let three = c.to_string().repeat(3);
        let inside = if end - quote >= 6 && t.starts_with_at(quote, &three) {
            pos == quote + 1 || (quote + 3 <= pos && pos + 3 <= end) || pos + 1 == end
        } else {
            quote < pos && pos < end
        };
        inside.then(|| n.byte_range())
    }

    /// Python fills the statement in a bracketed expression containing a
    /// string, or when an opening bracket follows point on that line.
    pub fn python_fill_statement(&self, pos: usize) -> Option<Range<usize>> {
        if self.lang != Some(crate::Lang::Python) {
            return None;
        }
        let (_, root) = self.things()?;
        let t = self.text;
        let r = self
            .py_string(root, pos)
            .or_else(|| self.open_damaged_string(t.point_min()..pos).map(|p| p..pos))?;
        // Triple-quoted literals have their own fill operation,
        // even if a doctest or code sample contains parentheses.
        let end = t.line_limit(pos);
        let (quote, _) = t
            .chars_from(r.start)
            .take_while(|&(p, _)| p < r.end)
            .find(|&(_, c)| matches!(c, '"' | '\''))?;
        if t.starts_with_at(quote, "\"\"\"") || t.starts_with_at(quote, "'''") {
            return None;
        }
        if self.py_brackets(root, r.start).is_none()
            && !t
                .chars_from(pos)
                .take_while(|&(p, _)| p < end)
                .any(|(_, ch)| matches!(ch, '(' | '[' | '{'))
        {
            return None;
        }
        let first = t.bol(self.py_beginning_of_statement(root, pos));
        let end = self.py_end_of_statement(root, pos);
        (first >= t.point_min() && end <= t.point_max()).then_some(first..end)
    }

    /// Whether point is inside a Python bracket pair that started
    /// above this line, including a pair containing an unfinished item.
    pub fn python_continuation(&self, pos: usize) -> bool {
        let Some((_, root)) = self.things() else {
            return false;
        };
        self.lang == Some(crate::Lang::Python)
            && self
                .py_brackets(root, pos)
                .is_some_and(|r| r.start < self.text.line_beginning(pos))
    }

    /// The innermost brackets around `pos`, from the opening one's start
    /// to the closing one's end: the syntax table's, so a subscript's
    /// too, which is no list to the tree. `pos` right before the closing
    /// bracket is inside, and right before the opening one outside.
    fn py_brackets(&self, root: Node<'a>, pos: usize) -> Option<Range<usize>> {
        let leaf = root.descendant_for_byte_range(pos, pos)?;
        crate::up::chain(root, leaf).find_map(|n| {
            let mut c = n.walk();
            let children: Vec<Node> = n.children(&mut c).collect();
            children
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, open)| {
                    matches!(open.kind(), "(" | "[" | "{") && open.start_byte() < pos
                })
                .find_map(|(i, open)| {
                    let closer = match open.kind() {
                        "(" => ")",
                        "[" => "]",
                        _ => "}",
                    };
                    let close = children[i + 1..]
                        .iter()
                        .rev()
                        .find(|k| k.kind() == closer && k.start_byte() >= pos)?;
                    Some(open.start_byte()..close.end_byte())
                })
        })
    }

    /// `current-indentation` of the line `pos` is on.
    fn py_indentation(&self, pos: usize, c: Columns) -> usize {
        let mut col = 0;
        for (_, ch) in self.text.chars_from(self.text.bol(pos)) {
            match ch {
                ' ' => col += 1,
                '\t' => col = (col / c.tab_width + 1) * c.tab_width,
                _ => break,
            }
        }
        col
    }

    fn py_comment_line(&self, pos: usize) -> bool {
        let t = self.text;
        t.char_at(skip_blanks(t, t.bol(pos))) == Some('#')
    }

    fn py_empty_line(&self, pos: usize) -> bool {
        let t = self.text;
        let eol = t.eol(pos);
        t.chars_from(t.bol(pos))
            .take_while(|&(i, _)| i < eol)
            .all(|(_, c)| c.is_whitespace())
    }

    /// In a damaged header the parser can leave an opener by
    /// itself in an error node. Following lines are still part of
    /// the same statement, even if they start with a block keyword.
    fn py_unclosed(&self, root: Node<'a>, pos: usize) -> Option<usize> {
        let t = self.text;
        if !root.has_error() || pos <= t.point_min() {
            return None;
        }
        self.open_damaged_string(t.point_min()..pos).or_else(|| {
            self.up_list_default(pos, -1)
                .ok()
                .filter(|&p| p < pos && matches!(t.char_at(p), Some('(' | '[' | '{')))
        })
    }

    /// `python-nav-beginning-of-statement`: the indentation of the line
    /// the statement at `pos` starts on, which is above `pos`'s when that
    /// one starts in brackets or in a string, or after a backslash.
    fn py_beginning_of_statement(&self, root: Node<'a>, pos: usize) -> usize {
        let t = self.text;
        let mut bol = t.bol(pos);
        while bol > 0 {
            let around = self
                .py_brackets(root, bol)
                .or_else(|| self.py_string(root, bol));
            bol = match around {
                Some(r) => t.bol(r.start),
                None if let Some(p) = self.py_unclosed(root, bol) => t.bol(p),
                None if t.char_before(bol - 1) == Some('\\') => t.bol(bol - 1),
                None => break,
            };
        }
        skip_blanks(t, bol)
    }

    /// `python-nav-end-of-statement`: the end of the last line of the
    /// statement at `pos`, past the brackets and the strings that go on
    /// over a line's end, and the lines a backslash continues.
    fn py_end_of_statement(&self, root: Node<'a>, pos: usize) -> usize {
        let t = self.text;
        let mut eol = t.eol(pos);
        while eol < t.len() {
            let around = self
                .py_string(root, eol)
                .or_else(|| self.py_brackets(root, eol));
            eol = match around {
                Some(r) => t.eol(r.end.max(eol + 1).min(t.len())),
                None if self.py_unclosed(root, eol).is_some() => t.len(),
                None if t.char_before(eol) == Some('\\') => t.eol(eol + 1),
                None => break,
            };
        }
        eol
    }

    /// `python-util-forward-comment`: over blanks, line ends and whole
    /// comments, forward or back, from the comment's start when `pos` is
    /// in one.
    fn py_forward_comment(&self, pos: usize, forward: bool) -> usize {
        let t = self.text;
        let mut p = match self.enclosing(pos) {
            Some((n, Enclosing::Comment)) => n.start_byte(),
            _ => pos,
        };
        loop {
            if forward {
                while let Some(c) = t.char_at(p).filter(|c| c.is_whitespace()) {
                    p += c.len_utf8();
                }
                match t.char_at(p) {
                    Some('#') => p = t.eol(p),
                    _ => return p,
                }
            } else {
                while let Some(c) = t.char_before(p).filter(|c| c.is_whitespace()) {
                    p -= c.len_utf8();
                }
                match self.comment_beside(p, true) {
                    Some(c) => p = c.start,
                    None => return p,
                }
            }
        }
    }

    /// `python-nav-forward-block` with `n`, which may be negative: where
    /// it leaves point, `pos` itself when it finds no block.
    fn py_forward_block(&self, root: Node<'a>, pos: usize, n: i64) -> usize {
        let t = self.text;
        let mut p = pos;
        for _ in 0..n.max(0) {
            p = self.py_end_of_statement(root, p);
            // The next line with the keyword, as `re-search-forward`
            // finds it: from this one if `p` is at its start.
            let mut line = if t.bol(p) == p { p } else { t.eol(p) + 1 };
            while line <= t.len() {
                if let Some(end) = block_start(t, line) {
                    p = end;
                    if self.py_context(root, end) == Context::Code {
                        break;
                    }
                }
                line = t.eol(line) + 1;
            }
        }
        for _ in 0..(-n).max(0) {
            p = self.py_beginning_of_statement(root, p);
            // The last line whose keyword ends at or before `p`.
            let mut line = t.bol(p);
            loop {
                if let Some(end) = block_start(t, line)
                    && end <= p
                {
                    p = line;
                    if self.py_context(root, line) == Context::Code {
                        break;
                    }
                }
                if line == 0 {
                    break;
                }
                line = t.bol(line - 1);
            }
        }
        let to = self.py_beginning_of_statement(root, p);
        if (n > 0 && to < pos) || !block_starts_at(t, to) {
            pos
        } else {
            to
        }
    }

    /// `python-nav-backward-block`, when it moves.
    fn py_backward_block(&self, root: Node<'a>, pos: usize) -> Option<usize> {
        Some(self.py_forward_block(root, pos, -1)).filter(|&q| q != pos)
    }

    /// `python-nav-forward-block` and `python-nav-backward-block` (`M-e`
    /// and `M-a` in python-ts-mode): to the start of the `n`th statement
    /// after `pos` (before it, with negative `n`) whose line starts with
    /// a block's keyword, at any depth. python-mode looks for the keyword
    /// with a regexp, from the end of the statement at `pos` or back
    /// from its start, passes the lines it finds in a string or in
    /// brackets, and stays at `pos` when what it comes to isn't such a
    /// statement, or is before `pos` going forward.
    pub fn python_forward_block(&self, pos: usize, n: i64) -> Option<usize> {
        let (_, root) = self.things()?;
        Some(self.py_forward_block(root, pos, n))
    }

    /// `python-nav-beginning-of-block`: the statement that starts the
    /// block `pos` is in. From the statement at `pos`, or the first one
    /// above its comment and blank lines: that one if it starts a block,
    /// else the nearest block start above that is an offset less
    /// indented. `None` when there is none there.
    fn py_beginning_of_block(&self, root: Node<'a>, pos: usize, c: Columns) -> Option<usize> {
        let t = self.text;
        let mut q = pos;
        while q > 0 {
            q = self.py_beginning_of_statement(root, q);
            if !(self.py_comment_line(q) || self.py_empty_line(q)) {
                break;
            }
            let bol = t.bol(q);
            q = if bol == 0 { 0 } else { t.bol(bol - 1) };
        }
        q = self.py_beginning_of_statement(root, q);
        if block_starts_at(t, q) {
            return Some(q);
        }
        let want = self.py_indentation(q, c).checked_sub(c.offset);
        while let Some(b) = self.py_backward_block(root, q) {
            q = b;
            if want.is_some_and(|w| self.py_indentation(q, c) <= w) {
                break;
            }
        }
        (block_starts_at(t, q) && Some(self.py_indentation(q, c)) == want).then_some(q)
    }

    /// `python-nav-end-of-block`: after the last statement of the block
    /// `pos` is in, which is the last one indented deeper than the
    /// block's start, before the comments and blank lines after it.
    fn py_end_of_block(&self, root: Node<'a>, pos: usize, c: Columns) -> Option<usize> {
        let t = self.text;
        let start = self.py_beginning_of_block(root, pos, c)?;
        let indentation = self.py_indentation(start, c);
        let mut q = self.py_end_of_statement(root, start);
        loop {
            let eol = t.eol(q);
            if eol >= t.len() {
                q = t.len();
                break;
            }
            q = eol + 1;
            if q >= t.len() {
                break;
            }
            if self.py_indentation(q, c) > indentation {
                q = self.py_end_of_statement(root, q);
            } else if !(self.py_comment_line(q) || self.py_empty_line(q)) {
                break;
            }
        }
        Some(self.py_forward_comment(q, false))
    }

    /// `python-info-end-of-block-p`: `pos` ends a statement that ends a
    /// block.
    fn py_at_end_of_block(&self, root: Node<'a>, pos: usize, c: Columns) -> bool {
        let end = self.py_forward_comment(self.py_end_of_statement(root, pos), false);
        if pos != end {
            return false;
        }
        // `python-info-statement-ends-block-p`: not when the statement
        // after this one is as deep or deeper.
        let this = self.py_beginning_of_statement(root, pos);
        let after = self.py_forward_comment(self.py_end_of_statement(root, pos), true);
        let next = self.py_beginning_of_statement(root, after);
        if this < next && self.py_indentation(this, c) <= self.py_indentation(next, c) {
            return false;
        }
        self.py_end_of_block(root, pos, c) == Some(end)
    }

    /// One level of `python-nav--up-list`.
    fn py_up_list(
        &self,
        root: Node<'a>,
        pos: usize,
        forward: bool,
        c: Columns,
    ) -> Result<usize, ScanError> {
        let t = self.text;
        if self.open_damaged_string(t.point_min()..pos).is_some() {
            return Ok(pos);
        }
        match self.py_context(root, pos) {
            Context::Literal => return Ok(pos),
            Context::Brackets => return self.up_list(pos, if forward { 1 } else { -1 }),
            // A missing closing bracket can leave the opener in
            // an error node. The character scan still sees it, so
            // use tree motion within the expression as usual.
            Context::Code if root.has_error() && self.up_list_default(pos, -1).is_ok() => {
                return self
                    .up_list(pos, if forward { 1 } else { -1 })
                    .map_err(|e| {
                        if e.reason.is_none() {
                            self.scan_error("No more sexp to move across", pos, pos)
                        } else {
                            e
                        }
                    });
            }
            Context::Code => {}
        }
        if forward && self.py_at_end_of_block(root, pos, c) {
            // Out to the end of the block around this one.
            let mut q = pos;
            let indentation = self.py_beginning_of_block(root, pos, c).map(|b| {
                q = b;
                self.py_indentation(b, c)
            });
            while indentation.is_some_and(|i| i > 0 && self.py_indentation(q, c) >= i) {
                match self.py_backward_block(root, q) {
                    Some(b) => q = b,
                    None => break,
                }
            }
            let end = self.py_end_of_block(root, q, c);
            return Ok(end.filter(|&e| e > pos).unwrap_or(pos));
        }
        if forward {
            return Ok(self.py_end_of_block(root, pos, c).unwrap_or(pos));
        }
        let at_block = self.py_beginning_of_statement(root, pos) == pos && block_starts_at(t, pos);
        let indentation = self.py_indentation(pos, c);
        if indentation > 0 && at_block {
            // From a block's start, to the start of the block around it.
            let mut q = pos;
            while let Some(b) = self.py_backward_block(root, q) {
                q = b;
                if self.py_indentation(q, c) < indentation {
                    break;
                }
            }
            return Ok(q.min(pos));
        }
        Ok(self.py_beginning_of_block(root, pos, c).unwrap_or(pos))
    }

    /// A Python definition line in code, including a header that the
    /// parser has not recognized yet in the middle of an edit.
    pub fn python_defun_header(&self, pos: usize) -> bool {
        if self.lang != Some(crate::Lang::Python) {
            return false;
        }
        let Some((_, root)) = self.things() else {
            return false;
        };
        let t = self.text;
        let start = skip_blanks(t, t.line_beginning(pos));
        let Some(end) = block_start(t, start) else {
            return false;
        };
        let header = t.slice_string(start..end).to_ascii_lowercase();
        let name = skip_blanks(t, end);
        matches!(
            header.split_ascii_whitespace().last(),
            Some("def" | "class")
        ) && name > end
            && t.char_at(name)
                .is_some_and(|ch| ch == '_' || ch.is_alphabetic())
            && self.py_context(root, start) == Context::Code
    }

    /// The offset python-mode guesses for the buffer
    /// (`python-indent-guess-indent-offset`): the indentation of what
    /// follows the first block start at column 0 whose statement ends
    /// with a colon.
    pub fn python_guess_offset(&self, tab_width: usize) -> Option<usize> {
        if self.lang != Some(crate::Lang::Python) {
            return None;
        }
        let (_, root) = self.things()?;
        let tab_width = tab_width.max(1);
        let t = self.text;
        let mut bol = 0;
        while bol < t.len() {
            if skip_blanks(t, bol) == bol
                && let Some(end) = block_start(t, bol)
                && self.py_context(root, end) == Context::Code
            {
                let stmt = self.py_forward_comment(self.py_end_of_statement(root, bol), false);
                if t.char_before(stmt) == Some(':') {
                    let body = self.py_forward_comment(stmt, true);
                    let c = Columns {
                        tab_width,
                        offset: 0,
                    };
                    return Some(self.py_indentation(body, c)).filter(|&i| i > 0);
                }
            }
            bol = t.eol(bol) + 1;
        }
        None
    }

    /// `python-nav-up-list` with `n` (`C-M-u` is its negative,
    /// `python-nav-backward-up-list`): out of `n` levels, each the
    /// brackets around `pos` or else the block it is in. Backward that is
    /// the block's first statement, and from there the start of the
    /// block around it; forward, the block's end. In a string or a
    /// comment, and at the top level, it stays where it is. Use the
    /// buffer's offset as determined on mode activation. `None` in
    /// another language.
    pub fn python_up_list(
        &self,
        pos: usize,
        n: i64,
        tab_width: usize,
        offset: usize,
    ) -> Option<Result<usize, ScanError>> {
        if self.lang != Some(crate::Lang::Python) {
            return None;
        }
        let (_, root) = self.things()?;
        let c = Columns {
            tab_width: tab_width.max(1),
            offset: offset.max(1),
        };
        let mut p = pos;
        for _ in 0..n.unsigned_abs() {
            p = match self.py_up_list(root, p, n > 0, c) {
                Ok(q) => q,
                Err(e) => return Some(Err(e)),
            };
        }
        Some(Ok(p))
    }
}
