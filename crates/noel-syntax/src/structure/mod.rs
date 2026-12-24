//! Structure-aware motion (design §15.6): sexps, lists and defuns, paren
//! matching, and whether a position is in a string or comment.
//!
//! The primitives behave as the oracle Emacs's do in the author's modes, with
//! one difference by design: brackets and strings come from the syntax
//! tree, which knows which brackets are code, where Emacs's modes scan
//! characters with a syntax table. Without a tree, characters are scanned
//! as in `text-mode`. Positions are byte offsets; error messages use
//! Emacs's 1-based character positions, as the echo area shows them.

mod defun;
mod hcl;
mod kinds;
mod paren;
mod python;
mod scan;
pub(crate) mod shell;
mod syntax;
mod treesit;

use std::ops::Range;

use noel_text::Text;
use tree_sitter::{Node, Tree};

use self::scan::Scanner;
use self::syntax::{Class, Enclosing, Items, Region, RegionKind};
use crate::Lang;
use crate::mhtml::MhtmlTrees;

pub use self::paren::ParenMatch;
pub use self::treesit::{Things, things};

/// What the primitives look at: the text, and the tree and its language
/// when the buffer has them. The tree must be up to date with the text; a
/// tree without a language is not used.
#[derive(Clone, Copy)]
pub struct Structure<'a> {
    pub text: &'a Text,
    pub tree: Option<&'a Tree>,
    pub lang: Option<Lang>,
    /// Share the buffer's embedded trees with redisplay when available.
    layers: Option<&'a crate::layers::Layers>,
    /// Embedded trees for a page.
    pub mhtml: Option<&'a MhtmlTrees>,
    /// Whether the tree-sitter modes' motion is used for languages that
    /// have it ([`things`]).
    treesit: bool,
    /// The editor's active major mode can give a parsed token different
    /// syntax from what a standalone query on the grammar would see.
    major_mode: bool,
    /// The position a character scan doesn't go back past, as if the text
    /// started there: `blink-matching-paren` looks only so far.
    floor: usize,
    /// An HTML tag end given punctuation syntax by a narrowed scan.
    sgml_punctuation: Option<usize>,
}

/// What a position is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    Code,
    String,
    Comment,
}

/// Why a motion failed.
///
/// `message` is what the oracle Emacs shows in the echo area when the Lisp
/// function signals the error. The interactive commands replace scan
/// errors with messages of their own: `forward-sexp`, `backward-sexp` and
/// `kill-sexp` show "No next sexp" or "No previous sexp", `forward-list`
/// and `backward-list` "No next group" or "No previous group", `down-list`
/// "At bottom level", `transpose-sexps` "Not between two complete sexps",
/// and `mark-sexp` "No sexp to select" for `Containing expression ends
/// prematurely` and the reason otherwise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanError {
    /// `Scan error: "Unbalanced parentheses", 13, 40`, or a user error such
    /// as `At top level`.
    pub message: String,
    /// For a scan error, its reason: `Unbalanced parentheses` or
    /// `Containing expression ends prematurely`.
    pub reason: Option<&'static str>,
    /// For a scan error, the obstacle: usually a bracket.
    pub obstacle: Range<usize>,
}

impl ScanError {
    fn user(message: &str, pos: usize) -> ScanError {
        ScanError {
            message: message.to_string(),
            reason: None,
            obstacle: pos..pos,
        }
    }
}

impl<'a> Structure<'a> {
    pub fn new(text: &'a Text, tree: Option<&'a Tree>, lang: Option<Lang>) -> Self {
        Structure {
            text,
            tree,
            lang,
            mhtml: None,
            layers: None,
            treesit: true,
            major_mode: false,
            floor: 0,
            sgml_punctuation: None,
        }
    }

    /// Go raw literals are strings to the parser but their backticks
    /// are punctuation to the editor's character scan.
    pub fn go_raw_literal(&self, pos: usize) -> Option<Range<usize>> {
        if self.lang != Some(Lang::Go) {
            return None;
        }
        let root = self.tree?.root_node();
        let at = root.descendant_for_byte_range(pos, pos)?;
        crate::up::chain(root, at)
            .find(|n| {
                n.kind() == "raw_string_literal" && n.start_byte() < pos && pos < n.end_byte()
            })
            .map(|n| n.byte_range())
    }

    /// Use the buffer's current syntax properties and trees.
    pub fn for_buffer(
        text: &'a Text,
        state: Option<&'a crate::SyntaxState>,
        lang: Option<Lang>,
    ) -> Self {
        let tree = state.and_then(|s| s.tree_for(text));
        let mut st = Self::new(text, tree, lang);
        st.major_mode = true;
        if let Some(s) = state.filter(|_| tree.is_some()) {
            st.mhtml = s.mhtml_trees_for(text);
            st.layers = Some(&s.layers);
            st.sgml_punctuation = s.sgml_punctuation;
        }
        st
    }

    /// Attach a page's embedded trees for structure queries inside code
    /// blocks, styles and markup.
    pub fn with_mhtml(self, mhtml: Option<&'a MhtmlTrees>) -> Self {
        Structure { mhtml, ..self }
    }

    /// The embedded tree at this position in a page.
    pub(super) fn sub_at(&self, pos: usize) -> Option<Structure<'a>> {
        let (lang, tree) = self.mhtml?.embedded_at(pos)?;
        Some(Structure {
            tree: Some(tree),
            lang: Some(lang),
            mhtml: None,
            ..*self
        })
    }

    /// The primitives as the syntax-table modes have them, scanning
    /// characters, which the tree-sitter modes' motion falls back to.
    pub fn character_scan(self) -> Self {
        Structure {
            treesit: false,
            ..self
        }
    }

    /// Whether `pos` is strictly inside a string or comment node. Code
    /// interpolated into a string (`${x}`, `{x}` in an f-string) is code.
    pub fn context_at(&self, pos: usize) -> Context {
        if self.hcl_recovery() {
            return self
                .hcl_literal(pos)
                .map_or(Context::Code, |(kind, _)| kind);
        }
        if let Some(delim) = self.line_comment_delimiter() {
            return self
                .line_literal(pos, delim)
                .map_or(Context::Code, |(kind, _)| kind);
        }
        if let Some(sub) = self.sub_at(pos) {
            return sub.context_at(pos);
        }
        if let Some((lang, tree)) = self.template_value(pos) {
            return Structure::new(self.text, Some(&tree), Some(lang)).context_at(pos);
        }
        match self.enclosing(pos) {
            Some((_, Enclosing::String)) => Context::String,
            Some((_, Enclosing::Comment)) => Context::Comment,
            _ => Context::Code,
        }
    }

    /// The string or comment that `pos` is in, as `context_at` finds it,
    /// and its extent.
    pub fn literal_at(&self, pos: usize) -> Option<(Context, Range<usize>)> {
        if self.hcl_recovery() {
            return self.hcl_literal(pos);
        }
        if let Some(delim) = self.line_comment_delimiter() {
            return self.line_literal(pos, delim);
        }
        if let Some(sub) = self.sub_at(pos) {
            return sub.literal_at(pos);
        }
        if let Some((lang, tree)) = self.template_value(pos) {
            return Structure::new(self.text, Some(&tree), Some(lang)).literal_at(pos);
        }
        match self.enclosing(pos)? {
            (n, Enclosing::String) => {
                let start = self.string_prefix_end(n).unwrap_or(n.start_byte());
                Some((Context::String, start..n.end_byte()))
            }
            (n, Enclosing::Comment) => Some((Context::Comment, n.byte_range())),
            _ => None,
        }
    }

    /// A block comment still open at `pos` whose opener the grammar
    /// lost during error recovery. A marker inside a parsed string,
    /// line comment or another complete block does not count.
    pub fn unfinished_block_comment(&self, pos: usize) -> Option<usize> {
        if !self.tree?.root_node().has_error() {
            return None;
        }
        let t = self.text;
        for (at, c) in t.chars_before(pos).take_while(|&(p, _)| p >= t.point_min()) {
            if c == '*' && at + 2 <= pos && t.starts_with_at(at, "*/") {
                if self.context_at(at) != Context::String {
                    break;
                }
            } else if c == '/'
                && at + 2 <= pos
                && t.starts_with_at(at, "/*")
                && self.context_at(at) == Context::Code
                && self.context_at(at + 1) != Context::String
                && self.comment_at(at).is_none()
            {
                return Some(at);
            }
        }
        None
    }

    /// The comment that the leaf at `pos` is or is in, as `treesit-node-at`
    /// finds the leaf: the one around `pos` or starting there, or the next
    /// one when only blanks lie between. So a comment after code counts
    /// from the blanks before it, and not from the code.
    pub fn comment_leaf_at(&self, pos: usize) -> Option<Range<usize>> {
        if let Some(sub) = self.sub_at(pos) {
            return sub.comment_leaf_at(pos);
        }
        if let Some((lang, tree)) = self.template_value(pos) {
            return Structure::new(self.text, Some(&tree), Some(lang)).comment_leaf_at(pos);
        }
        let (tree, kinds) = self.syntax()?;
        let root = tree.root_node();
        // The newline after a comment can belong to a YAML mapping or
        // a Go module directive, or a missing token in a Rust item.
        let leaf = if matches!(self.lang, Some(Lang::Yaml | Lang::GoMod | Lang::Rust)) {
            treesit::cursor_at(root, pos)
        } else {
            treesit::node_at(root, pos)
        };
        let n = crate::up::chain(root, leaf).find(|n| kinds.comment(*n))?;
        Some(n.byte_range())
    }

    /// The comment that starts at `pos`, or with `before` the one that
    /// ends there: what `forward-comment` passes from `pos`.
    pub fn comment_beside(&self, pos: usize, before: bool) -> Option<Range<usize>> {
        if matches!(self.lang, Some(Lang::Make | Lang::Starlark))
            || (self.lang == Some(Lang::Cmake) && self.major_mode)
        {
            let t = self.text;
            if before {
                if pos < t.point_max() && t.char_at(pos) != Some('\n') {
                    return None;
                }
                if let Ok(start) = self.hash_comment_on_line(pos) {
                    return start.map(|p| p..pos);
                }
                return self.line_comments(pos, "#").find(|r| r.end == pos);
            }
            if self.make_symbol_hash(pos) || t.char_at(pos) != Some('#') || pos == t.point_max() {
                return None;
            }
            return Some(pos..self.line_comment_end(pos, t.point_max()));
        }
        // In Go a line comment can start inside a raw literal and
        // run past the closing backquote. Transpose-sexps skips the
        // same text as the character scan in either direction.
        if self.lang == Some(Lang::Go) {
            let t = self.text;
            if !before && t.starts_with_at(pos, "//") && self.go_raw_literal(pos).is_some() {
                return Some(pos..t.line_limit(pos));
            }
            if before
                && t.char_at(pos) == Some('\n')
                && self.comment_at(t.prev_char_pos(pos)).is_none()
                && let Some(r) = self.line_comments(pos, "//").find(|r| r.end == pos)
                && self.go_raw_literal(r.start).is_some()
            {
                return Some(r);
            }
        }
        // YAML's character scan recognizes a hash at point even in
        // the middle of a scalar. Going back from the following line,
        // look for the first such starter on the comment's line.
        if self.lang == Some(Lang::Yaml) {
            let t = self.text;
            if before {
                if t.line_limit(pos) != pos {
                    return None;
                }
                let (start, _) = t
                    .chars_from(t.line_beginning(pos))
                    .take_while(|&(p, _)| p < pos)
                    .find(|&(_, c)| c == '#')?;
                return Some(start..pos);
            }
            return (t.char_at(pos) == Some('#') && pos < t.point_max())
                .then(|| pos..t.line_limit(pos));
        }
        let probe = if before {
            self.text.prev_char_pos(pos)
        } else {
            pos
        };
        if let Some(sub) = self.sub_at(probe) {
            return sub.comment_beside(pos, before);
        }
        let n = if before {
            let prev = self.text.prev_char_pos(pos);
            let n = self.comment_at(prev)?;
            if prev < pos && self.sgml_comment(n) && self.sgml_comment_close(prev) {
                return Some(n.start_byte()..pos);
            }
            (prev < pos && n.end_byte() == pos).then_some(n)?
        } else {
            self.comment_at(pos).filter(|n| n.start_byte() == pos)?
        };
        Some(n.byte_range())
    }

    /// Unfinished strings may be split across error nodes, with the
    /// opening quote left outside the tree's string node. Recover the
    /// quote using the mode's delimiters on the current line.
    pub fn open_quote_on_line(&self, pos: usize, quotes: &str) -> Option<usize> {
        self.open_quote_in(self.text.bol(pos)..pos, quotes)
    }

    // Markdown's syntax table pairs backquotes individually, even
    // across lines. The third tick of an opening fence quotes its body.
    fn markdown_backticks(&self, end: usize) -> impl Iterator<Item = usize> + '_ {
        let start = self.floor.max(self.text.point_min());
        self.text
            .chars_from(start)
            .take_while(move |&(p, _)| p < end)
            .filter_map(|(p, c)| (c == '`').then_some(p))
    }

    fn markdown_quote(&self, pos: usize) -> Option<usize> {
        self.markdown_backticks(pos)
            .fold(None, |open, p| open.is_none().then_some(p))
    }

    fn open_quote_in(&self, range: Range<usize>, quotes: &str) -> Option<usize> {
        let mut open = None;
        let mut escaped = false;
        for (p, c) in self
            .text
            .chars_from(range.start)
            .take_while(|&(p, _)| p < range.end)
        {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else {
                match open {
                    Some((q, _)) if c == q => open = None,
                    None if quotes.contains(c) => open = Some((c, p)),
                    _ => {}
                }
            }
        }
        open.map(|(_, p)| p)
    }

    /// A loop's do, including a split "done" token that the parser
    /// temporarily reads as a standalone command in the loop body.
    pub fn shell_loop_do(&self, end: usize) -> bool {
        if self.lang != Some(Lang::Bash)
            || end < self.text.point_min() + 2
            || !self.text.starts_with_at(end - 2, "do")
        {
            return false;
        }
        self.tree.is_some_and(|tree| {
            let root = tree.root_node();
            root.descendant_for_byte_range(end - 2, end)
                .is_some_and(|token| {
                    token.byte_range() == (end - 2..end)
                        && (token.kind() == "do"
                            || token.parent().is_some_and(|p| p.kind() == "command_name")
                                && crate::up::chain(root, token).any(|n| n.kind() == "do_group"))
                })
        })
    }

    /// The newline after a Ruby heredoc opener is a string delimiter.
    /// A trailing comment on that line therefore extends through the
    /// first line of the body, up to the next ordinary newline.
    pub fn ruby_heredoc_comment(&self, bol: usize) -> Option<usize> {
        let root = self
            .tree
            .filter(|_| self.lang == Some(Lang::Ruby))?
            .root_node();
        let t = self.text;
        let end = t.line_limit(bol);
        let mut opened = false;
        for (p, c) in t.chars_from(bol).take_while(|&(p, _)| p < end) {
            if c == '<'
                && p + 2 <= end
                && t.starts_with_at(p, "<<")
                && root
                    .descendant_for_byte_range(p, p + 2)
                    .is_some_and(|n| n.kind() == "heredoc_beginning")
            {
                opened = true;
            }
            if opened && c == '#' && self.comment_at(p).is_some() {
                return Some(p);
            }
        }
        None
    }

    /// When a comment consumed the opening delimiter, paragraph
    /// filling sees the remaining lines of this heredoc as code.
    pub fn ruby_heredoc_code(&self, pos: usize) -> bool {
        let Some(tree) = self.tree.filter(|_| self.lang == Some(Lang::Ruby)) else {
            return false;
        };
        let root = tree.root_node();
        let t = self.text;
        root.descendant_for_byte_range(pos.saturating_sub(1), pos)
            .and_then(|n| crate::up::chain(root, n).find(|p| p.kind() == "heredoc_body"))
            .is_some_and(|body| {
                let start = body.start_byte();
                start >= t.point_min()
                    && start < pos
                    && pos > t.line_limit(t.next_char_pos(start))
                    && self.ruby_heredoc_comment(t.line_beginning(start)).is_some()
            })
    }

    /// For paragraph filling Ruby and TypeScript count interpolations
    /// as string text. A Ruby heredoc closes at the newline after the
    /// terminator, so the terminator is also text.
    pub fn fill_quoted(&self, pos: usize) -> bool {
        let Some(tree) = self
            .tree
            .filter(|_| matches!(self.lang, Some(Lang::Ruby | Lang::TypeScript)))
        else {
            return false;
        };
        let root = tree.root_node();
        if let Some(leaf) = root.descendant_for_byte_range(pos.saturating_sub(1), pos)
            && crate::up::chain(root, leaf).any(|n| {
                matches!(
                    n.kind(),
                    "interpolation" | "heredoc_body" | "template_substitution"
                )
            })
        {
            return true;
        }
        // An unfinished string may leave a later line outside its
        // string node or just an interpolation opener in an ERROR.
        root.has_error() && self.unclosed_quote(self.text.point_min()..pos).is_some()
    }

    /// A bare variable after '<<' does not begin a shell literal even
    /// when the grammar has made a here-document of the following text.
    pub fn shell_variable_redirect(&self, pos: usize) -> bool {
        if self.lang != Some(Lang::Bash) {
            return false;
        }
        let Some(root) = self.tree.map(|tree| tree.root_node()) else {
            return false;
        };
        let start = self.text.line_beginning(pos);
        root.descendant_for_byte_range(start, start)
            .is_some_and(|leaf| {
                crate::up::chain(root, leaf)
                    .any(|n| syntax::heredoc_body(n) && !self.shell_heredoc_literal(n))
            })
    }

    /// Shell expansions in an unterminated string can leave the
    /// next lines outside any string node. A quoted expansion may
    /// carry across blank lines before the next edit closes it.
    pub fn shell_string_continuation(&self, pos: usize) -> bool {
        if self.lang != Some(Lang::Bash) || self.shell_variable_redirect(pos) {
            return false;
        }
        let Some(tree) = self.tree else {
            return false;
        };
        let start = self.text.line_beginning(pos);
        let root = tree.root_node();
        // A heredoc's syntax-table fence includes the expansions
        // inside it and the closing delimiter up to its newline.
        if let Some(leaf) = root.descendant_for_byte_range(start, start)
            && crate::up::chain(root, leaf).any(|n| {
                syntax::heredoc_body(n)
                    || matches!(n.kind(), "string" | "raw_string" | "ansi_c_string")
                        && n.start_byte() < start
                    || n.kind() == "heredoc_end"
                    || (n.kind() == "heredoc_redirect" && n.start_byte() < start)
            })
        {
            return true;
        }
        shell::damaged_heredoc(self.text, root, start)
            || root.has_error()
                && start > self.text.point_min()
                && self.unclosed_quote(self.text.point_min()..start).is_some()
    }

    /// A damaged string can span several error nodes. When
    /// the tree cannot pair the quotes, a character scan still treats
    /// everything through the next unescaped quote as string text.
    pub fn open_damaged_string(&self, range: Range<usize>) -> Option<usize> {
        // Even a valid go.work or Protobuf tree can hide a quote
        // inside a // token. The syntax table treats / as a symbol.
        if matches!(self.lang, Some(Lang::GoWork | Lang::Proto)) {
            return self.unclosed_quote(range);
        }
        if !matches!(
            self.lang,
            Some(
                Lang::Json
                    | Lang::Python
                    | Lang::Elixir
                    | Lang::Php
                    | Lang::Hcl
                    | Lang::Terraform
                    | Lang::Toml
            )
        ) || !self.tree?.root_node().has_error()
        {
            return None;
        }
        self.unclosed_quote(range)
    }

    fn unclosed_quote(&self, range: Range<usize>) -> Option<usize> {
        let single_quotes = matches!(
            self.lang,
            Some(
                Lang::Go
                    | Lang::Css
                    | Lang::Html
                    | Lang::Mhtml
                    | Lang::Python
                    | Lang::Toml
                    | Lang::Yaml
                    | Lang::Ruby
                    | Lang::JavaScript
                    | Lang::TypeScript
                    | Lang::Elixir
                    | Lang::Php
                    | Lang::Bash
            )
        );
        let quote = |c| match c {
            '"' => true,
            '\'' => single_quotes,
            '`' => matches!(self.lang, Some(Lang::JavaScript | Lang::TypeScript)),
            _ => false,
        };
        let mut open = None;
        let mut skip = range.start;
        for (p, c) in self
            .text
            .chars_from(skip)
            .take_while(|&(p, _)| p < range.end)
        {
            if p < skip {
                continue;
            }
            match c {
                '\\' if (open.is_some() && self.lang != Some(Lang::Html))
                    || matches!(self.lang, Some(Lang::Bash | Lang::GoWork | Lang::Proto)) =>
                {
                    skip = self.text.next_char_pos(p + 1)
                }
                // Elixir's syntax quotes pair inside a heredoc
                // delimiter. The body is outside that pair, even
                // when an edit left the parser without a string node.
                c if self.lang == Some(Lang::Elixir)
                    && open.is_none()
                    && quote(c)
                    && self.text.char_at(p + 1) == Some(c)
                    && self.text.char_at(p + 2) == Some(c)
                    && self.tree.is_some_and(|tree| {
                        tree.root_node()
                            .descendant_for_byte_range(p, p + 3)
                            .is_some_and(|n| matches!(n.kind(), "\"\"\"" | "'''"))
                    }) =>
                {
                    if range.end == p + 1 {
                        return Some(p);
                    }
                    skip = p + 3;
                }
                c if quote(c) => match open {
                    Some((q, _)) if q == c => open = None,
                    None => open = Some((c, p)),
                    _ => {}
                },
                '/' | '#'
                    if open.is_none() && !matches!(self.lang, Some(Lang::GoWork | Lang::Proto)) =>
                {
                    if let Some(comment) = self.comment_at(p) {
                        skip = comment.end_byte();
                    }
                }
                _ => {}
            }
        }
        open.map(|(_, pos)| pos)
    }

    /// `up-list` can escape a quoted value even after an edit broke
    /// the parse. In YAML the syntax table also recognizes quotes
    /// embedded in an otherwise unquoted scalar.
    fn syntax_quote(&self, pos: usize) -> Option<usize> {
        let (tree, kinds) = self.syntax()?;
        let root = tree.root_node();
        if matches!(self.lang, Some(Lang::Css | Lang::Html | Lang::Mhtml)) && !root.has_error() {
            return None;
        }
        let start = if root.has_error() || matches!(self.lang, Some(Lang::GoWork | Lang::Proto)) {
            self.text.point_min()
        } else {
            let node = root.descendant_for_byte_range(pos, pos)?;
            crate::up::chain(root, node)
                .find(|&n| {
                    kinds.string(n)
                        || (self.lang == Some(Lang::Yaml)
                            && matches!(n.kind(), "plain_scalar" | "block_scalar"))
                })?
                .start_byte()
        };
        let quote = self.unclosed_quote(start.max(self.floor)..pos)?;
        // An apostrophe or quote in HTML text need not start a
        // string. Only recover quotes in malformed markup here.
        if matches!(self.lang, Some(Lang::Html | Lang::Mhtml))
            && !crate::up::chain(root, treesit::node_at(root, quote)).any(|n| n.is_error())
        {
            return None;
        }
        Some(quote)
    }

    /// The extent of the first comment that starts in `from..to`.
    pub fn comment_between(&self, from: usize, to: usize) -> Option<Range<usize>> {
        if self.ruby_heredoc_code(from) || self.shell_variable_redirect(from) {
            return self
                .text
                .chars_from(from)
                .take_while(|&(p, _)| p < to)
                .find(|&(p, c)| c == '#' && !self.shell_symbol_hash(p))
                .filter(|&(p, _)| self.open_quote_on_line(p, "\"'`").is_none())
                .map(|(p, _)| p..self.text.line_limit(p));
        }
        // A damaged attribute can leave its trailing comment outside
        // any grammar node. Only refill the comment, not the code.
        if self.hcl_recovery()
            && let Some((Context::Comment, r)) = self.hcl_literal(to)
            && r.start >= from
        {
            return Some(r);
        }
        // Workspace comment commands use a textual // search, even
        // though movement through the same line sees ordinary symbols.
        if self.lang == Some(Lang::GoWork) {
            return self
                .text
                .chars_from(from)
                .take_while(|&(p, _)| p + 2 <= to)
                .find(|&(p, c)| c == '/' && self.text.char_at(p + 1) == Some('/'))
                .map(|(p, _)| p..self.text.line_limit(p));
        }
        if let Some(delim) = self.line_comment_delimiter() {
            return self.line_comments(to, delim).find(|r| r.start >= from);
        }
        if let Some(sub) = self.sub_at(from) {
            return sub.comment_between(from, to);
        }
        let mut p = from;
        while p < to {
            if let Some(n) = self.comment_at(p)
                && n.start_byte() >= from
            {
                return Some(n.byte_range());
            }
            p = self.text.next_char_pos(p);
        }
        None
    }

    /// Repeated `comment_between` lookups while filling a paragraph.
    /// With character syntax a quoted string can span lines, so find
    /// comment starts once instead of rescanning the prefix per line.
    pub fn comment_lookup(&self) -> impl Fn(usize, usize) -> Option<Range<usize>> + '_ {
        let index = std::cell::OnceCell::new();
        move |from, to| {
            let Some(delim) = self.line_comment_delimiter() else {
                return self.comment_between(from, to);
            };
            let comments = index.get_or_init(|| {
                self.line_comments(self.text.point_max(), delim)
                    .collect::<Vec<_>>()
            });
            let i = comments.partition_point(|r| r.start < from);
            comments.get(i).filter(|r| r.start < to).cloned()
        }
    }

    /// Whether the Python string starting at `pos` is a docstring, as
    /// python-mode's `python-info-docstring-p` has it: a string statement
    /// that starts a module, class or function, or follows an assignment
    /// or another such string.
    pub fn docstring(&self, pos: usize) -> bool {
        let Some(tree) = self.tree.filter(|_| self.lang == Some(Lang::Python)) else {
            return false;
        };
        let Some(mut n) = tree.root_node().descendant_for_byte_range(pos, pos) else {
            return false;
        };
        while n.kind() != "expression_statement" {
            match n.parent() {
                Some(p) if p.start_byte() == pos => n = p,
                _ => return false,
            }
        }
        if n.named_child_count() != 1 || n.named_child(0).is_none_or(|c| c.kind() != "string") {
            return false;
        }
        let mut prev = n.prev_named_sibling();
        let mut strings = 1;
        while let Some(p) = prev {
            if p.kind() == "comment" {
                prev = p.prev_named_sibling();
            } else if p.kind() == "expression_statement"
                && p.named_child(0).is_some_and(|c| c.kind() == "string")
                && strings < 2
            {
                strings += 1;
                prev = p.prev_named_sibling();
            } else {
                break;
            }
        }
        match prev {
            Some(p) => {
                p.kind() == "expression_statement"
                    && p.named_child(0).is_some_and(|c| c.kind() == "assignment")
            }
            None => n.parent().is_some_and(|b| {
                b.kind() == "module"
                    || b.parent().is_some_and(|d| {
                        matches!(d.kind(), "function_definition" | "class_definition")
                    })
            }),
        }
    }

    /// `forward-sexp`: move over `n` sexps (backward if `n` is negative).
    /// A sexp is a symbol, a string, or a bracketed list. Comments and
    /// punctuation are skipped. Between sexps at the buffer's edge, the
    /// result is that edge. Inside a string or comment, its text is scanned
    /// by characters and its delimiters act as brackets.
    pub fn forward_sexp(&self, pos: usize, n: i64) -> Result<usize, ScanError> {
        if n == 0 {
            return Ok(pos);
        }
        if let Some(r) = self.ts_forward(pos, n, true) {
            return r;
        }
        self.forward_sexp_default(pos, n)
    }

    /// `forward-sexp` as the syntax-table modes have it, which the
    /// tree-sitter modes fall back to.
    fn forward_sexp_default(&self, pos: usize, n: i64) -> Result<usize, ScanError> {
        self.scan_default(pos, n, true)
    }

    /// `forward-list` (`C-M-n`, and `C-M-p` with negative `n`): move over
    /// `n` bracketed lists, skipping everything else.
    pub fn forward_list(&self, pos: usize, n: i64) -> Result<usize, ScanError> {
        if n == 0 {
            return Ok(pos);
        }
        if let Some(r) = self.ts_forward(pos, n, false) {
            return r;
        }
        self.forward_list_default(pos, n)
    }

    fn forward_list_default(&self, pos: usize, n: i64) -> Result<usize, ScanError> {
        let dest = self.scan_default(pos, n, false)?;
        // A backward scan across a broken PHP block can meet an
        // unmatched quote, even after leaving a trailing comment.
        // Let tree motion pick the previous complete group instead.
        if n < 0
            && self.lang == Some(Lang::Php)
            && let Some(start) = self.open_damaged_string(dest..pos)
        {
            return Err(self.scan_error("Unbalanced parentheses", dest, start));
        }
        Ok(dest)
    }

    /// Where Emacs's `scan-sexps` goes from inside a string with nothing
    /// but blanks before its closing quote. It doesn't know that it
    /// starts in a string: it takes the quote for one that opens a
    /// string, and goes on to the next such quote, wherever that is.
    /// Going back, the same from after the opening quote, to before the
    /// quote before it. `None` when the string's delimiter isn't one
    /// quote character, or the buffer has no other such quote that way.
    fn past_quote(
        &self,
        p: usize,
        step: i64,
        inner: Range<usize>,
        outer: Range<usize>,
        rune: bool,
    ) -> Option<usize> {
        let t = self.text;
        let quote = |c: &char| "\"'`".contains(*c);
        if step > 0 {
            // A scan starting on the escaped apostrophe of a Go
            // rune does not see the backslash before point. The
            // two apostrophes form a complete quoted expression.
            if self.lang == Some(Lang::Go)
                && rune
                && t.starts_with_at(p, "''")
                && p + 2 == outer.end
            {
                return Some(outer.end);
            }
            let blank = t
                .chars_from(p)
                .take_while(|&(i, _)| i < inner.end)
                .all(|(_, c)| c.is_whitespace());
            let q = t.char_at(inner.end).filter(quote)?;
            if !blank || inner.end + q.len_utf8() != outer.end {
                return None;
            }
            let mut escaped = false;
            for (i, c) in t.chars_from(outer.end) {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    return Some(i + c.len_utf8());
                }
            }
            return None;
        }
        let blank = t
            .chars_before(p)
            .take_while(|&(i, _)| i >= inner.start)
            .all(|(_, c)| c.is_whitespace());
        let q = t.char_before(inner.start).filter(quote)?;
        if !blank || inner.start - q.len_utf8() != outer.start {
            return None;
        }
        t.chars_before(outer.start)
            .find(|&(i, c)| {
                c == q && t.chars_before(i).take_while(|&(_, c)| c == '\\').count() % 2 == 0
            })
            .map(|(i, _)| i)
    }

    /// Markup between PHP sections is a single text node. The PHP
    /// character scan still recognizes quotes and comments across
    /// tags, including a line commenting out the opening PHP tag.
    fn php_scan_text(&self, pos: usize, forward: bool) -> bool {
        let Some(tree) = self.tree else { return false };
        let t = self.text;
        let at = if forward { pos } else { t.prev_char_pos(pos) };
        let root = tree.root_node();
        if self.sub_at(at).is_some()
            || treesit::node_at(root, pos).kind() == "text"
            || (root.has_error() && matches!(t.char_at(at), Some('\'' | '"')))
        {
            return true;
        }
        if !forward
            && t.char_before(pos) == Some('\n')
            && let Some((p, _)) = t
                .chars_before(pos)
                .take_while(|&(p, _)| p >= self.floor)
                .find(|&(_, c)| !c.is_whitespace())
        {
            let bol = t.bol(p);
            return t.starts_with_at(bol, "//") && self.sub_at(bol).is_some();
        }
        false
    }

    /// Strictly inside a multi-character opener (`/|/ text`), scan
    /// forward inside the comment instead of skipping it as a unit.
    fn scan_opener(&self, pos: usize, region: Region<'a>) -> Region<'a> {
        // Forward scans starting inside a Go line comment can pair
        // a bracket with one on a later line. Backward scans starting
        // on the same line still stop at the comment opener.
        if self.lang == Some(Lang::Go)
            && pos > self.floor
            && self
                .comment_at(self.text.prev_char_pos(pos))
                .is_some_and(|n| self.line_comment(n))
        {
            return Region {
                lo: pos,
                hi: self.text.point_max(),
                kind: RegionKind::Plain(syntax::Table::code(self.lang)),
            };
        }
        if matches!(region.kind, RegionKind::Code { .. })
            && let Some(node) = self.own_comment_at(pos)
            && node.start_byte() < pos
            && !self.sgml_comment(node)
        {
            let inner = self.inside(node, true);
            if pos < inner.end {
                return Region {
                    lo: pos,
                    hi: inner.end,
                    kind: RegionKind::Inside {
                        node,
                        comment: true,
                    },
                };
            }
        }
        region
    }

    /// One-step-at-a-time scan for `forward_sexp_default` and
    /// `forward_list_default`. Comments are not walled: if a scan starting
    /// inside a comment reaches the comment's edge without completing the
    /// step, it steps out of the comment and finishes the step in code.
    /// A bracket in the comment that nothing there matches stops it, as
    /// one in code does: the scan doesn't know it started in a comment.
    fn scan_default(&self, pos: usize, n: i64, sexp: bool) -> Result<usize, ScanError> {
        let step = n.signum();
        let mut p = pos;
        for _ in 0..n.unsigned_abs() {
            let mut region = self.scan_region(p, step);
            // When python-ts-mode falls back to character motion
            // inside a string, pair the quotes encountered from point,
            // even across a broken string. The standalone syntax scan
            // still treats a whole string as one expression.
            if sexp
                && self.treesit
                && self.lang == Some(Lang::Python)
                && !matches!(region.kind, RegionKind::Inside { comment: true, .. })
            {
                region = Region {
                    lo: self.text.point_min().max(self.floor).min(p),
                    hi: self.text.point_max(),
                    kind: RegionKind::Plain(syntax::Table::code(self.lang)),
                };
            }
            // In unfinished code a scan from a comment can pair a
            // delimiter with one on a different line. In JavaScript
            // this applies to both sexp and list motion, either way.
            // Up-list still needs the original comment to leave it.
            if (self.lang == Some(Lang::JavaScript)
                || (sexp && step < 0 && matches!(self.lang, Some(Lang::Sql | Lang::CSharp))))
                && matches!(region.kind, RegionKind::Inside { comment: true, .. })
                && self.tree.is_some_and(|t| t.root_node().has_error())
            {
                region = Region {
                    lo: self.text.point_min().max(self.floor).min(p),
                    hi: self.text.point_max(),
                    kind: RegionKind::Plain(syntax::Table::code(self.lang)),
                };
            }
            if self.lang == Some(Lang::Bash)
                && step > 0
                && matches!(region.kind, RegionKind::Inside { comment: true, .. })
            {
                // A bracket found inside a comment may pair with one
                // in code after the newline.
                region = Region {
                    lo: p,
                    hi: self.text.point_max(),
                    kind: RegionKind::Plain(syntax::Table::code(self.lang)),
                };
            }
            // Bash places string fences on the newlines around the
            // whole heredoc, including the end marker. Inside them the
            // character scan can pass between expansions and text.
            let mut heredoc = false;
            if sexp
                && self.lang == Some(Lang::Bash)
                && let Some((lo, end)) = self.shell_fences(p, step)
            {
                let closed = end.is_some();
                let hi = end.unwrap_or(self.text.point_max());
                if step > 0 && (p == lo || (closed && p + 1 == hi)) && p >= self.floor {
                    if p != lo || !closed {
                        return Err(self.scan_error(
                            "Unbalanced parentheses",
                            p,
                            self.text.point_max(),
                        ));
                    }
                    p = hi;
                    continue;
                }
                if step < 0 && p == hi && closed {
                    p = lo;
                    continue;
                }
                heredoc = true;
                region = Region {
                    lo: (lo + 1).max(self.floor).min(p),
                    hi: if closed {
                        hi.saturating_sub(1).max(p)
                    } else {
                        self.text.point_max()
                    },
                    kind: RegionKind::Plain(syntax::Table::code(self.lang)),
                };
            }
            if sexp && self.lang == Some(Lang::Bash) {
                // After a bare redirect the parser can take the
                // next line's # for the delimiter. The apparent
                // heredoc body is ordinary shell syntax.
                if self.shell_variable_redirect(p) {
                    region = Region {
                        lo: self.floor.max(self.text.point_min()).min(p),
                        hi: self.text.point_max(),
                        kind: RegionKind::Plain(syntax::Table::code(self.lang)),
                    };
                }
                if step > 0
                    && self.text.char_at(p) == Some('#')
                    && !self.shell_symbol_hash(p)
                    && matches!(region.kind, RegionKind::Code { .. })
                    && self.tree.is_some_and(|tree| tree.root_node().has_error())
                {
                    p = self.text.next_char_pos(self.text.eol(p));
                    region = self.region_at(p);
                }
                if let RegionKind::Inside {
                    node,
                    comment: false,
                } = region.kind
                {
                    if node.kind() == "string_content"
                        && node.parent().is_some_and(|n| n.is_error())
                    {
                        region.hi = self.text.point_max();
                        if step < 0 {
                            region.lo = self.floor.max(self.text.point_min());
                            region.kind = RegionKind::Plain(syntax::Table::code(self.lang));
                        }
                    } else if node.kind() == "string" && step > 0 {
                        // Starting inside a string, the syntax scan
                        // can encounter a line comment before it
                        // reaches another complete sexp.
                        if let Some((at, '#')) = self
                            .text
                            .chars_from(p)
                            .take_while(|&(i, _)| i < region.hi)
                            .find(|&(_, c)| !c.is_whitespace())
                            && !self.shell_symbol_hash(at)
                            && self.text.eol(at) >= region.hi
                        {
                            return Err(self.scan_error("Unbalanced parentheses", p, region.hi));
                        }
                    }
                }
            }
            if self.lang == Some(Lang::Php)
                && matches!(region.kind, RegionKind::Code { .. })
                && self.php_scan_text(p, step > 0)
            {
                region.kind = RegionKind::Plain(syntax::Table::code(self.lang));
            }
            if step > 0 {
                region = self.scan_opener(p, region);
                if !sexp {
                    region = self.forward_list_region(p, region);
                }
            }
            // The Rust parser can recover the two slashes as separate
            // operators in an error. Scanning from a comment in broken
            // code can also pair a bracket with one on a following line.
            if step > 0
                && self.lang == Some(Lang::Rust)
                && self.tree.is_some_and(|t| t.root_node().has_error())
                && (matches!(region.kind, RegionKind::Inside { comment: true, .. })
                    || (matches!(region.kind, RegionKind::Code { .. })
                        && self.text.starts_with_at(p, "//")))
            {
                region = Region {
                    lo: p,
                    hi: self.text.point_max(),
                    kind: RegionKind::Plain(syntax::Table::code(self.lang)),
                };
            }
            // A forward scan inside a line comment still recognizes
            // another comment opener, as after continuing a comment
            // before the slashes already on the line.
            if step > 0
                && matches!(
                    self.lang,
                    Some(Lang::JavaScript | Lang::TypeScript | Lang::Tsx | Lang::Php)
                )
                && let RegionKind::Inside {
                    node,
                    comment: true,
                } = region.kind
                && self.line_comment(node)
                && let Some((q, '/')) = self
                    .text
                    .chars_from(p)
                    .find(|&(_, c)| !matches!(c, ' ' | '\t'))
                && q + 1 < node.end_byte()
                && self.text.byte_at(q + 1) == Some(b'/')
            {
                p = self.text.next_char_pos(node.end_byte());
                region = self.region_at(p);
            }
            if sexp {
                let string = match region.kind {
                    RegionKind::Inside {
                        node,
                        comment: false,
                    } => Some((
                        region.lo..region.hi,
                        node.byte_range(),
                        node.kind() == "rune_literal",
                    )),
                    RegionKind::Code { .. } if self.lang == Some(Lang::Html) => self
                        .broken_sgml_string(p)
                        .map(|r| (r.start + 1..r.end - 1, r, false)),
                    _ => None,
                };
                if let Some((inner, outer, rune)) = string
                    && let Some(q) = self.past_quote(p, step, inner, outer, rune)
                {
                    p = q;
                    continue;
                }
            }
            match Scanner::new(self, region).scan(p, step, 0, sexp) {
                Ok(Some(q)) => {
                    p = if sexp && step < 0 {
                        self.backward_prefix(&region, q)
                    } else {
                        q
                    };
                }
                Ok(None) if heredoc && step < 0 => {
                    return Err(self.scan_error("Unbalanced parentheses", p, region.lo));
                }
                Ok(None) => {
                    p = if step > 0 { region.hi } else { region.lo };
                    break;
                }
                Err(e)
                    if matches!(region.kind, RegionKind::Inside { comment: true, .. })
                        && e.reason == Some("Containing expression ends prematurely")
                        && Scanner::new(self, region).at_wall(&e, step > 0) =>
                {
                    let RegionKind::Inside { node, .. } = region.kind else {
                        unreachable!()
                    };
                    let out = if step > 0 {
                        let q = node.end_byte();
                        if self.text.char_at(q) == Some('\n') {
                            q + 1
                        } else {
                            q
                        }
                    } else {
                        node.start_byte()
                    };
                    let Some((tree, _)) = self.syntax() else {
                        return Err(e);
                    };
                    let code = Region {
                        lo: 0,
                        hi: self.text.len(),
                        kind: RegionKind::Code {
                            node: tree.root_node(),
                            walled: false,
                        },
                    };
                    match Scanner::new(self, code).scan(out, step, 0, sexp)? {
                        Some(q) => {
                            p = if sexp && step < 0 {
                                self.backward_prefix(&code, q)
                            } else {
                                q
                            };
                        }
                        None => {
                            p = if step > 0 { code.hi } else { code.lo };
                            break;
                        }
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Ok(p)
    }

    /// `up-list` as the commands call it: out of `n` enclosing lists,
    /// forward past the closing bracket, or backward (negative `n`) to the
    /// opening one, which is `backward-up-list` (`C-M-u`). An enclosing
    /// string counts as a level and is left by its quote; inside a comment,
    /// the brackets in it count first. Fails with "At top level".
    pub fn up_list(&self, pos: usize, n: i64) -> Result<usize, ScanError> {
        if let Some(r) = self.ts_up_list(pos, n) {
            return r;
        }
        self.up_list_default(pos, n)
    }

    /// A single backward list scan. The indentation matchers in Go
    /// module and workspace buffers report the raw scan error.
    pub(crate) fn enclosing_list(&self, pos: usize) -> Result<Option<usize>, ScanError> {
        Scanner::new(self, self.region_at(pos)).scan(pos, -1, 1, false)
    }

    // A list starting inside // can close on a later line. Scan from
    // point, where a second // will start a new comment.
    fn forward_list_region(&self, pos: usize, region: Region<'a>) -> Region<'a> {
        if matches!(self.lang, Some(Lang::Java | Lang::TypeScript))
            && let RegionKind::Inside {
                node,
                comment: true,
            } = region.kind
            && self.line_comment(node)
        {
            return Region {
                lo: pos,
                hi: self.text.point_max(),
                kind: RegionKind::Plain(syntax::Table::code(self.lang)),
            };
        }
        region
    }

    /// When editing a tag, a scan can pair quotes across attributes,
    /// even if one of the quotes is in an error node. Keep this scan
    /// inside the tag. At a boundary the adjoining text is significant.
    fn html_tag_region(&self, pos: usize, in_value: bool) -> Option<Region<'a>> {
        if self.lang != Some(Lang::Html) || pos <= self.floor {
            return None;
        }
        let root = self.tree?.root_node();
        if !root.has_error() && !in_value {
            return None;
        }
        let tag = crate::up::chain(root, treesit::node_at(root, pos - 1)).find(|n| {
            if matches!(n.kind(), "start_tag" | "self_closing_tag") {
                return true;
            }
            // Without a closing angle the parser can leave the tag
            // under an error node. Require an attribute to pair with,
            // and keep the normal syntax of any comments inside it.
            n.is_error()
                && n.child(0).is_some_and(|c| c.kind() == "<")
                && n.child(1).is_some_and(|c| c.kind() == "tag_name")
                && n.child(2).is_some_and(|c| c.kind() == "attribute")
                && self.text.char_before(n.end_byte()) != Some('>')
                && !n.children(&mut n.walk()).any(|c| c.kind() == "comment")
        })?;
        (tag.start_byte() < pos && pos <= tag.end_byte() && (in_value || tag.has_error())).then(
            || Region {
                lo: tag.start_byte().max(self.floor),
                hi: tag.end_byte().min(self.text.point_max()),
                kind: RegionKind::Plain(syntax::Table::code(self.lang)),
            },
        )
    }

    /// HCL pairs quotes from the scan origin even inside a comment
    /// or across error nodes. Up-list instead leaves the enclosing
    /// literal, so it still needs the original syntax region.
    fn scan_region(&self, pos: usize, step: i64) -> Region<'a> {
        let region = self.region_at(pos);
        if let Some(tag) = self.html_tag_region(
            pos,
            matches!(region.kind, RegionKind::Inside { comment: false, .. }),
        ) && (step < 0 || pos < tag.hi)
        {
            return tag;
        }
        if matches!(self.lang, Some(Lang::Hcl | Lang::Terraform))
            && (self.tree.is_some_and(|t| t.root_node().has_error())
                || matches!(region.kind, RegionKind::Inside { .. }))
        {
            return Region {
                lo: self.text.point_min().max(self.floor).min(pos),
                hi: self.text.point_max(),
                kind: RegionKind::Plain(syntax::Table::code(self.lang)),
            };
        }
        region
    }

    fn up_list_default(&self, pos: usize, n: i64) -> Result<usize, ScanError> {
        let inc = n.signum();
        let mut left = n;
        let mut p = pos;
        while left != 0 {
            let mut region = self.region_at(p);
            // In these modes up-list first looks for a surrounding pair
            // inside the string. Otherwise escape the string itself,
            // without pairing its delimiter with an adjacent string's.
            let quote = match self.lang {
                Some(Lang::Html) => self.html_tag_region(p, false).and_then(|tag| {
                    region = tag;
                    self.unclosed_quote(tag.lo..p)
                }),
                Some(Lang::Go) => self
                    .go_raw_literal(p)
                    .and_then(|r| self.unclosed_quote(r.start.max(self.floor)..p)),
                Some(Lang::Json | Lang::Proto) => self.syntax_quote(p),
                Some(Lang::Markdown) => self.markdown_quote(p),
                Some(Lang::Starlark) => self
                    .line_literal(p, "#")
                    .and_then(|(kind, r)| (kind == Context::String).then_some(r.start)),
                _ => None,
            };
            if let Some(start) = quote {
                region.lo = start + 1;
                if inc > 0
                    && let Ok(end) = self.forward_sexp_default(start, 1)
                {
                    region.hi = end - 1;
                }
            }
            if self.lang == Some(Lang::Bash)
                && inc < 0
                && let Some(tree) = self.tree
                && self.shell_heredoc(p, inc).is_none()
                && let Some(lo) = shell::damaged_heredoc_start(self.text, tree.root_node(), p)
            {
                p = lo;
                left -= inc;
                continue;
            }
            if self.lang == Some(Lang::Bash)
                && let Some(body) = self.shell_heredoc(p, inc)
                && self.out_of_string(body, -1) < p
                && !self.shell_heredoc_closed(body)
            {
                // An unfinished heredoc has only a left fence. A
                // forward character scan can still find a closer.
                if inc < 0 {
                    p = self.out_of_string(body, -1);
                } else {
                    let plain = Region {
                        lo: p,
                        hi: self.text.point_max(),
                        kind: RegionKind::Plain(syntax::Table::code(self.lang)),
                    };
                    p = Scanner::new(self, plain)
                        .scan(p, inc, 1, false)?
                        .ok_or_else(|| ScanError::user("At top level", p))?;
                }
                left -= inc;
                continue;
            }
            let mut scan = region;
            if inc > 0
                && matches!(region.kind, RegionKind::Code { .. })
                && matches!(self.lang, Some(Lang::Java | Lang::TypeScript))
            {
                scan = self.forward_list_region(p, self.scan_opener(p, region));
            }
            // In broken HCL the parser may have split a balanced
            // expression. Within a string stop at its opening quote.
            if self.hcl_recovery()
                && !matches!(region.kind, RegionKind::Inside { comment: true, .. })
            {
                scan = self.scan_region(p, inc);
                if inc < 0
                    && let Some((Context::String, text)) = self.hcl_literal(p)
                {
                    scan.lo = scan.lo.max(text.start + 1);
                }
            }
            if let Ok(Some(q)) = Scanner::new(self, scan).scan(p, inc, 1, false) {
                p = q;
                left -= inc;
                continue;
            }
            if inc < 0
                && self.hcl_recovery()
                && let Some((Context::String, text)) = self.hcl_literal(p)
            {
                p = text.start;
                left -= inc;
                continue;
            }
            // A damaged C# string can span separate error nodes.
            // Retry across that boundary to reach the outer brace.
            if inc < 0
                && self.lang == Some(Lang::CSharp)
                && matches!(region.kind, RegionKind::Code { walled: false, .. })
                && self.tree.is_some_and(|t| t.root_node().has_error())
                && let Ok(Some(q)) = Scanner::new(
                    self,
                    Region {
                        kind: RegionKind::Plain(syntax::Table::code(self.lang)),
                        ..region
                    },
                )
                .scan(p, inc, 1, false)
            {
                p = q;
                left -= inc;
                continue;
            }
            if let Some(delim) = self.line_comment_delimiter()
                && let Some((kind, r)) = self.line_literal(p, delim)
            {
                if kind == Context::Comment {
                    p = if inc < 0 {
                        r.start
                    } else {
                        self.text.next_char_pos(r.end).min(region.hi)
                    };
                    if p == region.hi {
                        return Err(ScanError::user("At top level", p));
                    }
                } else {
                    if inc > 0
                        && matches!(self.lang, Some(Lang::Make | Lang::Starlark))
                        && r.end == region.hi
                    {
                        // An unclosed string reaches the buffer end.
                        // Escaping it forwards first visits the opener.
                        self.forward_sexp_default(r.start, 1)
                            .map_err(|e| ScanError::user(&e.message, r.start))?;
                    }
                    if inc > 0 && p == r.end {
                        return Err(ScanError::user("At top level", p));
                    }
                    p = if inc < 0 { r.start } else { r.end };
                    left -= inc;
                }
                continue;
            }
            let escape = match self.lang {
                Some(Lang::Html) => quote.or_else(|| self.syntax_quote(p)).or_else(|| {
                    self.broken_sgml_string(p)
                        .filter(|s| self.text.char_at(s.start) == Some('<'))
                        .map(|s| s.start)
                }),
                Some(Lang::Go | Lang::Json | Lang::Proto | Lang::Markdown) => quote,
                Some(Lang::Yaml | Lang::Toml | Lang::GoWork | Lang::Mhtml | Lang::Css) => {
                    self.syntax_quote(p)
                }
                _ => None,
            };
            if let Some(start) = escape {
                p = if inc < 0 {
                    start
                } else {
                    self.forward_sexp_default(start, 1).map_err(|e| {
                        if self.lang == Some(Lang::Proto) {
                            // Escaping an unfinished value leaves point
                            // at its opening quote and reports the scan.
                            ScanError::user(&e.message, start)
                        } else {
                            ScanError::user("At top level", p)
                        }
                    })?
                };
                left -= inc;
                continue;
            }
            let ends = |n: Node| {
                if inc < 0 {
                    n.start_byte()
                } else {
                    n.end_byte()
                }
            };
            match region.kind {
                RegionKind::Inside {
                    node,
                    comment: false,
                } => {
                    p = self.out_of_string(node, inc);
                    left -= inc;
                }
                // Out of the comment (forward, past the end of its line),
                // then try again.
                RegionKind::Inside {
                    node,
                    comment: true,
                } => {
                    let q = ends(node);
                    p = if inc > 0 && self.text.char_at(q) == Some('\n') {
                        q + 1
                    } else {
                        q
                    };
                    if matches!(self.region_at(p).kind, RegionKind::Inside { node: n, .. } if n == node)
                    {
                        return Err(ScanError::user("At top level", p));
                    }
                }
                RegionKind::Code {
                    node, walled: true, ..
                } => {
                    // Out of an interpolation: out of its string.
                    let Some((_, kinds)) = self.syntax() else {
                        return Err(ScanError::user("At top level", p));
                    };
                    let mut s = node;
                    while !kinds.string(s) {
                        match s.parent() {
                            Some(parent) => s = parent,
                            None => return Err(ScanError::user("At top level", p)),
                        }
                    }
                    p = self.out_of_string(s, inc);
                    left -= inc;
                }
                // On the line that ends a shell heredoc, which is in
                // the heredoc's string to sh-mode's syntax.
                _ => match self.heredoc_ended_at(p) {
                    Some(body) => {
                        p = self.out_of_string(body, inc);
                        left -= inc;
                    }
                    None => return Err(ScanError::user("At top level", p)),
                },
            }
        }
        Ok(p)
    }

    fn shell_fences(&self, pos: usize, step: i64) -> Option<(usize, Option<usize>)> {
        if let Some(body) = self.shell_heredoc(pos, step) {
            return Some((
                self.out_of_string(body, -1),
                self.shell_heredoc_closed(body)
                    .then(|| self.out_of_string(body, 1)),
            ));
        }
        // A bare redirect can lack both a body and an end token.
        // Only scans crossing a newline can reach the missing fence.
        let at = if step > 0 && self.text.char_at(pos) == Some('\n') {
            pos + 1
        } else if step < 0 && self.text.char_before(pos) == Some('\n') {
            pos
        } else {
            return None;
        };
        shell::damaged_heredoc_fences(self.text, self.tree?.root_node(), at, true)
    }

    fn shell_heredoc(&self, pos: usize, step: i64) -> Option<Node<'a>> {
        let root = self.tree?.root_node();
        // The newline before a body and the one after its end
        // token act as quotes. A missing terminator can leave the
        // last newline outside both of the parser's nodes.
        let at = if step < 0 && self.text.char_before(pos) == Some('\n') {
            pos - 1
        } else {
            pos
        };
        let body_at = |p| {
            let leaf = root.descendant_for_byte_range(p, p)?;
            crate::up::chain(root, leaf).find_map(|n| match n.kind() {
                "heredoc_body" => Some(n),
                "heredoc_end" => n.prev_sibling().filter(|b| syntax::heredoc_body(*b)),
                _ => None,
            })
        };
        let body = body_at(at)
            .or_else(|| self.heredoc_ended_at(at))
            .or_else(|| {
                if self.text.char_at(at) == Some('\n') {
                    body_at(self.text.prev_char_pos(at))
                        .or_else(|| (step > 0).then(|| body_at(at + 1)).flatten())
                } else if at == self.text.len() {
                    body_at(self.text.prev_char_pos(at))
                } else {
                    None
                }
            })?;
        self.shell_heredoc_literal(body).then_some(body)
    }

    // Shell syntax accepts a quoted delimiter but not an unquoted
    // variable reference as the start of the delimiter.
    fn shell_heredoc_literal(&self, body: Node) -> bool {
        !body.prev_sibling().is_some_and(|start| {
            start.kind() == "heredoc_start"
                && (self.text.char_at(start.start_byte()) == Some('$')
                    || start.prev_sibling().is_some_and(|redirect| {
                        self.text.bol(start.start_byte()) != self.text.bol(redirect.start_byte())
                    }))
        })
    }

    fn shell_heredoc_closed(&self, body: Node) -> bool {
        body.next_sibling().is_some_and(|end| {
            end.kind() == "heredoc_end"
                && end.start_byte() < end.end_byte()
                && self.text.char_at(end.end_byte()) == Some('\n')
        })
    }

    /// The line containing the shell heredoc terminator belongs to
    /// the string, even if a new edit has left text after the marker.
    fn heredoc_ended_at(&self, pos: usize) -> Option<Node<'a>> {
        if self.lang != Some(Lang::Bash) {
            return None;
        }
        let root = self.tree?.root_node();
        let bol = self.text.bol(pos);
        let end = treesit::node_at(root, bol);
        if end.kind() != "heredoc_end" || end.start_byte() < bol || pos < end.start_byte() {
            return None;
        }
        end.prev_sibling()
            .filter(|b| syntax::heredoc_body(*b) && self.shell_heredoc_literal(*b))
    }

    /// Where `up_list` leaves string `s`, going backward (negative `inc`)
    /// or forward: at its opening quote (after a Rust string's `r`) or past
    /// its closing one. A
    /// heredoc's body, which has no quotes, is left backward at the newline
    /// before its first line (a `<<-` body starts after its tabs), where
    /// Emacs puts the string's fence, and forward past the newline after
    /// its end marker.
    fn out_of_string(&self, s: Node, inc: i64) -> usize {
        if !syntax::heredoc_body(s) {
            return if inc < 0 {
                self.string_prefix_end(s).unwrap_or(s.start_byte())
            } else {
                s.end_byte()
            };
        }
        if inc < 0 {
            return self.text.bol(s.start_byte()).saturating_sub(1);
        }
        let end = s
            .next_sibling()
            .filter(|n| n.kind() == "heredoc_end")
            .map_or(s.end_byte(), |n| n.end_byte());
        end + usize::from(self.text.char_at(end) == Some('\n'))
    }

    /// `down-list` (`C-M-d`): into `n` lists, forward past the next opening
    /// bracket, or backward (negative `n`) before the previous closing one.
    pub fn down_list(&self, pos: usize, n: i64) -> Result<usize, ScanError> {
        if let Some(r) = self.ts_down_list(pos, n) {
            return r;
        }
        // Protobuf's parser accepts single-quoted string literals.
        // List motion recognizes only the syntax table's double quotes.
        if (self.lang != Some(Lang::Proto) && self.context_at(pos) != Context::Code)
            || (self.lang == Some(Lang::Markdown) && self.markdown_quote(pos).is_some())
            || (matches!(self.lang, Some(Lang::GoWork | Lang::Proto))
                && self.syntax_quote(pos).is_some())
        {
            return Err(ScanError::user(
                "This command doesn\u{2019}t work in strings or comments",
                pos,
            ));
        }
        let inc = n.signum();
        let mut left = n;
        let mut p = pos;
        while left != 0 {
            let region = self.scan_region(p, inc);
            p = match Scanner::new(self, region).scan(p, inc, -1, false)? {
                Some(q) => q,
                None if inc > 0 => region.hi,
                None => region.lo,
            };
            left -= inc;
        }
        Ok(p)
    }

    /// One step of `scan-lists` into a list, which the tree-sitter modes'
    /// `down-list` starts from: `None` if there's none to enter.
    fn down_list_default(&self, pos: usize, inc: i64) -> Option<usize> {
        let mut region = if self.lang == Some(Lang::Html) {
            self.scan_region(pos, inc)
        } else {
            self.region_at(pos)
        };
        if inc > 0
            && matches!(
                self.lang,
                Some(Lang::Rust | Lang::Java | Lang::JavaScript | Lang::TypeScript | Lang::Go)
            )
        {
            region = self.scan_opener(pos, region);
        }
        // An incomplete Ruby interpolation can leave the quote, the
        // hash and the brace as separate error tokens.
        if inc > 0
            && self.lang == Some(Lang::Ruby)
            && self.tree.is_some_and(|t| t.root_node().has_error())
            && matches!(region.kind, RegionKind::Code { .. })
        {
            region.kind = RegionKind::Plain(syntax::Table::code(self.lang));
        }
        if let Ok(Some(q)) = Scanner::new(self, region).scan(pos, inc, -1, false) {
            return Some(q);
        }
        if let RegionKind::Inside {
            node,
            comment: true,
        } = region.kind
        {
            let out = if inc > 0 {
                let q = node.end_byte();
                if self.text.char_at(q) == Some('\n') {
                    q + 1
                } else {
                    q
                }
            } else {
                node.start_byte()
            };
            let (tree, _) = self.syntax()?;
            let code = Region {
                lo: 0,
                hi: self.text.len(),
                kind: RegionKind::Code {
                    node: tree.root_node(),
                    walled: false,
                },
            };
            return Scanner::new(self, code)
                .scan(out, inc, -1, false)
                .ok()
                .flatten();
        }
        None
    }

    /// Back over expression prefixes before `p` (Emacs's
    /// `backward-prefix-chars`).
    fn backward_prefix(&self, region: &Region<'a>, mut p: usize) -> usize {
        for it in Items::new(self, region, p, false) {
            if it.class != Class::Prefix || it.quoted {
                break;
            }
            p = it.start;
        }
        p
    }

    /// For `M-x noel-inspect-syntax`: the path of named nodes from the
    /// root to the node at `pos`, with field names, ending with the node at
    /// `pos` (which may be an anonymous token) and its range in Emacs's
    /// 1-based character positions:
    /// `source_file > function_declaration > body: block > "{" [90, 91)`.
    pub fn node_path(&self, pos: usize) -> String {
        if let Some(sub) = self.sub_at(pos) {
            return sub.node_path(pos);
        }
        let Some(tree) = self.tree else {
            return "No syntax tree".to_string();
        };
        let root = tree.root_node();
        let (lo, hi) = if pos < self.text.len() {
            (pos, self.text.next_char_pos(pos))
        } else {
            (self.text.prev_char_pos(pos), pos)
        };
        let target = root.descendant_for_byte_range(lo, hi).unwrap_or(root);
        let mut parts = Vec::new();
        let mut cursor = root.walk();
        loop {
            let n = cursor.node();
            let is_target = n.id() == target.id();
            if n.is_named() || is_target {
                let name = if n.is_missing() {
                    format!("MISSING {:?}", n.kind())
                } else if n.is_named() {
                    n.kind().to_string()
                } else {
                    format!("{:?}", n.kind())
                };
                parts.push(match cursor.field_name() {
                    Some(f) => format!("{f}: {name}"),
                    None => name,
                });
            }
            if is_target {
                break;
            }
            // Down to the child that contains the target.
            if !cursor.goto_first_child() {
                break;
            }
            while !(cursor.node().start_byte() <= target.start_byte()
                && target.end_byte() <= cursor.node().end_byte()
                && (cursor.node().id() == target.id() || cursor.node().child_count() > 0))
            {
                if !cursor.goto_next_sibling() {
                    break;
                }
            }
        }
        let at = |p: usize| self.text.char_index(p) + 1;
        format!(
            "{} [{}, {})",
            parts.join(" > "),
            at(target.start_byte()),
            at(target.end_byte())
        )
    }
}
