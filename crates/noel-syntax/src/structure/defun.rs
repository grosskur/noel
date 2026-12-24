//! Defuns: `beginning-of-defun`, `end-of-defun` and `mark-defun`.
//!
//! With a tree, a defun is a node of one of the language's defun kinds,
//! nested or not. Without one, as in Emacs's `text-mode`, a defun starts
//! with an opening bracket in column 0 and ends where `forward-sexp` from
//! it does.

use std::ops::Range;

use tree_sitter::Node;

use super::Structure;
use crate::Lang;

/// A defun: where it starts, the start of that line, where it ends, and
/// the innermost defun around it.
#[derive(Clone, Copy, Debug)]
struct Defun {
    start: usize,
    line: usize,
    end: Option<usize>,
    parent: Option<usize>,
}

impl Structure<'_> {
    /// Whether node `n`, of one of the language's defun kinds, is a defun.
    fn counts(&self, n: Node) -> bool {
        let parent = n.parent().map(|p| p.kind());
        match (self.lang, n.kind()) {
            (Some(Lang::Elixir), "call") => crate::language::elixir_definition(self.text, n),
            // As in CC Mode, a top-level declaration with braces.
            (Some(Lang::C), "struct_specifier" | "union_specifier" | "enum_specifier") => {
                parent == Some("translation_unit") && n.child_by_field_name("body").is_some()
            }
            (Some(Lang::C), "type_definition") => n
                .child_by_field_name("type")
                .is_some_and(|t| t.child_by_field_name("body").is_some()),
            // `const f = () => {}` at top level, not every `const`.
            (Some(Lang::JavaScript | Lang::TypeScript | Lang::Tsx), "lexical_declaration") => {
                matches!(parent, Some("program" | "export_statement"))
            }
            // In Typst, `#let`/`#show`/`#set` are wrapped in `code`; include
            // the `#` prefix in the defun so `C-M-a` / `C-M-h` land on `#`.
            (Some(Lang::Typst), "code") => n
                .named_child(0)
                .is_some_and(|c| matches!(c.kind(), "let" | "show" | "set")),
            (Some(Lang::Typst), "let" | "show" | "set") => parent != Some("code"),
            (Some(Lang::Clojure), "list_lit") => parent == Some("source"),
            (Some(Lang::Cue), "field") => {
                parent == Some("source_file") || {
                    let mut c = n.walk();
                    n.named_children(&mut c).any(|ch| ch.kind() == "struct_lit")
                }
            }
            _ => true,
        }
    }

    /// Having a syntax tree need not change Emacs's defun rules.
    /// These modes still use a column-zero opener and forward-sexp.
    fn default_defuns(&self) -> bool {
        matches!(
            self.lang,
            None | Some(
                Lang::Dockerfile
                    | Lang::GoMod
                    | Lang::GoWork
                    | Lang::Make
                    | Lang::Markdown
                    | Lang::Sql
                    | Lang::Starlark
            )
        )
    }

    /// The defuns near `pos`, in order of their starts, outer ones first:
    /// at least `before` lines with defuns starting before `pos` and
    /// `after` lines with defuns after it, where there are that many, and
    /// every defun around `pos`. Only the top-level items near `pos` are
    /// walked.
    fn defuns(&self, pos: usize, before: usize, after: usize) -> Vec<Defun> {
        let Some((tree, kinds)) = self.syntax().filter(|_| !self.default_defuns()) else {
            // open-paren-in-column-0-is-defun-start.
            // Collect delimiters only if we encounter a candidate.
            // A long fenced block can have one on every line.
            let mut ticks: Option<Vec<usize>> = None;
            let mut defun = |line: usize| {
                let start = self.text.line_start(line);
                if !matches!(self.text.char_at(start), Some('(' | '[' | '{')) {
                    return None;
                }
                if self.lang == Some(Lang::Markdown) {
                    let ticks = ticks.get_or_insert_with(|| {
                        self.markdown_backticks(self.text.point_max()).collect()
                    });
                    if ticks.partition_point(|&p| p < start) % 2 == 1 {
                        return None;
                    }
                }
                Some(Defun {
                    start,
                    line: start,
                    end: None,
                    parent: None,
                })
            };
            let here = self.text.line_of(pos);
            let mut out: Vec<Defun> = (0..=here)
                .rev()
                .filter_map(&mut defun)
                .take(before + 1)
                .collect();
            out.reverse();
            out.extend(
                (here + 1..self.text.line_count())
                    .filter_map(defun)
                    .take(after + 1),
            );
            return out;
        };
        // The top-level items: under the root, and under any node that is
        // all there is (HCL's `body`).
        let mut top = tree.root_node();
        while top.child_count() == 1 {
            match top.child(0) {
                Some(c) if !kinds.defun(c) => top = c,
                _ => break,
            }
        }
        let items: Vec<Node> = {
            let mut c = top.walk();
            top.children(&mut c).collect()
        };
        let here = items.partition_point(|c| c.end_byte() <= pos);
        let lines = |ds: &[Defun], f: &dyn Fn(&Defun) -> bool| {
            let mut ls: Vec<usize> = ds.iter().filter(|d| f(d)).map(|d| d.line).collect();
            ls.dedup();
            ls.len()
        };
        // Back from the item at `pos`, then forward from it.
        let mut back: Vec<Vec<Defun>> = Vec::new();
        let mut found = Vec::new();
        for i in (0..here.min(items.len())).rev() {
            let ds = self.defuns_in(kinds, items[i]);
            found.extend(ds.iter().copied());
            back.push(ds);
            found.sort_by_key(|d| d.start);
            if lines(&found, &|d| d.start < pos) > before {
                break;
            }
        }
        let mut out = Vec::new();
        for ds in back.into_iter().rev() {
            let base = out.len();
            out.extend(ds.into_iter().map(|d| Defun {
                parent: d.parent.map(|p| p + base),
                ..d
            }));
        }
        let mut later = 0;
        for &item in items.iter().skip(here) {
            let ds = self.defuns_in(kinds, item);
            later += lines(&ds, &|d| d.line > pos);
            let base = out.len();
            out.extend(ds.into_iter().map(|d| Defun {
                parent: d.parent.map(|p| p + base),
                ..d
            }));
            if later > after {
                break;
            }
        }
        out
    }

    /// The defuns in node `n`, in order of their starts, outer ones first.
    fn defuns_in(&self, kinds: &super::kinds::Kinds, n: Node) -> Vec<Defun> {
        let mut out = Vec::new();
        // Each entry: a defun's end and its index in `out`.
        let mut open: Vec<(usize, usize)> = Vec::new();
        let mut cursor = n.walk();
        'walk: loop {
            let n = cursor.node();
            if kinds.defun(n) && self.counts(n) {
                while open.last().is_some_and(|&(end, _)| end <= n.start_byte()) {
                    open.pop();
                }
                // With the `;` after it: `struct point { ... };`.
                let end = match n.next_sibling() {
                    Some(s) if s.kind() == ";" && s.start_byte() == n.end_byte() => s.end_byte(),
                    _ => n.end_byte(),
                };
                out.push(Defun {
                    start: n.start_byte(),
                    line: self.text.bol(n.start_byte()),
                    end: Some(end),
                    parent: open.last().map(|&(_, i)| i),
                });
                open.push((end, out.len() - 1));
            }
            if !kinds.atom(n) && cursor.goto_first_child() {
                continue;
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    break 'walk;
                }
            }
        }
        out
    }

    /// Where a defun ends: without a tree, where `forward-sexp` from its
    /// start goes, as Emacs's default `end-of-defun-function` does.
    fn end_of(&self, d: &Defun) -> usize {
        d.end
            .unwrap_or_else(|| self.forward_sexp(d.start, 1).unwrap_or(self.text.len()))
    }

    /// Emacs's `beginning-of-defun-raw`, then to the start of the line:
    /// the line of the `n`th defun starting before `pos`, or with negative
    /// `n`, of the `n`th one starting on a later line. Fails at the
    /// buffer's edge.
    fn bod_raw(&self, defuns: &[Defun], pos: usize, n: i64) -> Result<usize, usize> {
        let mut lines: Vec<usize> = if n > 0 {
            defuns
                .iter()
                .filter(|d| d.start < pos)
                .map(|d| d.line)
                .collect()
        } else {
            defuns
                .iter()
                .filter(|d| d.line > pos)
                .map(|d| d.line)
                .collect()
        };
        lines.sort_unstable();
        lines.dedup();
        let k = n.unsigned_abs() as usize;
        match n {
            0 => Ok(self.text.bol(pos)),
            _ if k > lines.len() => Err(if n > 0 { 0 } else { self.text.len() }),
            _ if n > 0 => Ok(lines[lines.len() - k]),
            _ => Ok(lines[k - 1]),
        }
    }

    /// Where the defun starting on line `line` ends: the outermost one
    /// there, or the next one after it.
    fn end_from(&self, defuns: &[Defun], line: usize) -> usize {
        if self.default_defuns() || self.syntax().is_none() {
            // As Emacs's default `end-of-defun-function`.
            return self.forward_sexp(line, 1).unwrap_or(self.text.len());
        }
        let d = defuns
            .iter()
            .find(|d| d.line == line)
            .or_else(|| defuns.iter().find(|d| d.start >= line));
        match d {
            Some(d) => self.end_of(d),
            None => self.text.len(),
        }
    }

    /// After the end of a defun: past the rest of the line if only blanks
    /// or a comment follow. Emacs's `end-of-defun` looks for a character
    /// that starts a comment by itself, as `#` does: a comment that
    /// takes two to start, `//` or `/*`, it stops before. The `<` of an
    /// HTML comment is one that does, in the HTML modes, which mark it
    /// so.
    pub(super) fn skip_after(&self, p: usize) -> usize {
        if p == self.text.bol(p) {
            return p;
        }
        let q = self
            .text
            .chars_from(p)
            .find(|&(_, c)| c != ' ' && c != '\t')
            .map_or(self.text.len(), |(q, _)| q);
        let comment = if self.lang == Some(Lang::Make) {
            self.text.char_at(q) == Some('#') && !self.make_symbol_hash(q)
        } else {
            self.comment_at(q).is_some_and(|c| {
                c.start_byte() == q
                    && (!matches!(self.text.char_at(q), Some('/' | '-' | '<'))
                        || self.sgml_comment(c))
            })
        };
        if self.text.char_at(q) == Some('\n') || comment {
            let eol = self.text.eol(q);
            return self.text.next_char_pos(eol);
        }
        q
    }

    /// Whether the line starting at `bol` has only blanks.
    fn blank_line(&self, bol: usize) -> bool {
        self.text
            .chars_from(bol)
            .take_while(|&(_, c)| c != '\n')
            .all(|(_, c)| c == ' ' || c == '\t')
    }

    /// Whether the line starting at `bol` has comments and blanks only, and
    /// at least one comment.
    fn comment_line(&self, bol: usize) -> bool {
        let eol = self.text.eol(bol);
        let mut p = bol;
        let mut any = false;
        loop {
            p = self
                .text
                .chars_from(p)
                .find(|&(_, c)| c != ' ' && c != '\t')
                .map_or(self.text.len(), |(q, _)| q);
            if p >= eol {
                return any;
            }
            if self.lang == Some(Lang::Cmake) && self.major_mode {
                return self.text.char_at(p) == Some('#')
                    && !self
                        .enclosing(p)
                        .is_some_and(|(n, _)| n.kind() == "quoted_argument");
            }
            // A broken shell command can leave a leading hash as a
            // token inside an error instead of a comment node.
            if self.lang == Some(Lang::Bash)
                && self.text.char_at(p) == Some('#')
                && self
                    .tree
                    .is_some_and(|t| super::treesit::node_at(t.root_node(), p).kind() == "#")
            {
                return true;
            }
            // Marking a definition looks for comments using syntax
            // properties. An edit to the closing tag can change the
            // embedded parser without changing those earlier lines.
            if self.lang == Some(Lang::Mhtml)
                && let Some(page) = self.mhtml
                && let Some((range, lang)) = &page.scanned
                && range.contains(&p)
                && page.edit_lang_at(p).lang() != *lang
            {
                let line = self.text.slice_string(p..eol);
                return (*lang == Lang::JavaScript && line.starts_with("//"))
                    || (matches!(lang, Lang::Css | Lang::JavaScript)
                        && line.starts_with("/*")
                        && line.trim_end().ends_with("*/"));
            }
            // HEEx template comments don't count as preceding HTML
            // comments when marking the next element.
            if self.lang == Some(Lang::Heex) && self.text.starts_with_at(p, "<%!--") {
                return false;
            }
            // PHP's mark-defun uses PHP comment syntax even when
            // the opening tag is on a commented line in HTML.
            if self.lang == Some(Lang::Php) {
                if self.text.starts_with_at(p, "//") {
                    return true;
                }
                if self.text.starts_with_at(p, "<!--") {
                    return false;
                }
            }
            match self.comment_at(p) {
                Some(c) => {
                    // In a malformed attribute the HTML parser can
                    // recover a comment inside the quoted value. Such
                    // text isn't a header for the following element.
                    if self.lang == Some(Lang::Mhtml)
                        && self.sgml_comment(c)
                        && self.syntax_quote(p).is_some()
                    {
                        return false;
                    }
                    any = true;
                    p = c.end_byte();
                    if p >= eol {
                        return true;
                    }
                }
                None => return false,
            }
        }
    }

    /// The start of the comment lines right above the line `line`, or
    /// `line` (Emacs's `beginning-of-defun-comments`).
    pub(super) fn comment_head(&self, line: usize) -> usize {
        // A blank line inside a leading block comment doesn't
        // split it. Never pull in a line of code that ends with
        // a comment, or treat a Lua long bracket as a block starter.
        let start = |bol| {
            // CMake's bracket comments don't extend a '#' header
            // beyond its physical line in cmake-ts-mode.
            if self.lang == Some(Lang::Cmake) && self.major_mode {
                return bol;
            }
            self.comment_at(bol)
                .filter(|n| n.start_byte() < bol && !self.line_comment(*n))
                .map(|n| self.text.bol(n.start_byte()))
                .filter(|&line| self.comment_line(line))
                .unwrap_or(bol)
        };
        // Tree-sitter can parse declarations after an unfinished
        // C comment opener. The lines following it still count as
        // comment text for mark-defun, up to the opener's own line.
        if self.lang == Some(Lang::C)
            && let Some(at) = self.unfinished_block_comment(line)
        {
            return self.text.next_char_pos(self.text.eol(at));
        }
        // Recover a leading comment even if the grammar
        // resumed parsing on a line still inside it. A trailing comment
        // after code doesn't make the line part of the next defun.
        let leading = |at| {
            let bol = self.text.bol(at);
            self.text
                .chars_from(bol)
                .take_while(|&(q, _)| q < at)
                .all(|(_, c)| matches!(c, ' ' | '\t'))
                .then_some(bol)
        };
        if matches!(self.lang, Some(Lang::Css | Lang::Java))
            && let Some(at) = self.unfinished_block_comment(line)
            && let Some(head) = leading(at)
        {
            return head;
        }
        if self.lang == Some(Lang::Html)
            && self.tree.is_some_and(|tree| tree.root_node().has_error())
        {
            for (p, c) in self.text.chars_before(line) {
                if c == '>'
                    && self.sgml_comment_close(p)
                    && (self.text.next_char_pos(self.text.eol(p)) != line
                        || self
                            .text
                            .chars_from(p + 1)
                            .take_while(|&(q, _)| q < line)
                            .any(|(_, c)| !c.is_whitespace()))
                {
                    break;
                }
                if c == '<' && self.text.starts_with_at(p, "<!--") {
                    if self.comment_at(p).is_none()
                        && let Some(head) = leading(p)
                    {
                        return head;
                    }
                    break;
                }
            }
        }
        let mut head = start(line);
        while head > 0 {
            let prev = self.text.bol(head - 1);
            if self.blank_line(prev) || !self.comment_line(prev) {
                break;
            }
            head = start(prev);
        }
        head
    }

    /// `beginning-of-defun` (`C-M-a`): the start of the line where the
    /// `n`th defun before `pos` starts, or with negative `n`, the `n`th
    /// defun on a later line. Defuns nest: inside a method, the method's
    /// line comes first. `None` if there aren't that many; Emacs's modes
    /// then go to the buffer's edge.
    pub fn beginning_of_defun(&self, pos: usize, n: i64) -> Option<usize> {
        if let Some(p) = self.ts_defun_motion(pos, n, false) {
            return Some(p);
        }
        let k = n.unsigned_abs() as usize;
        let defuns = self.defuns(pos, if n > 0 { k } else { 0 }, if n < 0 { k } else { 0 });
        self.bod_raw(&defuns, pos, n).ok()
    }

    /// `end-of-defun` (`C-M-e`): the end of the defun at `pos`, or of the
    /// next one if `pos` is after its end; past the rest of its last line
    /// if that is blank or a comment. Negative `n` goes back to previous
    /// ends. This follows Emacs's `end-of-defun`, which finds the defun to
    /// end from `beginning-of-defun`: so from a line between two methods,
    /// it goes to the end of the next one. `None` if there aren't that many
    /// defuns; Emacs's modes then go to the buffer's edge.
    pub fn end_of_defun(&self, pos: usize, n: i64) -> Option<usize> {
        if let Some(p) = self.ts_defun_motion(pos, n, true) {
            return Some(p);
        }
        let k = n.unsigned_abs() as usize + 3;
        let defuns = self.defuns(pos, k, k);
        if defuns.is_empty() && !self.default_defuns() && self.syntax().is_some() {
            return None;
        }
        let mut arg = if n == 0 { 1 } else { n };
        let mut beg = self
            .bod_raw(&defuns, self.text.eol(pos), 1)
            .unwrap_or_else(|edge| edge);
        let end = self.end_from(&defuns, beg);
        let mut p = if arg <= 1 { self.skip_after(end) } else { end };
        if arg > 0 {
            if p > pos {
                arg -= 1;
            } else {
                p = pos;
            }
            if arg != 0 {
                p = match self.bod_raw(&defuns, p, -arg) {
                    Ok(line) => self.end_from(&defuns, line),
                    Err(_) => return None,
                };
            }
            return Some(self.skip_after(p));
        }
        if p < pos {
            arg += 1;
        }
        if arg != 0 {
            let line = self.bod_raw(&defuns, beg, -arg).ok()?;
            beg = line;
            p = self.end_from(&defuns, line);
        }
        p = self.skip_after(p);
        // If that didn't move back, try further back.
        while arg < 0 && p >= pos {
            let line = self.bod_raw(&defuns, beg, -arg).ok()?;
            if line >= beg {
                return Some(line);
            }
            beg = line;
            p = self.skip_after(self.end_from(&defuns, line));
        }
        Some(p)
    }

    /// `prog-fill-reindent-defun` in a mode without treesit defun motion.
    /// The default end is a single balanced expression. A scan error
    /// must abort before reindenting any part of an unfinished form.
    pub fn defun_to_reindent(&self, pos: usize) -> Result<Range<usize>, super::ScanError> {
        let start = self
            .beginning_of_defun(pos, 1)
            .unwrap_or(self.text.point_min());
        let end = if self.default_defuns() {
            self.skip_after(self.forward_sexp(start, 1)?)
        } else {
            self.end_of_defun(start, 1).unwrap_or(self.text.point_max())
        };
        Ok(start..end)
    }

    /// At the buffer edge, distinguish a default defun that runs to EOF
    /// from a failed scan. Interactive commands stop at the start of
    /// the form and report the scan's reason in the latter case.
    pub fn default_defun_error(
        &self,
        pos: usize,
        n: i64,
        marking: bool,
    ) -> Option<(usize, super::ScanError)> {
        if !self.default_defuns() {
            return None;
        }
        let start = self
            .beginning_of_defun(self.text.line_limit(pos), 1)
            .unwrap_or(self.text.point_min());
        // mark-defun includes a preceding comment. The first end
        // search then starts at the previous definition or the buffer
        // start. If it scans straight through the comments into the
        // broken form, point stays where that search began.
        if marking && (self.comment_head(start) < start || pos == start) {
            let before = self
                .beginning_of_defun(start, 1)
                .unwrap_or(self.text.point_min());
            if let Err(error) = self.forward_sexp(before, 1) {
                return Some((before, error));
            }
        }
        let end = match self.forward_sexp(start, 1) {
            Err(err) => return Some((start, err)),
            Ok(end) if n <= 1 => self.skip_after(end),
            Ok(end) => end,
        };
        // Between definitions the requested scan may begin at a
        // subsequent opener. A missing closing bracket leaves point
        // there, just as when starting inside the unfinished form.
        let remaining = n - i64::from(end > pos);
        if remaining <= 0 {
            return None;
        }
        let next = self.beginning_of_defun(pos.max(end), -remaining)?;
        self.forward_sexp(next, 1).err().map(|err| (next, err))
    }

    /// `beginning-of-defun-comments`: the start of the comment lines right
    /// above the `n`th defun before `pos`, or above `pos`'s own line when
    /// there aren't that many.
    pub fn beginning_of_defun_comments(&self, pos: usize, n: i64) -> usize {
        self.comment_head(self.text.bol(self.defun_line(pos, n)))
    }

    /// Lisp's `beginning-of-defun`, as `mark-defun` calls it: the start of
    /// the line where the `n`th defun before `pos` starts (after it, with
    /// negative `n`), and `pos` itself when a tree-sitter mode has none.
    pub fn defun_line(&self, pos: usize, n: i64) -> usize {
        match self.beginning_of_defun(pos, n) {
            Some(p) if p != pos => self.text.bol(p),
            Some(p) => p,
            None if n > 0 => 0,
            None => self.text.len(),
        }
    }

    /// The defun containing or preceding `pos`, or the first defun in
    /// the buffer. Repositioning a window needs to know if none exists.
    pub fn defun_range_back(&self, pos: usize) -> Option<Range<usize>> {
        self.backward_range(pos, false)
    }

    /// The defun `mark-defun` starts from with an argument that isn't
    /// positive: from the comment lines right above it to its end, as
    /// [`Structure::defun_range`] has it but without the blank lines
    /// above, and the defun before `pos` when `pos` is after its end.
    pub fn defun_range_back_for_mark(&self, pos: usize) -> Option<Range<usize>> {
        self.backward_range(pos, true)
    }

    fn backward_range(&self, pos: usize, marking: bool) -> Option<Range<usize>> {
        if self.things().is_some() {
            return Some(self.ts_defun_to_mark(pos, true));
        }
        let defuns = self.defuns(pos, 1, 1);
        // With no column-zero opener, a negative argument marks from
        // the buffer start to the initial expression's end, or to EOF
        // if point has already passed it.
        if marking && self.default_defuns() && defuns.first().is_none_or(|d| d.line > pos) {
            let end = self.end_of_defun(pos, 1).unwrap_or(self.text.point_max());
            let start = self.beginning_of_defun_comments(end, 1);
            return Some(start..end);
        }
        let extent = |d: &Defun| self.comment_head(d.line)..self.skip_after(self.end_of(d));
        let around = defuns
            .iter()
            .filter(|d| extent(d).contains(&pos))
            .max_by_key(|d| d.start);
        let before = defuns
            .iter()
            .filter(|d| extent(d).end <= pos)
            .max_by_key(|d| d.start);
        around
            .or(before)
            .or(defuns.iter().min_by_key(|d| d.start))
            .map(extent)
    }

    /// Where `mark-defun` puts the mark to take in one more defun after
    /// `pos`: lisp's `end-of-defun` from there, which a tree-sitter mode's
    /// own `C-M-e` isn't. It stays at `pos` when no defun starts after it.
    pub fn end_of_next_defun(&self, pos: usize) -> usize {
        if matches!(self.lang, Some(Lang::Hcl | Lang::Terraform)) {
            return self.hcl_extend(pos);
        }
        if self.things().is_some() {
            return self.lisp_end_of_defun(pos);
        }
        self.end_of_defun(pos, 1).unwrap_or(self.text.len())
    }

    /// What `mark-defun` (`C-M-h`) marks: the defun around `pos`, from the
    /// comment lines right above it (and the blank lines above those) to
    /// the end of its last line. On a blank or comment line before a
    /// defun, the defun after it; between the methods of a class, the next
    /// method; on a line of a class's own code, the class. `None` if there
    /// are no defuns.
    pub fn defun_range(&self, pos: usize) -> Option<Range<usize>> {
        if matches!(self.lang, Some(Lang::Hcl | Lang::Terraform)) {
            return self.hcl_mark(pos);
        }
        if self.things().is_some() {
            return Some(self.ts_mark_defun(pos));
        }
        let defuns = self.defuns(pos, 1, 1);
        // With no column-zero opener, mark-defun marks the first
        // expression. It does the same inside the opening expression
        // of a preamble, before moving on to the first real defun.
        if self.default_defuns() && defuns.first().is_none_or(|d| d.line > pos) {
            let start = self.text.point_min();
            let end = self.skip_after(self.end_from(&defuns, start));
            if defuns.is_empty() || pos < end {
                return Some(start..end);
            }
        }
        let extent = |d: &Defun| self.comment_head(d.line)..self.skip_after(self.end_of(d));
        let around = (0..defuns.len())
            .filter(|&i| extent(&defuns[i]).contains(&pos))
            .max_by_key(|&i| defuns[i].start);
        let bol = self.text.bol(pos);
        let gap = self.blank_line(bol) || self.comment_line(bol);
        let next_in = |parent: Option<usize>| {
            (0..defuns.len())
                .filter(|&i| defuns[i].parent == parent && extent(&defuns[i]).start > pos)
                .min_by_key(|&i| defuns[i].start)
        };
        let target = match around {
            // On a blank or comment line inside it, not above it.
            Some(i) if gap && pos >= defuns[i].line => next_in(Some(i)).unwrap_or(i),
            Some(i) => i,
            None => next_in(None).or_else(|| {
                (0..defuns.len())
                    .filter(|&i| defuns[i].parent.is_none())
                    .max_by_key(|&i| defuns[i].start)
            })?,
        };
        let Range { start, end } = extent(&defuns[target]);
        if self.lang == Some(Lang::C) {
            // CC Mode's `c-mark-function` marks the defun alone.
            return Some(defuns[target].line..end);
        }
        // Back over the blank lines above.
        let start = match self
            .text
            .chars_before(start)
            .find(|&(_, c)| !c.is_whitespace())
        {
            Some((q, _)) => self.text.next_char_pos(self.text.eol(q)).min(start),
            None => 0,
        };
        Some(start..end)
    }
}
