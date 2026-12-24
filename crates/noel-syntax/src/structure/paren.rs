//! Paren matching: `show-paren-mode` and `blink-matching-paren`.

use std::ops::Range;

use super::Structure;
use super::scan::Scanner;
use super::syntax::{Class, Item, Items, Region, opener_of};
use super::treesit::TsParen;

/// A bracket next to point and its partner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParenMatch {
    /// The bracket next to point.
    pub here: Range<usize>,
    /// The bracket it matches, or `None` if it has none.
    pub there: Option<Range<usize>>,
    /// The brackets don't correspond (`(` and `]`), or `here` has no
    /// partner: shown with `show-paren-mismatch`.
    pub mismatch: bool,
}

impl Structure<'_> {
    /// The bracket item ending at `pos` (backward) or starting there.
    fn bracket(&self, region: &Region, pos: usize, forward: bool) -> Option<Item> {
        if (forward && pos >= region.hi) || (!forward && pos <= region.lo) {
            return None;
        }
        let it = Items::new(self, region, pos, forward).next()?;
        let want = if forward { Class::Open } else { Class::Close };
        if it.class != want || self.escaped(region, it.start) {
            return None;
        }
        Some(it)
    }

    /// Whether the character just before `pos` has closing bracket
    /// syntax. This doesn't search for the opening bracket.
    pub fn closing_bracket_before(&self, pos: usize) -> bool {
        self.bracket(&self.region_at(pos), pos, false).is_some()
    }

    /// Whether the character at `p` follows an odd number of escapes.
    fn escaped(&self, region: &Region, p: usize) -> bool {
        let end = self.text.next_char_pos(p);
        Items::new(self, region, end, false)
            .next()
            .is_some_and(|it| it.start == p && it.quoted)
    }

    /// `show-paren-mode`: with point just after a closing bracket, or else
    /// just before an opening one, that bracket and the one it matches.
    /// Inside a string or comment, its brackets match among themselves.
    /// `None` when point is next to no bracket, or the match found doesn't
    /// lead back to this bracket.
    pub fn paren_match(&self, pos: usize) -> Option<ParenMatch> {
        match self.ts_paren_match(pos) {
            TsParen::Match(m) => return Some(m),
            TsParen::Suppress => return None,
            TsParen::Fallback => {}
        }
        self.paren_match_default(pos)
    }

    fn paren_match_default(&self, pos: usize) -> Option<ParenMatch> {
        self.paren_match_dir(pos, false)
            .or_else(|| self.paren_match_dir(pos, true))
    }

    fn paren_match_dir(&self, pos: usize, forward: bool) -> Option<ParenMatch> {
        let region = self.region_at(pos);
        let it = self.bracket(&region, pos, forward)?;
        let (here, dir) = (it.start..it.end, if forward { 1 } else { -1 });
        let scanner = Scanner::new(self, region);
        let there = match scanner.scan(pos, dir, 0, true) {
            Err(_) => {
                return Some(ParenMatch {
                    here,
                    there: None,
                    mismatch: true,
                });
            }
            Ok(None) => return None,
            Ok(Some(q)) => q,
        };
        // The match must lead back here: a bracket can be escaped, or the
        // scan can skip a string the bracket is in.
        if scanner.scan(there, -dir, 0, true).ok().flatten() != Some(pos) {
            return None;
        }
        let there = if dir == 1 {
            self.text.prev_char_pos(there)..there
        } else {
            there..self.text.next_char_pos(there)
        };
        let (open, close) = if dir == 1 {
            (&here, &there)
        } else {
            (&there, &here)
        };
        let mismatch = self.corresponds(open.start, close.start);
        Some(ParenMatch {
            here,
            there: Some(there),
            mismatch: !mismatch,
        })
    }

    /// Whether the bracket at `open` is the opening one of the bracket at
    /// `close`.
    fn corresponds(&self, open: usize, close: usize) -> bool {
        let (Some(o), Some(c)) = (self.text.char_at(open), self.text.char_at(close)) else {
            return false;
        };
        opener_of(c) == Some(o)
    }

    /// `blink-matching-paren`: for the closing bracket just before `pos`
    /// (one just typed), the opening bracket it matches. `there` is `None`
    /// when there is none ("No matching parenthesis found"), and
    /// `mismatch` is set when the two don't correspond ("Mismatched
    /// parentheses"). `None` when the character before `pos` isn't a
    /// closing bracket.
    pub fn matching_open(&self, pos: usize) -> Option<ParenMatch> {
        // Check whether the character just before `pos` is a closing bracket
        // in its own language's syntax table (e.g. `>` of `<style>` is HTML
        // even though `pos` is the start of embedded CSS).
        let before = pos.saturating_sub(1);
        let sub = self.sub_at(before);
        let check = sub.as_ref().unwrap_or(self);
        let region = check.region_at(pos);
        let it = check.bracket(&region, pos, false)?;
        let here = it.start..it.end;
        // An incomplete HEEx tag can parse the newly typed closer
        // itself as an attribute name. Match the raw opening bracket.
        let motion = if self.lang == Some(crate::Lang::Heex)
            && self.tree.is_some_and(|tree| {
                let n = super::treesit::node_at(tree.root_node(), before);
                n.kind() == "attribute_name" && n.start_byte() == before
            }) {
            self.forward_sexp_default(pos, -1)
        } else {
            self.forward_sexp(pos, -1)
        };
        let open = motion.ok().map(|mut p| {
            // backward-sexp went back over prefixes: forward to the bracket.
            for item in Items::new(check, &region, p, true) {
                if item.class != Class::Prefix || item.start >= it.start {
                    break;
                }
                p = item.end;
            }
            p
        });
        // A tree-sitter mode may step back over the closing token
        // itself. Its syntax entry has the same matching character.
        let mismatch = open.is_none_or(|o| {
            self.text.char_at(o) != self.text.char_at(here.start)
                && !self.corresponds(o, here.start)
        });
        Some(ParenMatch {
            here,
            there: open.map(|o| o..self.text.next_char_pos(o)),
            mismatch,
        })
    }

    /// The text `blink-matching-paren` shows after "Matches " for an
    /// opening bracket at `open` that is off-screen: its line up to the
    /// bracket; or, if only blanks precede it, the bracket and the rest of
    /// its line; or, if nothing follows it either, the previous non-blank
    /// line, "..." and the bracket.
    pub fn blink_context(&self, open: usize) -> String {
        let text = self.text;
        let bol = text.bol(open);
        let eol = text.eol(open);
        let blank = |r: Range<usize>| text.slice_string(r).chars().all(|c| c == ' ' || c == '\t');
        let after = text.next_char_pos(open).min(eol);
        if !blank(bol..open) {
            return text.slice_string(bol..after);
        }
        if !blank(after..eol) {
            return text.slice_string(open..eol);
        }
        let bracket = text.slice_string(open..after);
        match text
            .chars_before(open)
            .find(|&(_, c)| !matches!(c, ' ' | '\t' | '\n'))
        {
            Some((q, c)) => {
                let line = text.slice_string(text.bol(q)..q + c.len_utf8());
                format!("{line}...{bracket}")
            }
            None => bracket,
        }
    }
}
