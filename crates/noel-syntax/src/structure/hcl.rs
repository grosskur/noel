//! The HCL modes bind block motion directly. A header only counts
//! after its opening brace, even when the parser already has a block.

use std::ops::Range;

use super::{Context, Structure};
use crate::Lang;

impl Structure<'_> {
    pub(super) fn hcl_recovery(&self) -> bool {
        matches!(self.lang, Some(Lang::Hcl | Lang::Terraform))
            && self.tree.is_some_and(|tree| tree.root_node().has_error())
    }

    /// A split quote can span several error nodes, even swallowing a
    /// hash that the grammar marked as a comment. Resume at a complete
    /// delimiter, as the syntax table does.
    pub(super) fn hcl_literal(&self, pos: usize) -> Option<(Context, Range<usize>)> {
        self.hcl_literal_from(self.text.point_min(), pos)
    }

    pub(super) fn hcl_literal_from(
        &self,
        from: usize,
        pos: usize,
    ) -> Option<(Context, Range<usize>)> {
        let t = self.text;
        let limit = t.point_max();
        let mut chars = t.chars_from(from).take_while(|&(p, _)| p < limit);
        while let Some((start, c)) = chars.next() {
            if start >= pos {
                break;
            }
            if c == '"' {
                let mut end = limit;
                let mut closed = false;
                while let Some((at, ch)) = chars.next() {
                    if ch == '"' {
                        end = at + 1;
                        closed = true;
                        break;
                    }
                    if ch == '\\' {
                        chars.next();
                    }
                }
                if !closed || pos < end {
                    return Some((Context::String, start..end));
                }
            } else if c == '#' || (c == '/' && t.starts_with_at(start, "//")) {
                let end = chars.find(|&(_, ch)| ch == '\n').map_or(limit, |(p, _)| p);
                if pos <= end {
                    return (c == '#' || pos > start + 1).then_some((Context::Comment, start..end));
                }
            } else if c == '/' && t.starts_with_at(start, "/*") {
                chars.next();
                let close =
                    chars.find(|&(p, ch)| ch == '*' && p + 2 <= limit && t.starts_with_at(p, "*/"));
                chars.next();
                let end = close.map_or(limit, |(p, _)| p + 2);
                if close.is_none() || pos < end {
                    return (pos > start + 1).then_some((Context::Comment, start..end));
                }
            }
        }
        None
    }

    // A continuation of a label cannot introduce a nested block.
    // With no earlier block a split label still gives the first header.
    fn hcl_header_line(&self, open: usize) -> bool {
        let line = self.text.line_beginning(open);
        self.context_at(line) == Context::Code
            || !self
                .text
                .chars_before(line)
                .take_while(|&(p, _)| p >= self.text.point_min())
                .any(|(_, c)| c == '{')
    }

    fn hcl_opener_before(&self, pos: usize) -> Option<usize> {
        self.text
            .chars_before(pos)
            .take_while(|&(p, _)| p >= self.text.point_min())
            .find(|&(p, ch)| ch == '{' && self.hcl_header_line(p))
            .map(|(p, _)| p)
    }

    fn hcl_header(&self, open: usize) -> usize {
        // A brace in the first column ends the previous line's header.
        let t = self.text;
        t.line_beginning(t.prev_char_pos(open).max(t.point_min()))
    }

    fn hcl_after_block(&self, open: usize) -> usize {
        let t = self.text;
        let limit = t.point_max();
        // A grammar error can discard the block node. Scan from the
        // opening brace itself, even for an unfinished block, and stop
        // at EOF if there's no matching close.
        // A commented header can be the last line containing an
        // opening brace. Its line ends before the next code delimiter.
        // End motion follows the first opening brace on the
        // header line, including one in a quoted or commented label.
        let open = self
            .hcl_opener_from(self.hcl_header(open), open)
            .unwrap_or(open);
        let end = if let Some((_, range)) = self.literal_at(open) {
            let mut p = t.line_limit(range.end);
            while let Some((Context::String, text)) = self.literal_at(p)
                && text.end > p
            {
                p = t.line_limit(text.end);
            }
            self.up_list(p, 1)
        } else {
            self.forward_sexp(open, 1)
        }
        .unwrap_or(limit)
        .min(limit);
        // A stray ) or ] can exhaust the list depth. The block
        // boundary still needs a right brace, even on a later line.
        let end = if end < limit && matches!(t.char_before(end), Some(')' | ']')) {
            t.chars_from(end)
                .take_while(|&(p, _)| p < limit)
                .find(|&(p, c)| c == '}' && self.context_at(p) == Context::Code)
                .map_or(limit, |(p, _)| p)
        } else {
            end
        };
        t.next_char_pos(t.line_limit(end)).min(limit)
    }

    fn hcl_opener_from(&self, start: usize, limit: usize) -> Option<usize> {
        self.text
            .chars_from(start)
            .take_while(|&(p, _)| p < limit)
            .find(|&(p, ch)| ch == '{' && self.hcl_header_line(p))
            .map(|(p, _)| p)
    }

    /// HCL's `C-M-a` stops at the last header reached. With no
    /// earlier header it leaves point alone.
    pub fn hcl_block_start(&self, mut pos: usize, count: i64) -> usize {
        let mut seen = 0;
        while let Some(open) = self.hcl_opener_before(pos) {
            pos = self.hcl_header(open);
            seen += 1;
            if seen == count {
                break;
            }
        }
        pos
    }

    /// HCL's `C-M-e` goes to the line after the block. At top level
    /// it considers a following header first. Inside a block it uses
    /// the last header passed, including one beginning at point.
    pub fn hcl_block_end(&self, pos: usize, count: i64) -> Option<usize> {
        let t = self.text;
        let limit = t.point_max();
        let line = t.line_beginning(pos);
        let below = |p| t.next_char_pos(t.line_limit(p)).min(limit);
        let at = self.literal_at(pos).map_or(pos, |(_, r)| r.start);
        let top = match self.up_list(at, -1) {
            Err(_) => true,
            Ok(open) => t.char_at(pos) == Some('}') && self.up_list(open, -1).is_err(),
        };
        let next = if top {
            self.hcl_opener_from(
                if line == pos && t.char_at(pos) != Some('{') {
                    line
                } else {
                    below(pos)
                },
                limit,
            )
        } else {
            None
        };
        if count <= 0 {
            return Some(next.map_or(pos, |p| p + 1));
        }
        let mut p = pos;
        for i in 0..count {
            let open = next
                .filter(|_| i == 0)
                .or_else(|| {
                    (t.line_beginning(p) == p && t.char_at(p) != Some('{'))
                        .then(|| self.hcl_opener_from(p, t.line_limit(p)))
                        .flatten()
                })
                .or_else(|| self.hcl_opener_before(p))
                .or_else(|| self.hcl_opener_from(p, limit))?;
            let after = self.hcl_after_block(open);
            if after <= p {
                return Some(after);
            }
            p = after;
        }
        Some(p)
    }

    /// Reindent the block whose opening brace precedes point. The
    /// search for its end starts on the header, so a split header
    /// can still select an earlier block.
    pub fn hcl_reindent(&self, pos: usize) -> Option<Range<usize>> {
        let t = self.text;
        let start = t.line_beginning(self.hcl_block_start(pos, 1));
        let open = self
            .hcl_opener_before(t.line_limit(start))
            .or_else(|| self.hcl_opener_from(start, t.point_max()))?;
        Some(start..self.hcl_after_block(open).max(start))
    }

    /// Extending a marked block takes in the next block. After the
    /// last one the mode leaves the mark at its first header.
    pub(super) fn hcl_extend(&self, pos: usize) -> usize {
        let t = self.text;
        if let Some(next) = self.hcl_opener_from(pos, t.point_max()) {
            self.hcl_after_block(next)
        } else if let Some(end) = self.hcl_block_end(pos, 1).filter(|&p| p > pos) {
            end
        } else {
            self.hcl_block_start(pos, 0)
        }
    }

    /// The header whose block `mark-defun` selects. Incomplete
    /// attributes can leave even a balanced block without a parse
    /// node, so use the same header search as the movement commands.
    pub(super) fn hcl_mark(&self, pos: usize) -> Option<Range<usize>> {
        let t = self.text;
        let lo = t.point_min();
        // Before its opening brace a header line still belongs
        // to the preceding block. With none before point, use
        // point's own line, including a preceding comment.
        let heading = |p| self.comment_head(t.line_beginning(p)).max(lo);
        let mut start = heading(self.hcl_block_start(pos, 1));
        let mut end = self.hcl_block_end(start, 1)?;
        let on_brace = t.line_beginning(pos) == pos && t.char_at(pos) == Some('{');
        if on_brace && self.hcl_opener_before(pos).is_none() {
            start = pos;
            end = self.hcl_after_block(pos);
        } else if start == lo && end > pos {
            // Searching back from the first block's end can find
            // the last nested header. Its own leading comments can
            // in turn change where the search for its end begins.
            let from = if self
                .hcl_opener_from(t.line_beginning(pos), t.line_limit(pos))
                .is_some()
            {
                self.hcl_block_end(t.line_beginning(pos), 1).unwrap_or(end)
            } else {
                end
            };
            let inner = heading(self.hcl_block_start(from, 1));
            if let Some(after) = self.hcl_block_end(inner, 1)
                && pos < after
            {
                start = inner;
                end = after;
            }
        }
        if end <= pos {
            // A new header on this line follows the previous block.
            // Past the last one, beginning-of-defun wraps to the
            // earliest header it can reach.
            let at = self
                .hcl_opener_from(t.line_beginning(pos), t.line_limit(pos))
                .map_or_else(
                    || self.hcl_block_start(pos, 0),
                    |p| self.hcl_block_start(self.hcl_after_block(p), 1),
                );
            start = heading(at);
            end = self.hcl_block_end(start, 1)?;
        }
        while start > lo {
            let before = t.line_beginning(start - 1);
            if !t.slice_string(before..start).trim().is_empty() {
                break;
            }
            start = before;
        }
        Some(start..end)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Lang, Structure};
    use noel_text::Text;

    // The installed HCL mode can loop looking for a close at EOF,
    // so a batch oracle recording of this unfinished edit is unsafe.
    #[test]
    fn unfinished_block_stops_at_the_accessible_end() {
        let src = "job \"café\" {\n  count = 1\n}\n";
        let mut text = Text::from_str(src);
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&Lang::Hcl.grammar()).unwrap();
        let tree = parser.parse(src, None).unwrap();
        let limit = src.find('}').unwrap();
        text.narrow(0..limit);
        let st = Structure::new(&text, Some(&tree), Some(Lang::Hcl));
        assert_eq!(st.hcl_block_end(0, 1), Some(limit));
        assert_eq!(st.hcl_mark(0), Some(0..limit));
    }
}
