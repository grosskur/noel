//! The sexp and list scanner: what Emacs's `scan-lists` and `scan-sexps`
//! do, over the items of `syntax.rs`.
//!
//! A scan moves over `count` things in one direction, counting brackets.
//! `depth` is the bracket depth to finish at, relative to the start: a
//! sexp scan finishes after a symbol, string or list at depth 0, and a list
//! scan only after a list. Starting at depth 1 moves out of the enclosing
//! list (`up-list`), starting at -1 into the next one (`down-list`).

use super::syntax::{Class, Item, Items, Region};
use super::{ScanError, Structure};

const UNBALANCED: &str = "Unbalanced parentheses";
const PREMATURE: &str = "Containing expression ends prematurely";

pub(super) struct Scanner<'s, 't> {
    st: &'s Structure<'t>,
    region: Region<'t>,
}

impl<'s, 't> Scanner<'s, 't> {
    pub(super) fn new(st: &'s Structure<'t>, region: Region<'t>) -> Self {
        Scanner { st, region }
    }

    /// Scan `count` sexps (`sexp`) or lists from `from`, starting at
    /// `depth`. `None` means the scan reached the buffer's edge between
    /// things; the commands then go to that edge.
    pub(super) fn scan(
        &self,
        from: usize,
        count: i64,
        depth: i64,
        sexp: bool,
    ) -> Result<Option<usize>, ScanError> {
        let from = from.clamp(self.region.lo, self.region.hi);
        if count > 0 {
            self.forward(from, count, depth, sexp)
        } else if count < 0 {
            self.backward(from, count.saturating_neg(), depth, sexp)
        } else {
            Ok(Some(from))
        }
    }

    fn forward(
        &self,
        from: usize,
        mut count: i64,
        mut depth: i64,
        sexp: bool,
    ) -> Result<Option<usize>, ScanError> {
        let min_depth = depth.min(0);
        let mut last_good = from;
        let mut items = Items::new(self.st, &self.region, from, true);
        let mut pos = from;
        while count > 0 {
            loop {
                // Inside a list, whole nodes can be skipped.
                let Some(it) = items.next_item(depth >= 1) else {
                    return self.edge(depth, last_good, self.region.hi, true);
                };
                if depth == min_depth {
                    last_good = it.start;
                }
                match it.class {
                    Class::Space | Class::Prefix => {}
                    Class::Unclosed => {
                        return Err(self.error(UNBALANCED, last_good, self.region.hi));
                    }
                    Class::Escape => {
                        // The escaped character is part of a symbol.
                        let Some(q) = items.next() else {
                            return Err(self.error(UNBALANCED, last_good, self.region.hi));
                        };
                        if depth == 0 && sexp {
                            pos = self.symbol_end(&mut items, q.end)?;
                            break;
                        }
                    }
                    Class::Word => {
                        if depth == 0 && sexp {
                            pos = self.symbol_end(&mut items, it.end)?;
                            break;
                        }
                    }
                    Class::Open => {
                        depth += 1;
                        if depth == 0 {
                            pos = it.end;
                            break;
                        }
                    }
                    Class::Close => {
                        depth -= 1;
                        if depth == 0 {
                            pos = it.end;
                            break;
                        }
                        if depth < min_depth {
                            return Err(self.error(PREMATURE, last_good, it.end));
                        }
                    }
                    Class::Atom => {
                        if depth == 0 && sexp {
                            pos = it.end;
                            break;
                        }
                    }
                }
            }
            count -= 1;
        }
        Ok(Some(pos))
    }

    /// The end of the symbol whose first character ends at `pos`.
    fn symbol_end(&self, items: &mut Items<'_, 't>, mut pos: usize) -> Result<usize, ScanError> {
        while let Some(it) = items.peek() {
            match it.class {
                Class::Word | Class::Prefix => {
                    items.next();
                    pos = it.end;
                }
                Class::Escape => {
                    items.next();
                    let Some(q) = items.next() else {
                        return Err(self.error(UNBALANCED, it.start, self.region.hi));
                    };
                    pos = q.end;
                }
                _ => break,
            }
        }
        Ok(pos)
    }

    fn backward(
        &self,
        from: usize,
        mut count: i64,
        mut depth: i64,
        sexp: bool,
    ) -> Result<Option<usize>, ScanError> {
        let min_depth = depth.min(0);
        let mut last_good = from;
        let mut items = Items::new(self.st, &self.region, from, false);
        let mut pos = from;
        while count > 0 {
            loop {
                let Some(it) = items.next_item(depth >= 1) else {
                    return self.edge(depth, last_good, self.region.lo, false);
                };
                if depth == min_depth {
                    // Backward, a string or comment is seen first by its
                    // last character.
                    last_good = self.st.text.prev_char_pos(it.end);
                }
                let mut start = it.start;
                let class = if it.quoted {
                    // The escape before it goes with it.
                    if let Some(e) = items.next() {
                        start = e.start;
                    }
                    Class::Word
                } else {
                    it.class
                };
                match class {
                    Class::Space | Class::Prefix => {}
                    Class::Unclosed => {
                        return Err(self.error(UNBALANCED, last_good, self.region.lo));
                    }
                    Class::Word | Class::Escape => {
                        if depth == 0 && sexp {
                            pos = self.symbol_start(&mut items, start);
                            break;
                        }
                    }
                    Class::Close => {
                        depth += 1;
                        if depth == 0 {
                            pos = it.start;
                            break;
                        }
                    }
                    Class::Open => {
                        depth -= 1;
                        if depth == 0 {
                            pos = it.start;
                            break;
                        }
                        if depth < min_depth {
                            return Err(self.error(PREMATURE, last_good, it.start));
                        }
                    }
                    Class::Atom => {
                        if depth == 0 && sexp {
                            pos = it.start;
                            break;
                        }
                    }
                }
            }
            count -= 1;
        }
        Ok(Some(pos))
    }

    /// The start of the symbol whose last character starts at `pos`.
    fn symbol_start(&self, items: &mut Items<'_, 't>, mut pos: usize) -> usize {
        while let Some(it) = items.peek() {
            if it.quoted {
                items.next();
                let esc: Option<Item> = items.next();
                pos = esc.map_or(it.start, |e| e.start);
            } else if matches!(it.class, Class::Word | Class::Prefix) {
                items.next();
                pos = it.start;
            } else {
                break;
            }
        }
        pos
    }

    /// The scan ran into the region's edge at `at`.
    fn edge(
        &self,
        depth: i64,
        last_good: usize,
        at: usize,
        forward: bool,
    ) -> Result<Option<usize>, ScanError> {
        if depth != 0 {
            return Err(self.error(UNBALANCED, last_good, at));
        }
        if self.region.walled() {
            // The inside of a string or comment ends like a list.
            let (start, end) = self.wall(forward);
            return Err(self.error(PREMATURE, start, end));
        }
        Ok(None)
    }

    /// Whether `e` is the scan running into the region's edge, and not
    /// into a bracket inside it that nothing in the region matches.
    pub(super) fn at_wall(&self, e: &ScanError, forward: bool) -> bool {
        let (start, end) = self.wall(forward);
        e.obstacle == (start.min(end)..start.max(end))
    }

    /// The delimiter a scan in a walled region runs into: the closing one
    /// forward, the opening one backward (reported at its start, as Emacs
    /// reports an opening bracket).
    fn wall(&self, forward: bool) -> (usize, usize) {
        use super::syntax::RegionKind;
        let (lo, hi) = (self.region.lo, self.region.hi);
        let (start, end) = match self.region.kind {
            RegionKind::Inside { node, .. } | RegionKind::Code { node, .. } => {
                (node.start_byte(), node.end_byte())
            }
            RegionKind::Plain(_) => (lo, hi),
        };
        if forward { (hi, end) } else { (start, start) }
    }

    pub(super) fn error(&self, reason: &'static str, start: usize, end: usize) -> ScanError {
        self.st.scan_error(reason, start, end)
    }
}

impl Structure<'_> {
    pub(super) fn scan_error(&self, reason: &'static str, start: usize, end: usize) -> ScanError {
        let at = |p: usize| self.text.char_index(p) + 1;
        ScanError {
            message: format!("Scan error: \"{reason}\", {}, {}", at(start), at(end)),
            reason: Some(reason),
            obstacle: start.min(end)..start.max(end),
        }
    }
}
