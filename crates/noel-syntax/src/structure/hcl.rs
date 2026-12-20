//! The HCL modes bind block motion directly. A header only counts
//! after its opening brace, even when the parser already has a block.

use std::ops::Range;

use super::{Context, Structure};

impl Structure<'_> {
    fn hcl_opener_before(&self, pos: usize) -> Option<usize> {
        self.text
            .chars_before(pos)
            .take_while(|&(p, _)| p >= self.text.point_min())
            .find(|&(p, ch)| {
                ch == '{' && self.context_at(self.text.line_beginning(p)) == Context::Code
            })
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
        let end = if self.context_at(open) == Context::Comment {
            self.up_list(t.line_limit(open), 1)
        } else {
            self.forward_sexp(open, 1)
        }
        .unwrap_or(limit)
        .min(limit);
        t.next_char_pos(t.line_limit(end)).min(limit)
    }

    fn hcl_opener_from(&self, start: usize, limit: usize) -> Option<usize> {
        self.text
            .chars_from(start)
            .take_while(|&(p, _)| p < limit)
            .find(|&(p, ch)| ch == '{' && self.context_at(p) == Context::Code)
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
                    (t.line_beginning(p) == p)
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
        let hi = t.point_max();
        let mut open = self
            .hcl_opener_before(t.line_limit(pos))
            .or_else(|| self.hcl_opener_from(pos, hi))?;
        let mut end = self.hcl_after_block(open);
        if end <= pos {
            // After an inner block, mark the containing declaration.
            open = self
                .up_list(open, -1)
                .ok()
                .filter(|&p| p >= lo && t.char_at(p) == Some('{'))
                .or_else(|| self.hcl_opener_from(lo, hi))?;
            end = self.hcl_after_block(open);
        }
        let mut start = self.comment_head(self.hcl_header(open)).max(lo);
        if pos == open && pos == t.line_beginning(pos) {
            start = pos;
        } else if (start == lo || pos < start)
            && let Some(inner) = self.hcl_opener_before(end)
            && t.line_beginning(inner) > t.line_beginning(open)
        {
            // At the buffer's first declaration a backwards search
            // from the closing brace finds the last nested header.
            let inner_end = self.hcl_after_block(inner);
            if pos < inner_end {
                start = self.comment_head(self.hcl_header(inner)).max(lo);
                end = inner_end;
            }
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
