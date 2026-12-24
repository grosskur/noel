//! What each character is to the sexp scanner.
//!
//! With a syntax tree, brackets, strings and comments come from the tree:
//! a string node is one sexp, a comment is whitespace, and a bracket
//! counts only where the tree has it as a token of its own (so a `(` in a
//! string, a comment or a character literal is not a bracket). The other
//! characters are classified one by one: letters, digits and the
//! language's symbol characters make up symbols, and the rest is
//! punctuation, which the scanner skips. Without a tree, every character
//! is classified by a table that matches Emacs's `text-mode`.

use std::ops::Range;
use std::sync::LazyLock;

use noel_text::regex::SyntaxTable;
use tree_sitter::Node;

use super::kinds::Kinds;
use super::{Context, Structure};
use crate::Lang;

fn jsx_tag(n: Node) -> bool {
    matches!(
        n.kind(),
        "jsx_opening_element" | "jsx_closing_element" | "jsx_self_closing_element"
    ) && n
        .child(n.child_count().saturating_sub(1))
        .is_some_and(|end| matches!(end.kind(), ">" | "/>") && !end.is_missing())
}

/// Generic arguments and parameters have paired character syntax.
/// Qualified paths and lifetime binders are groups in the tree only.
pub(super) fn rust_generics(n: Node) -> bool {
    matches!(n.kind(), "type_arguments" | "type_parameters")
}

impl Structure<'_> {
    /// A stray angle bracket in malformed HEEx is punctuation
    /// when skipping to the next expression for transposition.
    pub fn stray_template_angle(&self, pos: usize) -> bool {
        self.lang == Some(Lang::Heex)
            && self.tree.is_some_and(|tree| {
                let leaf = super::treesit::node_at(tree.root_node(), pos);
                leaf.kind() == ">"
                    && leaf.parent().is_some_and(|p| p.is_error())
                    && leaf.prev_sibling().is_some_and(|prev| {
                        prev.is_named() && self.text.char_before(prev.end_byte()) == Some('>')
                    })
            })
    }

    /// A tag or template argument delimiter stops the punctuation
    /// skip in transpose-sexps. A comparison or an arrow doesn't.
    pub fn angle_delimiter(&self, pos: usize) -> bool {
        matches!(self.lang, Some(Lang::Tsx | Lang::Cpp | Lang::Rust))
            && self.tree.is_some_and(|tree| {
                let leaf = super::treesit::node_at(tree.root_node(), pos);
                !leaf.is_named()
                    && leaf.parent().is_some_and(|parent| match self.lang {
                        Some(Lang::Cpp) => parent.kind() == "template_argument_list",
                        Some(Lang::Rust) => rust_generics(parent),
                        _ => jsx_tag(parent),
                    })
            })
    }
}

/// What a character is to the scanner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Class {
    /// Whitespace, punctuation, a comment: skipped.
    Space,
    /// Part of a symbol.
    Word,
    /// An expression prefix, like `'` in text mode or `$` in shell: skipped
    /// before a sexp, part of a symbol inside one, and kept by backward
    /// motion (Emacs's `backward-prefix-chars`).
    Prefix,
    Open,
    Close,
    /// `\`: the character after it is part of a symbol.
    Escape,
    /// A whole string.
    Atom,
    /// The string opened by a character scan has no matching quote.
    Unclosed,
}

/// How characters outside the tree's tokens are classified.
#[derive(Clone, Copy, Debug)]
pub(super) enum Table {
    /// Emacs's `text-mode-syntax-table`.
    Text,
    /// A language's code: letters, digits and its symbol characters make
    /// up symbols, `\` escapes when `escapes` is set.
    Code {
        symbols: &'static str,
        prefixes: &'static str,
        parens: bool,
        escapes: bool,
    },
}

impl Table {
    pub(super) fn code(lang: Option<Lang>) -> Table {
        Table::Code {
            symbols: lang.map_or("_", |l| l.info().symbol_chars),
            // sh-mode gives `$` expression-prefix syntax, so `$x` and
            // `$(cmd)` are one sexp, and java-ts-mode `@`, so an
            // annotation is; Kotlin uses `@` for annotations and labels
            // (`@Deprecated`, `return@loop`, `loop@`); cmake-ts-mode `$`
            // too, for `${var}`.
            prefixes: match lang {
                Some(Lang::Ruby) => "$:@",
                Some(Lang::Elixir) => ":@",
                Some(Lang::Bash | Lang::Cmake) => "$",
                Some(Lang::Java | Lang::Kotlin | Lang::Scala | Lang::Dart | Lang::Prisma) => "@",
                Some(Lang::Graphql) => "@$",
                Some(Lang::Scss) => "$%",
                Some(Lang::Typst) => "#@",
                Some(Lang::Ocaml | Lang::OcamlInterface) => "~?'",
                Some(Lang::Clojure) => "'`~@#^",
                Some(Lang::Erlang) => "?#",
                Some(Lang::Gleam | Lang::Wgsl) => "@",
                Some(Lang::Fish) => "$",
                Some(Lang::Nu) => "$@",
                Some(Lang::Odin | Lang::Cue) => "@#",
                _ => "",
            },
            // yaml-mode has parentheses as punctuation.
            parens: lang != Some(Lang::Yaml),
            // SGML and SQL treat `\` as punctuation.
            escapes: !lang.is_some_and(Lang::is_markup) && lang != Some(Lang::Sql),
        }
    }

    pub(super) fn class(self, c: char) -> Class {
        static TEXT: LazyLock<SyntaxTable> = LazyLock::new(SyntaxTable::text_mode);
        let parens = !matches!(self, Table::Code { parens: false, .. });
        match c {
            '(' | ')' if !parens => return Class::Space,
            '(' | '[' | '{' => return Class::Open,
            ')' | ']' | '}' => return Class::Close,
            _ => {}
        }
        // Language overrides describe the ASCII characters. Non-ASCII
        // words, combining marks and symbols have the same syntax as
        // in the editor's word and symbol motions.
        match self {
            Table::Text if c == '\'' => Class::Prefix,
            Table::Code {
                symbols,
                prefixes,
                escapes,
                ..
            } if c.is_ascii() => {
                if c.is_ascii_alphanumeric() || symbols.contains(c) {
                    Class::Word
                } else if escapes && c == '\\' {
                    Class::Escape
                } else if prefixes.contains(c) {
                    Class::Prefix
                } else {
                    Class::Space
                }
            }
            _ if TEXT.is_symbol_or_word_char(c) => Class::Word,
            _ => Class::Space,
        }
    }

    fn escapes(self) -> bool {
        matches!(self, Table::Code { escapes: true, .. })
    }
}

/// The opening bracket that a closing one matches.
pub(super) fn opener_of(c: char) -> Option<char> {
    match c {
        ')' => Some('('),
        ']' => Some('['),
        '}' => Some('{'),
        '>' => Some('<'),
        _ => None,
    }
}

/// Where a scan happens.
#[derive(Clone, Copy, Debug)]
pub(super) struct Region<'t> {
    pub lo: usize,
    pub hi: usize,
    pub kind: RegionKind<'t>,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum RegionKind<'t> {
    /// Scan by character syntax alone, even across node boundaries.
    Plain(Table),
    /// Code: the whole buffer, or the inside of an interpolation in a
    /// string (`node`, whose edges are walls).
    Code { node: Node<'t>, walled: bool },
    /// The inside of a string or comment (`node`), by characters. Its
    /// delimiters are walls: they act like brackets the scan can't cross.
    Inside { node: Node<'t>, comment: bool },
}

impl Region<'_> {
    /// Whether the edges are walls rather than the buffer's edges.
    pub(super) fn walled(&self) -> bool {
        match self.kind {
            RegionKind::Plain(_) => false,
            RegionKind::Code { walled, .. } => walled,
            RegionKind::Inside { .. } => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Enclosing {
    String,
    Comment,
    Interpolation,
}

impl<'a> Structure<'a> {
    /// These syntax tables recognize line comments and double-quoted
    /// strings even in text the grammar treats as opaque, for example
    /// the body of a Dockerfile heredoc.
    pub(super) fn line_comment_delimiter(&self) -> Option<&'static str> {
        match self.lang {
            // bazel-mode pairs double quotes across lines and treats
            // a single quote as punctuation even in a parsed string.
            Some(Lang::Dockerfile | Lang::Make | Lang::Starlark) => Some("#"),
            // cmake-ts-mode scans # and double quotes even inside
            // bracket arguments. Structural queries on the grammar
            // alone retain its bracket strings and comments.
            Some(Lang::Cmake) if self.major_mode => Some("#"),
            Some(Lang::GoMod) => Some("//"),
            _ => None,
        }
    }

    /// In makefiles a hash can start a comment after a shell word
    /// separator. Otherwise it is part of the symbol before it.
    pub fn make_symbol_hash(&self, p: usize) -> bool {
        self.lang == Some(Lang::Make)
            && p > self.text.point_min()
            && self
                .text
                .char_before(p)
                .is_some_and(|c| !"|&;<>()`\\\"' \t\n".contains(c))
    }

    /// A shell comment starts at a word boundary. A hash attached to
    /// the previous word, even through an escaped space, is a symbol.
    pub fn shell_symbol_hash(&self, p: usize) -> bool {
        let t = self.text;
        if self.lang != Some(Lang::Bash) || p <= t.point_min() {
            return false;
        }
        let separator = |c| "|&;<>(`\\\"' \t\n".contains(c);
        let prev = t.char_before(p).unwrap();
        if !separator(prev) {
            return true;
        }
        let at = t.prev_char_pos(p);
        if prev == '(' && at > t.point_min() && t.char_before(at).is_some_and(|c| !separator(c)) {
            return true;
        }
        t.chars_before(at)
            .take_while(|&(q, c)| q >= t.point_min() && c == '\\')
            .count()
            % 2
            == 1
    }

    fn continued_newline(&self, p: usize) -> bool {
        self.lang == Some(Lang::Make)
            && p > self.text.point_min()
            && self.text.char_before(p) == Some('\\')
    }

    /// A Make comment extends to the logical line end, through any
    /// number of escaped newlines. Other modes stop at the first one.
    pub(super) fn line_comment_end(&self, pos: usize, limit: usize) -> usize {
        // A syntax unit may extend beyond a narrowed buffer's end.
        // Clipping to point-max here could send a forward scan back
        // to the same comment starter on every step.
        let mut eol = self.text.eol(pos).min(limit);
        while eol < limit && self.continued_newline(eol) {
            eol = self.text.eol(eol + 1).min(limit);
        }
        eol
    }

    /// Ranges of point positions inside literals whose openers precede
    /// `limit`. A quote may span lines. At an unfinished literal's end,
    /// point is still inside.
    pub(super) fn line_literals(
        &self,
        limit: usize,
        delimiter: &'static str,
    ) -> impl Iterator<Item = (Range<usize>, Context)> + '_ {
        let t = self.text;
        let max = t.point_max();
        let mut chars = t
            .chars_from(t.point_min())
            .take_while(move |&(p, _)| p < max);
        std::iter::from_fn(move || {
            while let Some((p, c)) = chars.next() {
                if p >= limit {
                    break;
                }
                if c == '\\' {
                    chars.next();
                } else if c == '"'
                    || (matches!(self.lang, Some(Lang::Make | Lang::Php))
                        && matches!(c, '\'' | '`'))
                {
                    let mut end = max + 1;
                    while let Some((at, ch)) = chars.next() {
                        if ch == c {
                            end = at + 1;
                            break;
                        }
                        if ch == '\\' {
                            chars.next();
                        }
                    }
                    return Some((p + 1..end, Context::String));
                } else if c == char::from(delimiter.as_bytes()[0])
                    && p + delimiter.len() <= max
                    && t.starts_with_at(p, delimiter)
                    && !self.make_symbol_hash(p)
                {
                    let end = chars
                        .find(|&(at, ch)| ch == '\n' && !self.continued_newline(at))
                        .map_or(max, |(at, _)| at);
                    return Some((p + delimiter.len()..end + 1, Context::Comment));
                }
            }
            None
        })
    }

    /// In a backward scan, a hash can start a comment even when an
    /// earlier line left a string open. Bazel pairs double quotes from
    /// the newline. An unmatched quote may require earlier context.
    pub(super) fn hash_comment_on_line(&self, pos: usize) -> Result<Option<usize>, ()> {
        let t = self.text;
        if self.continued_newline(pos) {
            return Ok(None);
        }
        let mut start = None;
        let mut quoted = false;
        for (p, c) in t.chars_before(pos).take_while(|&(p, _)| p >= t.point_min()) {
            match c {
                '\n' if !self.continued_newline(p) => break,
                '"' | '\'' | '`' if self.lang != Some(Lang::Starlark) => return Err(()),
                '#' | '"' if !self.make_symbol_hash(p) => {
                    let escapes = t
                        .chars_before(p)
                        .take_while(|&(p, c)| p >= t.point_min() && c == '\\')
                        .count();
                    if escapes % 2 != 0 {
                        continue;
                    }
                    if c == '"' {
                        quoted = !quoted;
                    } else if !quoted {
                        start = Some(p);
                    }
                }
                _ => {}
            }
        }
        if quoted && start.is_none() {
            Err(())
        } else {
            Ok(start)
        }
    }

    /// The literal enclosing point including its delimiters, as for a
    /// syntax tree's string or comment node.
    pub(super) fn line_literal(
        &self,
        pos: usize,
        delim: &'static str,
    ) -> Option<(Context, Range<usize>)> {
        let (r, kind) = self
            .line_literals(pos, delim)
            .find(|(r, _)| r.contains(&pos))?;
        let range = match kind {
            Context::Comment => r.start - delim.len()..r.end - 1,
            _ => r.start - 1..r.end.min(self.text.point_max()),
        };
        Some((kind, range))
    }

    /// Unlike literal membership, the range of the comment itself
    /// starts at the delimiter and ends before the newline.
    pub(super) fn line_comments(
        &self,
        limit: usize,
        delim: &'static str,
    ) -> impl Iterator<Item = Range<usize>> + '_ {
        self.line_literals(limit, delim)
            .filter(|(_, kind)| *kind == Context::Comment)
            .map(move |(r, _)| r.start - delim.len()..r.end - 1)
    }

    /// The tree and its kind table, when there is a tree for a language.
    pub(super) fn syntax(&self) -> Option<(&'a tree_sitter::Tree, &'static Kinds)> {
        Some((self.tree?, Kinds::of(self.lang?)))
    }

    /// The deepest node with `pos` strictly inside it.
    fn node_around(&self, pos: usize) -> Option<Node<'a>> {
        let (tree, _) = self.syntax()?;
        let root = tree.root_node();
        let n = root.descendant_for_byte_range(pos, pos)?;
        crate::up::chain(root, n).find(|n| n.start_byte() < pos && pos < n.end_byte())
    }

    /// The comment containing the character at `p` (delegating to embedded
    /// CSS/JS trees in `mhtml-ts-mode`).
    pub(super) fn comment_at(&self, p: usize) -> Option<Node<'a>> {
        if let Some(sub) = self.sub_at(p) {
            return sub.comment_at(p);
        }
        self.own_comment_at(p)
    }

    /// The comment in `self.tree` alone containing the character at `p`.
    pub(super) fn own_comment_at(&self, p: usize) -> Option<Node<'a>> {
        let (tree, kinds) = self.syntax()?;
        if p >= self.text.len() {
            return None;
        }
        // A backwards syntax probe may refer to the last byte
        // of a multibyte character. Tree-sitter accepts byte ranges.
        // Look up that byte without converting it to a text position.
        let root = tree.root_node();
        let n = root.descendant_for_byte_range(p, p + 1)?;
        crate::up::chain(root, n).find(|n| kinds.comment(*n))
    }

    /// The innermost string, comment or interpolation (code in a string)
    /// that `pos` is in. A position is in a string between its quotes, and
    /// in a comment after its starter (`//`, `#`) up to its end, or its
    /// line's end for a comment without an ender, as Emacs has it. A
    /// heredoc's body, which has no opening quote, is a string from its
    /// first character.
    pub(super) fn enclosing(&self, pos: usize) -> Option<(Node<'a>, Enclosing)> {
        let (tree, kinds) = self.syntax()?;
        let heredocs = matches!(self.lang, Some(Lang::Bash | Lang::Dockerfile));
        let root = tree.root_node();
        let d = heredocs
            .then(|| root.descendant_for_byte_range(pos, pos))
            .flatten();
        if let Some(d) = d {
            for n in crate::up::chain(root, d)
                .take_while(|n| n.start_byte() == pos && pos < n.end_byte())
            {
                if heredoc_body(n) && self.string_atom(kinds, n) {
                    return Some((n, Enclosing::String));
                }
            }
        }
        if let Some(around) = self.node_around(pos) {
            for n in crate::up::chain(root, around) {
                if kinds.interpolation(n) {
                    return Some((n, Enclosing::Interpolation));
                }
                // Bash can retain string contents directly under an
                // error when the closing quote hasn't been typed.
                if self.lang == Some(Lang::Bash)
                    && n.kind() == "string_content"
                    && n.parent().is_some_and(|p| p.is_error())
                {
                    return Some((n, Enclosing::String));
                }
                if self.string_atom(kinds, n) {
                    let r = self.inside(n, false);
                    if r.start <= pos && pos <= r.end {
                        return Some((n, Enclosing::String));
                    }
                }
                if kinds.comment(n) && self.inside(n, true).start <= pos {
                    return Some((n, Enclosing::Comment));
                }
            }
        }
        // At EOF the HCL grammar can supply a zero-width closing
        // quote. A backwards scan still starts inside the string.
        if matches!(self.lang, Some(Lang::Hcl | Lang::Terraform))
            && pos == self.text.len()
            && root.has_error()
            && let Some(last) = root.descendant_for_byte_range(self.text.prev_char_pos(pos), pos)
            && let Some(n) = crate::up::chain(root, last).find(|n| {
                n.kind() == "string_lit"
                    && n.end_byte() == pos
                    && n.has_error()
                    && self.text.char_before(pos) != Some('"')
            })
        {
            return Some((n, Enclosing::String));
        }
        // At the end of a line comment.
        let n = self.comment_at(self.text.prev_char_pos(pos))?;
        (pos > 0 && n.end_byte() == pos && self.line_comment(n)).then_some((n, Enclosing::Comment))
    }

    /// The parts of the text in strings and comments, in order and apart,
    /// with which they are, as `context_at` finds them but for two corners:
    /// the end of a line comment inside an interpolation, which is code to
    /// `context_at`, and a comment the parser put in a string it recovered
    /// from an error, which is string here. It is one walk of the tree for
    /// many positions, where `context_at` searches it from the root for
    /// each, which in a deeply nested tree takes long.
    pub fn literal_segments(&self) -> Vec<(Range<usize>, Context)> {
        if let Some(delim) = self.line_comment_delimiter() {
            return self.line_literals(self.text.point_max(), delim).collect();
        }
        let mut out = self.literal_segments_own();
        if let Some(m) = self.mhtml {
            if let Some(html) = &m.html {
                let sub = Structure::new(self.text, Some(html), Some(Lang::Html));
                extend_clipped(&mut out, sub.literal_segments_own(), &m.html_ranges);
            }
            for (lang, tree, ranges) in [
                (Lang::Ruby, &m.ruby, &m.ruby_ranges),
                (Lang::TypeScript, &m.ts, &m.ts_ranges),
                (Lang::Scss, &m.scss, &m.scss_ranges),
            ] {
                if let Some(tree) = tree {
                    let sub = Structure::new(self.text, Some(tree), Some(lang));
                    extend_clipped(&mut out, sub.literal_segments_own(), ranges);
                }
            }
            if let Some(css) = &m.css {
                let sub = Structure::new(self.text, Some(css), Some(Lang::Css));
                extend_clipped(&mut out, sub.literal_segments_own(), &m.css_ranges);
            }
            if let Some(js) = &m.js {
                let sub = Structure::new(self.text, Some(js), Some(Lang::JavaScript));
                extend_clipped(&mut out, sub.literal_segments_own(), &m.js_ranges);
            }
            out.sort_by_key(|(r, _)| r.start);
        }
        out
    }

    fn literal_segments_own(&self) -> Vec<(Range<usize>, Context)> {
        let Some((tree, kinds)) = self.syntax() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        // The strings and interpolations entered, by their ends: for a
        // string, where its text ends; an interpolation in one is code.
        let mut stack: Vec<(usize, Option<usize>)> = Vec::new();
        // The start of the string text being collected.
        let mut open: Option<usize> = None;
        let close = |out: &mut Vec<_>, open: &mut Option<usize>, end: usize| {
            if let Some(s) = open.take()
                && s < end
            {
                out.push((s..end, Context::String));
            }
        };
        let mut cur = tree.walk();
        loop {
            let n = cur.node();
            // Leave what ended before `n`.
            while let Some(&(end, text_end)) = stack.last() {
                if end > n.start_byte() {
                    break;
                }
                stack.pop();
                match text_end {
                    Some(hi) => close(&mut out, &mut open, hi),
                    // Back in the string the interpolation is in.
                    None => open = Some(end),
                }
            }
            let in_string = matches!(stack.last(), Some((_, Some(_))));
            let mut descend = true;
            if !n.is_named() {
                // Delimiters and other tokens.
            } else if in_string && kinds.interpolation(n) {
                close(&mut out, &mut open, n.start_byte() + 1);
                stack.push((n.end_byte(), None));
            } else if !in_string && self.string_atom(kinds, n) {
                let r = self.inside(n, false);
                let lo = if heredoc_body(n) {
                    n.start_byte()
                } else {
                    r.start.max(n.start_byte() + 1)
                };
                let hi = (r.end + 1).min(n.end_byte());
                if lo < hi {
                    open = Some(lo);
                    stack.push((n.end_byte(), Some(hi)));
                }
            } else if !in_string && kinds.comment(n) {
                let lo = self.inside(n, true).start.max(n.start_byte() + 1);
                let hi = n.end_byte() + usize::from(self.line_comment(n));
                if lo < hi {
                    out.push((lo..hi, Context::Comment));
                }
                descend = false;
            }
            if descend && cur.goto_first_child() {
                continue;
            }
            while !cur.goto_next_sibling() {
                if !cur.goto_parent() {
                    while let Some((end, text_end)) = stack.pop() {
                        match text_end {
                            Some(hi) => close(&mut out, &mut open, hi),
                            None => open = Some(end),
                        }
                    }
                    return out;
                }
            }
        }
    }

    /// The region a scan from `pos` happens in.
    pub(super) fn region_at(&self, pos: usize) -> Region<'a> {
        let mut region = self.whole_region_at(pos);
        region.lo = region.lo.max(self.floor).min(region.hi);
        region
    }

    fn whole_region_at(&self, pos: usize) -> Region<'a> {
        // Markdown uses text-mode's character scan even inside a
        // paragraph or an unfinished link. The block parser need not
        // produce tokens for individual brackets.
        if self.lang == Some(Lang::Markdown) {
            return Region {
                lo: self.text.point_min(),
                hi: self.text.point_max(),
                kind: RegionKind::Plain(Table::Text),
            };
        }
        // Diff's syntax table scans the patch text, including unmatched
        // brackets in a hunk. A whole hunk is not a balanced expression.
        // These modes pair quotes starting from point, even inside a
        // string. Elixir uses this scan for movement in comment text,
        // where quotes and nested comment starters keep their syntax.
        // In malformed CSS a comment or a string can span several
        // error nodes, including brackets which must be skipped.
        if matches!(
            self.lang,
            Some(Lang::Diff | Lang::Toml | Lang::Yaml | Lang::GoWork | Lang::Proto)
        ) || self.line_comment_delimiter().is_some()
            // In a complete JSON document the tree can skip balanced
            // subtrees. Inside a literal or after an incomplete edit,
            // quotes pair from point across the parser's token edges.
            || (self.lang == Some(Lang::Json)
                && (self.tree.is_none_or(|t| t.root_node().has_error())
                    || self.enclosing(pos).is_some()))
            || (matches!(self.lang, Some(Lang::Sql | Lang::Css))
                && self.tree.is_some_and(|t| t.root_node().has_error())
                && self.enclosing(pos).is_none())
            || (self.lang == Some(Lang::Elixir)
                && matches!(self.enclosing(pos), Some((_, Enclosing::Comment))))
        {
            return Region {
                lo: self.text.point_min(),
                hi: self.text.point_max(),
                kind: RegionKind::Plain(Table::code(self.lang)),
            };
        }
        let Some((tree, _)) = self.syntax() else {
            return Region {
                lo: 0,
                hi: self.text.len(),
                kind: RegionKind::Plain(Table::Text),
            };
        };
        match self.enclosing(pos) {
            Some((n, Enclosing::Interpolation)) => Region {
                lo: n.start_byte(),
                hi: n.end_byte(),
                kind: RegionKind::Code {
                    node: n,
                    walled: true,
                },
            },
            // An HTML comment is text like the text around it to a scan
            // in the HTML modes, which don't have scans skip comments.
            Some((n, e)) if !(e == Enclosing::Comment && self.sgml_comment(n)) => {
                let comment = e == Enclosing::Comment;
                let inner = self.inside(n, comment);
                Region {
                    lo: inner.start,
                    hi: inner.end,
                    kind: RegionKind::Inside { node: n, comment },
                }
            }
            _ => Region {
                lo: 0,
                hi: self.text.len(),
                kind: RegionKind::Code {
                    node: tree.root_node(),
                    walled: false,
                },
            },
        }
    }

    /// Whether `n` is a comment of the HTML modes' own, `<!-- -->`. Emacs
    /// has `parse-sexp-ignore-comments` off in them, so a scan goes
    /// through one as through text.
    pub(super) fn sgml_comment(&self, n: Node) -> bool {
        self.lang.is_some_and(Lang::is_markup)
            && self.syntax().is_some_and(|(_, kinds)| kinds.comment(n))
            && self.text.starts_with_at(n.start_byte(), "<!--")
    }

    /// Whether a scan goes through `n` a character at a time with
    /// sgml-mode's syntax: an HTML comment, and in html-ts-mode an
    /// element's text or a broken tag. mhtml-ts-mode gives an
    /// element's text text-mode's syntax.
    fn sgml_text(&self, n: Node) -> bool {
        self.sgml_comment(n)
            || (self.lang == Some(Lang::Html) && (n.is_error() || n.kind() == "text"))
    }

    /// An HTML comment, or an element's text, in the parts a scan sees, in
    /// order. A comment's `<` and the `>` that ends it have the syntax of
    /// comment delimiters, which a scan passes over.
    ///
    /// html-ts-mode has `sgml-syntax-propertize` say what the quotes are,
    /// by the text and not by the tree: a quote and the next one like it
    /// are a string when no other quote or angle bracket comes between,
    /// and punctuation otherwise; and the `<` of a `<!--` inside a
    /// comment is a comment's too. mhtml-ts-mode leaves a comment's
    /// quotes with the syntax table: one and the next like it are a
    /// string, whatever is between, and one with none after it starts a
    /// string that doesn't end.
    fn sgml_parts(&self, n: Node) -> SgmlParts {
        let (start, end) = (n.start_byte(), n.end_byte());
        let comment = self.sgml_comment(n);
        let propertized = self.lang == Some(Lang::Html);
        let (lo, hi) = match comment {
            true if end >= start + 7 && self.ends_with(end, "-->") => (start + 1, end - 1),
            true => (start + 1, end),
            false => (start, end),
        };
        let text = self.text.slice_string(start..end);
        let bytes = text.as_bytes();
        let mut parts = Vec::new();
        if comment {
            parts.push((start..lo, SgmlPart::Delimiter));
        }
        let stop = hi - start;
        let mut i = lo - start;
        let mut run = i;
        let flush = |parts: &mut Vec<_>, run: usize, i: usize| {
            if run < i {
                parts.push((start + run..start + i, SgmlPart::Text));
            }
        };
        // An error can contain a whole tag, an orphan end tag, or
        // just an attribute that lost its '='. Its token boundaries
        // no longer tell us which brackets and quotes pair up.
        let mut in_comment = comment;
        let mut depth =
            usize::from(n.is_error() && n.parent().is_some_and(|p| p.kind().ends_with("_tag")));
        while i < stop {
            let part = match bytes[i] {
                // Outside a tag a stray > in HTML text is punctuation.
                b'>' if n.is_error() && self.sgml_comment_close(start + i) => {
                    in_comment = false;
                    Some((i + 1, SgmlPart::Delimiter))
                }
                b'>' if propertized && !in_comment && depth == 0 => {
                    Some((i + 1, SgmlPart::Delimiter))
                }
                b'<' if propertized && bytes[i..].starts_with(b"<!--") => {
                    in_comment = true;
                    Some((i + 1, SgmlPart::Delimiter))
                }
                // The opener of a declaration inside a comment still
                // fences the scan. Its '>' is not a matching fence.
                b'<' if propertized
                    && in_comment
                    && matches!(bytes.get(i + 1), Some(b'!' | b'?')) =>
                {
                    Some((i + 1, SgmlPart::Wall))
                }
                b'<' if propertized && matches!(bytes.get(i + 1), Some(b'!' | b'?')) => {
                    Some(match bytes[i + 1..].iter().position(|&c| c == b'>') {
                        Some(j) => (i + j + 2, SgmlPart::String),
                        None => (i + 1, SgmlPart::Wall),
                    })
                }
                b'<' => {
                    depth += 1;
                    None
                }
                b'>' => {
                    depth = depth.saturating_sub(1);
                    None
                }
                q @ (b'"' | b'\'') => {
                    let special = |b: &u8| match propertized {
                        true if depth == 0 => matches!(b, b'"' | b'\'' | b'<' | b'>'),
                        _ => *b == q,
                    };
                    let close = bytes[i + 1..stop]
                        .iter()
                        .position(special)
                        .map(|k| i + 1 + k)
                        .filter(|&j| bytes[j] == q);
                    match close {
                        Some(j) => Some((j + 1, SgmlPart::String)),
                        None if propertized && depth == 0 => None,
                        None => Some((i + 1, SgmlPart::Wall)),
                    }
                }
                _ => None,
            };
            match part {
                Some((to, kind)) => {
                    flush(&mut parts, run, i);
                    parts.push((start + i..start + to, kind));
                    i = to;
                    run = i;
                }
                None => i += 1,
            }
        }
        flush(&mut parts, run, stop);
        if hi < end {
            parts.push((hi..end, SgmlPart::Delimiter));
        }
        parts
    }

    /// An attribute or a declaration can lose its string node. Look
    /// up the delimiters used by the character scanner.
    pub(super) fn broken_sgml_string(&self, pos: usize) -> Option<Range<usize>> {
        let root = self.tree?.root_node();
        if !root.has_error() || pos <= self.floor {
            return None;
        }
        let leaf = super::treesit::node_at(root, pos - 1);
        let n = crate::up::chain(root, leaf)
            .filter(|n| n.is_error())
            .last()?;
        self.sgml_parts(n).into_iter().find_map(|(r, part)| {
            (r.start < pos && pos < r.end && part == SgmlPart::String).then_some(r)
        })
    }

    // A line break between -- and > can leave the closer in
    // an HTML error node or the rest of a HEEx template in a comment.
    pub(super) fn sgml_comment_close(&self, at: usize) -> bool {
        matches!(self.lang, Some(Lang::Html | Lang::Heex))
            && self.text.char_at(at) == Some('>')
            && self
                .text
                .chars_before(at)
                .find(|&(_, c)| !c.is_whitespace())
                .is_some_and(|(i, c)| {
                    c == '-' && self.ends_with(i + 1, "--") && !self.ends_with(i + 1, "<!--")
                })
    }

    /// Whether the text before `end` is `s`.
    fn ends_with(&self, end: usize, s: &str) -> bool {
        self.text
            .chars_before(end)
            .map(|(_, c)| c)
            .take(s.chars().count())
            .eq(s.chars().rev())
    }

    /// The SQL grammar also calls numbers and double-quoted names
    /// literals. Only single quotes have string syntax in sql-mode.
    fn string_atom(&self, kinds: &Kinds, n: Node) -> bool {
        kinds.string(n)
            && !(self.lang == Some(Lang::Bash) && heredoc_body(n) && !self.shell_heredoc_literal(n))
            && (self.lang != Some(Lang::Sql) || self.text.byte_at(n.start_byte()) == Some(b'\''))
    }

    /// Whether a comment ends with its line: `//`, not `/* */`.
    pub(super) fn line_comment(&self, n: Node) -> bool {
        self.inside(n, true).end == n.end_byte()
    }

    /// The text of a string or comment without its delimiters.
    /// Where the letters before a Rust string's quote end (`r"`, `b'`,
    /// `br#"`), if it has any: rust-ts-mode's syntax table makes them a
    /// symbol of their own, its string starting at the quote. A `#` is a
    /// prefix there, so the string noel takes from it on is Emacs's too.
    /// So are the letters, and the `8` of `u8`, before a C++ string's or
    /// character's (`R"`, `L'`, `u8R"`) in c++-ts-mode, and the `@` and
    /// `$` before a C# string's (`@"`, `$"`, `$@"`) in csharp-ts-mode.
    pub(super) fn string_prefix_end(&self, n: Node) -> Option<usize> {
        let (_, kinds) = self.syntax()?;
        let prefix: fn(char) -> bool = match self.lang {
            Some(Lang::Rust) => |c| c.is_ascii_alphabetic(),
            Some(Lang::Cpp) => |c| c.is_ascii_alphanumeric(),
            Some(Lang::CSharp) => |c| c == '@' || c == '$',
            _ => return None,
        };
        if !kinds.string(n) {
            return None;
        }
        let start = n.start_byte();
        let letters = self
            .text
            .chars_from(start)
            .take_while(|&(p, c)| p < n.end_byte() && prefix(c))
            .count();
        (letters > 0).then_some(start + letters)
    }

    pub(super) fn inside(&self, n: Node, comment: bool) -> Range<usize> {
        let (start, end) = (n.start_byte(), n.end_byte());
        let text = self.text;
        if comment {
            if self.lang == Some(Lang::Latex) {
                if n.kind() == "comment_environment" {
                    let lo = n
                        .child_by_field_name("begin")
                        .map_or(start, |c| c.end_byte());
                    let hi = n.child_by_field_name("end").map_or(end, |c| c.start_byte());
                    return lo..hi.max(lo);
                }
                if n.kind() == "block_comment" {
                    let lo = (start + "\\iffalse".len()).min(end);
                    let hi = if self.ends_with(end, "\\fi") {
                        end - "\\fi".len()
                    } else {
                        end
                    };
                    return lo..hi.max(lo);
                }
            }
            let head: String = text
                .chars_from(start)
                .take_while(|&(p, _)| p < end)
                .take(4)
                .map(|(_, c)| c)
                .collect();
            let template = self.lang == Some(Lang::Heex) && text.starts_with_at(start, "<%!--");
            let starter = if template {
                5
            } else if head.starts_with("<!--") {
                4
            } else if head.starts_with("//")
                || head.starts_with("/*")
                || head.starts_with("--")
                || head.starts_with("{-")
                || head.starts_with("(*")
            {
                2
            } else {
                1
            };
            let lo = (start + starter).min(end);
            let hi = if self.ends_with(end, "*/") && head.starts_with("/*")
                || self.ends_with(end, "-}") && head.starts_with("{-")
                || self.ends_with(end, "*)") && head.starts_with("(*")
            {
                end - 2
            } else if template && self.ends_with(end, "--%>") {
                end - 4
            } else if self.ends_with(end, "-->") && head.starts_with("<!--") {
                end - 3
            } else if self.ends_with(end, "\n") {
                end - 1
            } else {
                end
            };
            return lo..hi.max(lo);
        }
        if self.lang == Some(Lang::Xml) && n.kind() == "CDSect" {
            let lo = (start + "<![CDATA[".len()).min(end);
            let hi = if self.ends_with(end, "]]>") {
                end - 3
            } else {
                end
            };
            return lo..hi.max(lo);
        }
        // The generic string delimiters are the angle brackets
        // themselves, even though the grammar groups `<!` together.
        if matches!(self.lang, Some(Lang::Html | Lang::Astro)) && n.kind() == "doctype"
            || self.lang == Some(Lang::Xml) && n.kind() == "doctypedecl"
        {
            let lo = text.next_char_pos(start).min(end);
            let hi = if text.char_before(end) == Some('>') {
                end - 1
            } else {
                end
            };
            return lo..hi.max(lo);
        }
        // Swift raw strings (`#"..."#`, `#"""..."""#`) and regex literals
        // (`/.../`, `#/.../#`) may carry any number of `#` delimiters.
        if self.lang == Some(Lang::Swift)
            && matches!(n.kind(), "raw_string_literal" | "regex_literal")
        {
            let delim = if n.kind() == "regex_literal" {
                '/'
            } else {
                '"'
            };
            let hashes = text
                .chars_from(start)
                .take_while(|&(p, c)| p < end && c == '#')
                .count();
            let mut lo = (start + hashes).min(end);
            let trailing = text
                .chars_before(end)
                .take_while(|&(p, c)| p >= lo && c == '#')
                .take(hashes)
                .count();
            let mut hi = end - trailing;
            let open_q = if delim == '"' && hi - lo >= 3 && text.starts_with_at(lo, "\"\"\"") {
                3
            } else if lo < hi && text.char_at(lo) == Some(delim) {
                1
            } else {
                0
            };
            lo += open_q;
            let close_q = if open_q == 3 && hi - lo >= 3 && self.ends_with(hi, "\"\"\"") {
                3
            } else if open_q == 1 && hi > lo && text.char_before(hi) == Some(delim) {
                1
            } else {
                0
            };
            hi -= close_q;
            return lo..hi;
        }
        let delimiter =
            |c: Node| !c.is_named() || c.kind().ends_with("_start") || c.kind().ends_with("_end");
        let first = n
            .child(0)
            .filter(|c| c.start_byte() == start && delimiter(*c));
        let last = n
            .child(n.child_count().saturating_sub(1))
            .filter(|c| c.end_byte() == end && c.start_byte() > start && delimiter(*c));
        // A heredoc's body is string from its start, up to an end marker
        // inside it (a Dockerfile's): its quotes are text.
        if heredoc_body(n) {
            let hi = last.map_or(end, |c| c.start_byte());
            return start..hi.max(start);
        }
        let quote = |c: char| matches!(c, '"' | '\'' | '`');
        let lo = match first {
            // C#'s `$` and `$@` are a token before the quote, which the
            // text starts after.
            Some(c) if c.kind() == "interpolation_start" => {
                let q = c.end_byte();
                if text.char_at(q).is_some_and(quote) {
                    q + 1
                } else {
                    q
                }
            }
            Some(c) => c.end_byte(),
            // Through the opening quote, after a prefix like `r#` or `b`.
            None => text
                .chars_from(start)
                .take_while(|&(p, _)| p < end)
                .take(4)
                .find(|&(_, c)| quote(c))
                .map_or(start, |(p, _)| p + 1),
        };
        let hi = match last {
            // Bash can include leading whitespace in the token
            // holding the closing quote on a continuation line.
            Some(_) if self.lang == Some(Lang::Bash) && text.char_before(end) == Some('"') => {
                end - 1
            }
            Some(c) => c.start_byte(),
            // Before the closing quote and any `#`s after it.
            None => text
                .chars_before(end)
                .take_while(|&(p, _)| p >= lo)
                .find(|&(_, c)| c != '#')
                .filter(|&(_, c)| quote(c))
                .map_or(end, |(p, _)| p),
        };
        lo..hi.max(lo)
    }
}

/// Whether `n` is a heredoc's body, which has no quotes of its own: a
/// shell script's or a Dockerfile's.
pub(super) fn heredoc_body(n: Node) -> bool {
    matches!(n.kind(), "heredoc_body" | "heredoc_block")
}

/// Appends each segment in `segs` intersected with `allowed` (sorted,
/// disjoint byte ranges) to `out`.
fn extend_clipped(
    out: &mut Vec<(Range<usize>, Context)>,
    segs: Vec<(Range<usize>, Context)>,
    allowed: &[Range<usize>],
) {
    for (r, ctx) in segs {
        for a in allowed {
            if a.end <= r.start {
                continue;
            }
            if a.start >= r.end {
                break;
            }
            let lo = r.start.max(a.start);
            let hi = r.end.min(a.end);
            if lo < hi {
                out.push((lo..hi, ctx));
            }
        }
    }
}

/// The parts of an HTML comment, or of an element's text, in order.
type SgmlParts = Vec<(Range<usize>, SgmlPart)>;

/// What a part of an HTML comment is to a scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SgmlPart {
    /// The `<` or the `>` of the comment itself.
    Delimiter,
    /// A quoted string.
    String,
    /// A quote that starts a string with no end.
    Wall,
    /// Anything else: text, in which `<` and `>` are brackets.
    Text,
}

/// A run of text that the scanner treats one way.
#[derive(Clone, Copy, Debug)]
enum Unit {
    /// Characters classified one by one by the table.
    Chars(usize, usize),
    /// Characters classified one by one by a region-specific table
    /// (e.g. `text-mode-syntax-table`, CSS, or JS inside `mhtml-ts-mode`).
    TableChars(usize, usize, Table),
    /// Characters classified one by one by the table, but for `<` and
    /// `>`, which are brackets: the text of an HTML comment.
    AngleChars(usize, usize),
    /// A quote that a scan can't get past: one that starts a string with
    /// no end, or the one at the end of a string the scan started in.
    Wall(usize, usize),
    /// A string that has no partner anywhere in the damaged tag.
    Unclosed(usize, usize),
    /// A token of the tree. Its bracket characters are brackets if
    /// `brackets`, and `angle` makes `<` and `>` brackets too. Characters
    /// before `prefix_end` are prefixes (the `$` of `${`).
    Token {
        start: usize,
        end: usize,
        brackets: bool,
        angle: bool,
        prefix_end: usize,
    },
    /// A whole string.
    Atom(usize, usize),
    /// A whole comment.
    Comment(usize, usize),
    /// A whole node, skipped: its brackets balance, so a scan inside a
    /// list can pass over it without looking.
    Skipped(usize, usize),
}

/// One level of the walk down the tree: a node's children and where the
/// walk is among them.
struct Level<'t> {
    node: Node<'t>,
    children: Vec<Node<'t>>,
    idx: isize,
    /// On a wide node, the index of the one child fetched so far.
    only: Option<usize>,
}

impl Level<'_> {
    fn step(&mut self, step: isize) {
        if let Some(i) = self.only.take() {
            // A scan stepping out of a declaration often only needs
            // the next one. Anonymous bracket tokens do need their
            // siblings below to decide whether the partner is present.
            let next = i as isize + step;
            if next < 0 || next >= self.node.child_count() as isize {
                self.idx = -1;
                return;
            }
            if let Some(c) = self.node.child(next as u32)
                && c.is_named()
                && c.start_byte() < c.end_byte()
            {
                self.children[0] = c;
                self.only = Some(next as usize);
                return;
            }
            self.children = children(self.node);
            self.idx = i as isize;
        }
        self.idx += step;
    }
}

fn children<'t>(n: Node<'t>) -> Vec<Node<'t>> {
    let mut c = n.walk();
    n.children(&mut c).collect()
}

/// The text of an anonymous token: its kind, which is its text.
fn token_text<'t>(st: &Structure<'t>, n: Node<'t>) -> std::borrow::Cow<'t, str> {
    let kind = n.kind();
    if kind.len() == n.end_byte() - n.start_byte() {
        kind.into()
    } else {
        st.text.slice_string(n.start_byte()..n.end_byte()).into()
    }
}

/// The units of a region's text, in one direction from a position.
struct Units<'s, 't> {
    st: &'s Structure<'t>,
    kinds: Option<&'static Kinds>,
    stack: Vec<Level<'t>>,
    forward: bool,
    /// Forward, everything before `pos` has been produced; backward,
    /// everything after it.
    pos: usize,
    lo: usize,
    hi: usize,
    /// The parts of the HTML comment being produced, by where it starts.
    sgml: Option<(usize, SgmlParts)>,
}

impl<'s, 't> Units<'s, 't> {
    fn new(st: &'s Structure<'t>, region: &Region<'t>, pos: usize, forward: bool) -> Self {
        let mut u = Units {
            st,
            kinds: st.syntax().map(|(_, k)| k),
            stack: Vec::new(),
            forward,
            pos,
            lo: region.lo,
            hi: region.hi,
            sgml: None,
        };
        if let RegionKind::Code { node, .. } = region.kind {
            u.seek(node, pos);
        }
        u
    }

    /// [`Structure::string_prefix_end`].
    fn string_prefix_end(&self, n: Node) -> Option<usize> {
        self.st.string_prefix_end(n)
    }

    /// Leaves of the walk: tokens, strings and comments.
    fn is_unit(&self, n: Node) -> bool {
        n.child_count() == 0
            || self.kinds.is_some_and(|k| k.atom(n))
            || (self.st.lang == Some(Lang::Html) && n.is_error())
            // A broken declaration can leave bare quotes directly in
            // an error node. Scan its characters together so a quote
            // can protect the braces between it and the next one.
            || (matches!(self.st.lang, Some(Lang::CSharp | Lang::C | Lang::Java | Lang::JavaScript | Lang::TypeScript))
                && n.is_error()
                && n.children(&mut n.walk()).any(|c| match c.kind() {
                    "\"" => true,
                    "\"\"\"" => self.st.lang == Some(Lang::Java),
                    "`" => self.st.lang == Some(Lang::TypeScript),
                    _ => false,
                }))
            // HCL wraps each delimiter in its own named node. The
            // brace inside would have no sibling to pair it with.
            || (matches!(self.st.lang, Some(Lang::Hcl | Lang::Terraform))
                && matches!(
                    n.kind(),
                    "block_start" | "block_end" | "object_start" | "object_end"
                        | "tuple_start" | "tuple_end"
                ))
    }

    /// Position the walk at the unit containing `pos` (forward: the
    /// character after it; backward: the one before), or the nearest one in
    /// the direction of the walk.
    fn seek(&mut self, root: Node<'t>, pos: usize) {
        let mut node = root;
        loop {
            // Seeking inside a large source file for one bracket
            // needn't collect thousands of unrelated declarations.
            if node.child_count() >= 128 {
                let mut cursor = node.walk();
                let at = if self.forward {
                    pos
                } else {
                    pos.saturating_sub(1)
                };
                let index = match cursor.goto_first_child_for_byte(at) {
                    Some(i) if !self.forward && i > 0 && cursor.node().start_byte() >= pos => {
                        cursor.goto_previous_sibling().then(|| i - 1)
                    }
                    Some(_) if !self.forward && cursor.node().start_byte() >= pos => None,
                    None if !self.forward && at >= node.end_byte() && cursor.goto_last_child() => {
                        Some(node.child_count() as usize - 1)
                    }
                    i => i,
                };
                if let Some(i) = index {
                    let c = cursor.node();
                    if c.is_named() && c.start_byte() < c.end_byte() {
                        self.stack.push(Level {
                            node,
                            children: vec![c],
                            idx: 0,
                            only: Some(i),
                        });
                        if c.start_byte() >= pos || c.end_byte() <= pos || self.is_unit(c) {
                            break;
                        }
                        node = c;
                        continue;
                    }
                }
            }
            let ch = children(node);
            let idx = if self.forward {
                ch.partition_point(|c| c.end_byte() <= pos) as isize
            } else {
                ch.partition_point(|c| c.start_byte() < pos) as isize - 1
            };
            let inside = usize::try_from(idx)
                .ok()
                .and_then(|i| ch.get(i))
                .copied()
                .filter(|c| c.start_byte() < pos && pos < c.end_byte() && !self.is_unit(*c));
            self.stack.push(Level {
                node,
                children: ch,
                idx,
                only: None,
            });
            match inside {
                Some(c) => node = c,
                None => break,
            }
        }
        self.settle();
    }

    /// Step out of finished levels and past empty nodes.
    fn settle(&mut self) {
        let step = if self.forward { 1 } else { -1 };
        while let Some(top) = self.stack.last_mut() {
            match usize::try_from(top.idx)
                .ok()
                .and_then(|i| top.children.get(i))
            {
                None => {
                    self.stack.pop();
                    if let Some(top) = self.stack.last_mut() {
                        top.step(step);
                    }
                }
                Some(c) if c.start_byte() == c.end_byte() => top.idx += step,
                Some(_) => return,
            }
        }
    }

    /// Step into the current node, to its first unit in the direction of
    /// the walk.
    fn descend(&mut self) {
        while let Some(c) = self.current().filter(|c| !self.is_unit(*c)) {
            let ch = children(c);
            let idx = if self.forward {
                0
            } else {
                ch.len() as isize - 1
            };
            self.stack.push(Level {
                node: c,
                children: ch,
                idx,
                only: None,
            });
            self.settle();
        }
    }

    fn current(&self) -> Option<Node<'t>> {
        let top = self.stack.last()?;
        usize::try_from(top.idx)
            .ok()
            .and_then(|i| top.children.get(i))
            .copied()
    }

    fn advance(&mut self) {
        if let Some(top) = self.stack.last_mut() {
            top.step(if self.forward { 1 } else { -1 });
        }
        self.settle();
    }

    /// Where unit `n` ends. A comment that ends with its line takes the
    /// newline too, as the newline ends it in Emacs.
    fn unit_end(&self, n: Node<'t>) -> usize {
        let end = n.end_byte();
        let comment = self.kinds.is_some_and(|k| k.comment(n));
        if comment && self.st.text.char_at(end) == Some('\n') && self.st.line_comment(n) {
            end + 1
        } else {
            end
        }
    }

    /// The unit for node `n`, the current child, from `start` to `end`.
    fn unit(&self, n: Node<'t>, start: usize, end: usize) -> Unit {
        // A string or comment entered in the middle is one where the scan
        // started in its delimiter (`r|"x"`, `/|/`).
        match self.kinds {
            Some(k) if self.st.string_atom(k, n) => {
                if self.forward
                    && self.st.lang == Some(Lang::Bash)
                    && heredoc_body(n)
                    && !self.st.shell_heredoc_closed(n)
                {
                    return Unit::Unclosed(start, end);
                }
                return Unit::Atom(start, end);
            }
            // Only <!-- ... --> has HTML comment syntax. The character
            // scanner sees the angle brackets around a template comment.
            Some(k)
                if self.st.lang == Some(Lang::Heex)
                    && k.comment(n)
                    && self.st.text.starts_with_at(n.start_byte(), "<%!--") =>
            {
                return Unit::AngleChars(start, end);
            }
            Some(k) if k.comment(n) && !self.st.shell_symbol_hash(n.start_byte()) => {
                return Unit::Comment(start, end);
            }
            _ => {}
        }
        if n.is_named() {
            // Kotlin backtick-escaped identifiers (`` `should work` ``)
            // may hold spaces or punctuation, so treat each as one atom.
            if self.st.lang == Some(Lang::Kotlin)
                && n.kind() == "identifier"
                && self.st.text.byte_at(start) == Some(b'`')
            {
                return Unit::Atom(start, end);
            }
            if self.st.lang == Some(Lang::Heex) && n.parent().is_some_and(|n| n.is_error()) {
                return Unit::AngleChars(start, end);
            }
            if self.st.lang == Some(Lang::Mhtml) {
                let table = match n.kind() {
                    "text" => Some(Table::Text),
                    // A missing attribute quote can leave the rest
                    // of the document in an error's value node.
                    "attribute_value" if n.parent().is_some_and(|p| p.is_error()) => {
                        return Unit::AngleChars(start, end);
                    }
                    "raw_text" => match self.stack.last().map(|l| l.node.kind()) {
                        Some("style_element") => Some(Table::code(Some(Lang::Css))),
                        Some("script_element") => Some(Table::code(Some(Lang::JavaScript))),
                        // With no enclosing element there is no embedded
                        // parser. The tag delimiters still pair as HTML.
                        Some("ERROR") => return Unit::AngleChars(start, end),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(table) = table {
                    return Unit::TableChars(start, end, table);
                }
            }
            return Unit::Chars(start, end);
        }
        let text = token_text(self.st, n);
        let top = self.stack.last().expect("a token has a parent");
        // rust-mode matches the angle brackets of generics, c++-ts-mode
        // those of a template's arguments, and sgml-mode/html-ts-mode
        // pairs `<` and `>` on tags (`<`, `>`, `</`, `/>`).
        let angle = text.contains(['<', '>'])
            && match self.st.lang {
                Some(Lang::Rust) => (text == "<" || text == ">") && rust_generics(top.node),
                Some(Lang::Cpp) => {
                    (text == "<" || text == ">") && top.node.kind() == "template_argument_list"
                }
                Some(Lang::Kotlin) => {
                    (text == "<" || text == ">")
                        && matches!(
                            top.node.kind(),
                            "type_arguments" | "type_parameters" | "super_expression"
                        )
                }
                Some(Lang::Swift) => {
                    (text == "<" || text == ">")
                        && matches!(top.node.kind(), "type_arguments" | "type_parameters")
                }
                // In TSX the character scan pairs the brackets of
                // each tag. The whole element is a tree-sitter list.
                Some(Lang::Tsx) => jsx_tag(top.node),
                // html-ts-mode gives a stray > outside a tag
                // punctuation syntax. mhtml-ts-mode pairs it.
                Some(Lang::Html) => !(text == ">" && top.node.is_error()),
                Some(
                    Lang::Mhtml
                    | Lang::Xml
                    | Lang::Astro
                    | Lang::Erb
                    | Lang::Vue
                    | Lang::Svelte
                    | Lang::Heex,
                ) => true,
                _ => false,
            };
        let has = |s: &str, c: char| match c {
            '<' | '>' => angle,
            _ => s.contains(c),
        };
        // A bracket token counts if its partner is a sibling: the `)` after
        // a shell case pattern is not a bracket. Error recovery can leave
        // partners anywhere, so there every bracket counts.
        let me = top.idx as usize;
        let sibling = |range: &[Node<'t>], c: char| {
            range
                .iter()
                .any(|s| !s.is_named() && has(&token_text(self.st, *s), c))
        };
        // After a completed case arm the pattern's ')' retains
        // punctuation syntax even while the next pattern is empty.
        let case_close = self.st.lang == Some(Lang::Bash)
            && top.node.kind() == "case_item"
            && top
                .node
                .prev_named_sibling()
                .is_some_and(|n| n.kind() == "case_item");
        // An intervening malformed word between 'in' and the
        // pattern prevents the syntax scan recognizing that arm.
        let damaged_pattern = self.st.lang == Some(Lang::Bash)
            && top.node.kind() == "case_item"
            && top.node.prev_named_sibling().is_some_and(|n| {
                n.is_error()
                    || (n.kind() == "comment"
                        && n.prev_named_sibling().is_some_and(|n| n.is_error()))
            });
        let brackets = (angle || text.contains(['(', '[', '{', ')', ']', '}']))
            && (top.node.is_error()
                || damaged_pattern
                || (top.node.has_error() && !case_close)
                || [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')]
                    .iter()
                    .all(|&(o, c)| {
                        (!has(&text, o) || has(&text, c) || sibling(&top.children[me + 1..], c))
                            && (!has(&text, c) || has(&text, o) || sibling(&top.children[..me], o))
                    }));
        // In JavaScript and TypeScript the dollar sign starts the
        // tree's substitution but isn't a character-scan prefix.
        let prefix_end = match text.find(['(', '[', '{']) {
            Some(i)
                if brackets
                    && !matches!(self.st.lang, Some(Lang::JavaScript | Lang::TypeScript)) =>
            {
                n.start_byte() + i
            }
            _ => n.start_byte(),
        };
        Unit::Token {
            start,
            end,
            brackets,
            angle,
            prefix_end,
        }
    }
}

/// The unit for what a scan going forward from `pos` sees next of a part
/// of an HTML comment or text, or going back from `pos`. A string that
/// the scan starts inside is characters up to its quote, which the scan
/// doesn't get past: Emacs takes that quote for one that starts a
/// string.
fn sgml_unit(part: &Range<usize>, kind: SgmlPart, pos: usize, forward: bool) -> Unit {
    let (start, end) = if forward {
        (pos, part.end)
    } else {
        (part.start, pos)
    };
    match kind {
        SgmlPart::Delimiter => Unit::Comment(start, end),
        SgmlPart::Wall => Unit::Unclosed(start, end),
        SgmlPart::Text => Unit::AngleChars(start, end),
        SgmlPart::String if forward && pos == part.start => Unit::Atom(start, end),
        SgmlPart::String if !forward && pos == part.end => Unit::Atom(start, end),
        SgmlPart::String if forward && pos + 1 < part.end => Unit::AngleChars(pos, part.end - 1),
        SgmlPart::String if !forward && pos > part.start + 1 => {
            Unit::AngleChars(part.start + 1, pos)
        }
        SgmlPart::String => Unit::Wall(start, end),
    }
}

/// Where a unit starts and ends.
fn unit_range(u: Unit) -> (usize, usize) {
    match u {
        Unit::Chars(s, e)
        | Unit::TableChars(s, e, _)
        | Unit::AngleChars(s, e)
        | Unit::Unclosed(s, e)
        | Unit::Wall(s, e)
        | Unit::Atom(s, e)
        | Unit::Comment(s, e)
        | Unit::Skipped(s, e) => (s, e),
        Unit::Token { start, end, .. } => (start, end),
    }
}

impl Units<'_, '_> {
    /// The part of the HTML comment `n` that the character after `pos`
    /// is in, or with `forward` unset the one before it.
    fn sgml_part(&mut self, n: Node, pos: usize, forward: bool) -> (Range<usize>, SgmlPart) {
        if self
            .sgml
            .as_ref()
            .is_none_or(|(at, _)| *at != n.start_byte())
        {
            self.sgml = Some((n.start_byte(), self.st.sgml_parts(n)));
        }
        let parts = &self.sgml.as_ref().expect("just set").1;
        let at = if forward { pos } else { pos.saturating_sub(1) };
        let index = parts.partition_point(|(r, _)| r.end <= at);
        let found = parts.get(index).filter(|(r, _)| r.contains(&at));
        match found {
            Some((r, kind)) => (r.clone(), *kind),
            // Not in the comment after all: the rest of it, as text.
            None if forward => (pos..n.end_byte().max(pos + 1), SgmlPart::Text),
            None => (
                n.start_byte().min(pos.saturating_sub(1))..pos,
                SgmlPart::Text,
            ),
        }
    }

    /// A balanced subtree can be skipped while scanning a list,
    /// unless another syntax table or a local property changed it.
    fn balanced(&self, n: Node) -> bool {
        // A shell command can have a lone bracket parsed as a
        // word, even in an otherwise complete function.
        !n.has_error()
            // A syntactically complete Go subtree can still contain
            // an unmatched bracket in a raw literal. Its backticks
            // have no quote syntax in the character scan.
            && !(self.st.lang == Some(Lang::Go)
                && self.st.text.slice(n.byte_range()).chunks().any(|s| s.contains('`')))
            && !(self.st.lang == Some(Lang::Bash)
                && !matches!(
                    n.kind(),
                    "expansion" | "simple_expansion" | "arithmetic_expansion"
                ))
            && !self
                .st
                .sgml_punctuation
                .is_some_and(|q| n.byte_range().contains(&q))
            // In a damaged start tag two attribute names can
            // contain the two halves of a parenthesized expression.
            && !(self.st.lang == Some(Lang::Mhtml)
                && matches!(n.kind(), "script_element" | "style_element" | "attribute" | "attribute_name"))
    }

    // A damaged TypeScript expression can leave the comment opener
    // as two operators under an error node. On a backward scan the
    // newline or closing delimiter tells us when to look for it.
    fn split_comment_before(&self, root: Node, end: usize) -> Option<usize> {
        let t = self.st.text;
        let split = |p| {
            let token = super::treesit::node_at(root, p);
            token.kind() == "/" && token.parent().is_some_and(|n| n.is_error())
        };
        if end < self.pos
            && t.eol(end) < self.pos
            && let Some((p, _)) = t
                .chars_from(t.bol(end).max(self.lo))
                .take_while(|&(p, _)| p + 2 <= end)
                .find(|&(p, c)| c == '/' && t.starts_with_at(p, "//") && split(p))
        {
            return Some(p);
        }
        if end >= self.lo + 4 && t.starts_with_at(end - 2, "*/") && split(end - 1) {
            let (p, _) = t
                .chars_before(end - 2)
                .take_while(|&(p, c)| p >= self.lo && !(c == '*' && t.starts_with_at(p, "*/")))
                .find(|&(p, c)| c == '/' && t.starts_with_at(p, "/*"))?;
            return split(p).then_some(p);
        }
        None
    }

    /// The next unit. With `skip`, a whole node whose brackets balance is
    /// one unit.
    fn next_unit(&mut self, skip: bool) -> Option<Unit> {
        let skip = skip
            && !(self.st.lang == Some(Lang::Heex)
                && self.stack.first().is_some_and(|l| l.node.has_error()));
        loop {
            // An unpaired string or template quote can survive as a
            // token, a rune opener as part of an error leaf. Either
            // can pair with a quote in another node. Use character
            // syntax for the remainder of this scan.
            if matches!(self.st.lang, Some(Lang::Go | Lang::Rust | Lang::JavaScript))
                && self.stack.last().is_some_and(|l| l.node.is_error())
                && let Some(n) = self.current()
                && !n.is_missing()
                && (n.kind() == "\""
                    || (self.st.lang == Some(Lang::JavaScript) && matches!(n.kind(), "`" | "'"))
                    || (self.st.lang == Some(Lang::Go)
                        && n.is_error()
                        && n.child_count() == 0
                        && self.st.text.byte_at(n.start_byte()) == Some(b'\'')))
            {
                self.stack.clear();
            }
            if self.forward {
                if self.pos >= self.hi {
                    return None;
                }
                let Some(n) = self.current().filter(|n| n.start_byte() < self.hi) else {
                    let u = Unit::Chars(self.pos, self.hi);
                    self.pos = self.hi;
                    return Some(u);
                };
                if n.start_byte() > self.pos {
                    let u = Unit::Chars(self.pos, n.start_byte());
                    self.pos = n.start_byte();
                    return Some(u);
                }
                // After an unmatched closing bracket, TypeScript can
                // split a comment opener into two operator tokens.
                // Let the character scan recognize it across nodes.
                if self.st.lang == Some(Lang::TypeScript)
                    && n.kind() == "/"
                    && n.parent().is_some_and(|p| p.is_error())
                    && matches!(self.st.text.char_at(self.pos + 1), Some('/' | '*'))
                {
                    self.stack.clear();
                    continue;
                }
                // An unclosed block comment in C can parse as
                // division followed by a pointer expression. A scan
                // reaching its opener still skips to the buffer end.
                if self.st.lang == Some(Lang::C)
                    && n.kind() == "/"
                    && self.st.text.starts_with_at(self.pos, "/*")
                {
                    let u = Unit::Comment(self.pos, self.hi);
                    self.pos = self.hi;
                    return Some(u);
                }
                if !self.is_unit(n) {
                    if skip
                        && n.start_byte() == self.pos
                        && n.end_byte() <= self.hi
                        && self.balanced(n)
                    {
                        self.pos = n.end_byte();
                        self.advance();
                        return Some(Unit::Skipped(n.start_byte(), n.end_byte()));
                    }
                    self.descend();
                    continue;
                }
                // A string's letter prefix first, then the rest of it.
                if let Some(q) = self.string_prefix_end(n)
                    && self.pos < q
                {
                    let e = q.min(self.hi);
                    let u = Unit::Chars(self.pos, e);
                    self.pos = e;
                    return Some(u);
                }
                if self.st.sgml_text(n) {
                    let (part, kind) = self.sgml_part(n, self.pos, true);
                    let part = part.start..part.end.min(self.hi);
                    let u = sgml_unit(&part, kind, self.pos, true);
                    self.pos = unit_range(u).1;
                    if self.pos >= n.end_byte().min(self.hi) {
                        self.advance();
                    }
                    return Some(u);
                }
                let end = self.unit_end(n).min(self.hi);
                let u = self.unit(n, self.pos, end);
                self.pos = end;
                self.advance();
                return Some(u);
            } else {
                if self.pos <= self.lo {
                    return None;
                }
                let Some(n) = self.current().filter(|n| n.end_byte() > self.lo) else {
                    let u = Unit::Chars(self.lo, self.pos);
                    self.pos = self.lo;
                    return Some(u);
                };
                let end = self.unit_end(n);
                if self.st.lang == Some(Lang::TypeScript)
                    && end <= self.pos
                    && let Some(root) = self.stack.first().map(|l| l.node)
                    && root.has_error()
                    && let Some(start) = self.split_comment_before(root, end)
                {
                    let comment = Unit::Comment(start, self.pos);
                    self.pos = start;
                    self.stack.clear();
                    self.seek(root, start);
                    return Some(comment);
                }
                if end < self.pos {
                    let u = Unit::Chars(end, self.pos);
                    self.pos = end;
                    return Some(u);
                }
                if !self.is_unit(n) {
                    if skip && end == self.pos && n.start_byte() >= self.lo && self.balanced(n) {
                        self.pos = n.start_byte();
                        self.advance();
                        return Some(Unit::Skipped(n.start_byte(), end));
                    }
                    self.descend();
                    continue;
                }
                if self.st.sgml_text(n) {
                    let (part, kind) = self.sgml_part(n, self.pos, false);
                    let part = part.start.max(self.lo)..part.end;
                    let u = sgml_unit(&part, kind, self.pos, false);
                    self.pos = unit_range(u).0;
                    if self.pos <= n.start_byte().max(self.lo) {
                        self.advance();
                    }
                    return Some(u);
                }
                let start = n.start_byte().max(self.lo);
                if let Some(q) = self.string_prefix_end(n) {
                    if self.pos > q {
                        let s = q.max(self.lo);
                        let u = Unit::Atom(s, self.pos);
                        self.pos = s;
                        return Some(u);
                    }
                    let u = Unit::Chars(start, self.pos);
                    self.pos = start;
                    self.advance();
                    return Some(u);
                }
                let u = self.unit(n, start, self.pos);
                self.pos = start;
                self.advance();
                return Some(u);
            }
        }
    }
}

/// One thing the scanner sees: a character, or a whole string or comment.
#[derive(Clone, Copy, Debug)]
pub(super) struct Item {
    pub class: Class,
    pub start: usize,
    pub end: usize,
    /// Preceded by an odd number of escapes (backward only).
    pub quoted: bool,
}

/// The items of a region in one direction from a position.
pub(super) struct Items<'s, 't> {
    st: &'s Structure<'t>,
    units: Units<'s, 't>,
    table: Table,
    forward: bool,
    lo: usize,
    /// The unit being split into characters.
    unit: Option<Unit>,
    /// The characters, and the position they are at.
    chars: ropey::iter::Chars<'t>,
    at: usize,
    peeked: Option<Option<Item>>,
    /// In a backward character scan, comments encountered at newlines.
    comments: Option<Vec<Range<usize>>>,
}

impl<'s, 't> Items<'s, 't> {
    pub(super) fn new(
        st: &'s Structure<'t>,
        region: &Region<'t>,
        pos: usize,
        forward: bool,
    ) -> Self {
        let pos = pos.clamp(region.lo, region.hi);
        let table = match region.kind {
            RegionKind::Plain(table) => table,
            _ => Table::code(st.lang),
        };
        Items {
            st,
            units: Units::new(st, region, pos, forward),
            table,
            forward,
            lo: region.lo,
            unit: None,
            chars: st.text.rope().chars_at(pos),
            at: pos,
            peeked: None,
            comments: None,
        }
    }

    /// Bash mode gives the closing parenthesis of a case pattern
    /// punctuation syntax. It also recognizes the braced form of a
    /// case even while the parser has only an error node. The first
    /// word can be a pattern until a second argument rules it out.
    fn shell_case_close(&self, at: usize) -> bool {
        let t = self.st.text;
        let mut pos = at;
        let mut pattern = false;
        let mut separated = false;
        while pos > self.lo {
            let p = t.prev_char_pos(pos);
            let Some(c) = t.char_at(p) else { break };
            pos = p;
            if c.is_ascii_whitespace() {
                separated |= pattern;
                if c == '\n'
                    && pos > self.lo
                    && let Some(comment) = self.st.comment_at(t.prev_char_pos(pos))
                {
                    pos = comment.start_byte();
                }
            } else if c == ';' && t.char_before(pos) == Some(';') {
                return true;
            } else if separated && c == 'n' && pos > self.lo && t.char_before(pos) == Some('i') {
                // The same pattern syntax applies to the first word
                // after 'in', even in an unfinished for loop.
                return pos == self.lo + 1
                    || t.char_before(pos - 1).is_some_and(char::is_whitespace);
            } else if !separated
                && matches!(c, '"' | '\'' | '}')
                && let Some(tree) = self.st.tree
                && let root = tree.root_node()
                && let Some(word) =
                    crate::up::chain(root, super::treesit::node_at(root, p)).find(|n| {
                        matches!(n.kind(), "string" | "raw_string" | "expansion")
                            && n.end_byte() == p + 1
                    })
            {
                pattern = true;
                pos = word.start_byte();
            } else if c == '{' {
                return pos > self.lo && matches!(t.char_before(pos), Some(' ' | '\t'));
            } else if c == '|' {
                pattern = false;
                separated = false;
            } else if separated || matches!(c, '(' | ')' | ';' | '}') {
                return false;
            } else {
                pattern = true;
            }
        }
        false
    }

    fn class_in(&self, u: Unit, at: usize, c: char) -> Class {
        if matches!(self.st.lang, Some(Lang::Starlark | Lang::Proto)) && matches!(c, '$' | '%') {
            return Class::Word;
        }
        // Inside an HTML string the scan sees the angle brackets
        // in its text. HEEx can also leave tags in a gap of an error
        // node or recover a typed bracket as an attribute name.
        if matches!(self.st.lang, Some(Lang::Heex | Lang::Html | Lang::Mhtml))
            && matches!(u, Unit::Chars(..))
        {
            match c {
                '<' => return Class::Open,
                '>' => return Class::Close,
                _ => {}
            }
        }
        if c == '>' && self.st.sgml_punctuation == Some(at) {
            return Class::Space;
        }
        if c == '#' && self.st.shell_symbol_hash(at) {
            return Class::Word;
        }
        if self.st.lang == Some(Lang::Bash)
            && matches!(c, '@' | '?')
            && self.st.text.char_before(at) == Some('$')
        {
            return Class::Word;
        }
        if self.st.lang == Some(Lang::Make) {
            if c == '#' && self.st.make_symbol_hash(at) {
                return Class::Word;
            }
            if c == '\\' && self.st.text.char_at(at + 1) == Some('\n') {
                return Class::Space;
            }
        }
        if c == ')'
            && self.st.lang == Some(Lang::Bash)
            && self.st.tree.is_some_and(|t| t.root_node().has_error())
            && self.shell_case_close(at)
        {
            return Class::Space;
        }
        match u {
            Unit::Token {
                brackets,
                angle,
                prefix_end,
                ..
            } => {
                let open = matches!(c, '(' | '[' | '{') || (angle && c == '<');
                let close = matches!(c, ')' | ']' | '}') || (angle && c == '>');
                if open || close {
                    return match (brackets, open) {
                        (false, _) => Class::Space,
                        (true, true) => Class::Open,
                        (true, false) => Class::Close,
                    };
                }
                if at < prefix_end {
                    return Class::Prefix;
                }
                match self.table.class(c) {
                    Class::Escape => Class::Space,
                    k => k,
                }
            }
            Unit::TableChars(_, _, table) => table.class(c),
            Unit::AngleChars(..) => match c {
                '<' if matches!(self.st.lang, Some(Lang::Html | Lang::Heex))
                    && self.st.text.starts_with_at(at, "<!--") =>
                {
                    Class::Space
                }
                '>' if self.st.sgml_comment_close(at) => Class::Space,
                '<' => Class::Open,
                '>' => Class::Close,
                _ => self.table.class(c),
            },
            _ => self.table.class(c),
        }
    }

    /// Whether the character at `p`, which the iterator has just gone back
    /// over, follows an odd number of escapes.
    fn quoted(&mut self, p: usize, escapes: bool) -> bool {
        if !escapes || p <= self.lo {
            return false;
        }
        if self.st.lang == Some(Lang::Make) && self.st.text.char_at(p) == Some('\n') {
            // Both characters of a continued line break are punctuation.
            return false;
        }
        let before = self.chars.prev();
        if before.is_some() {
            self.chars.next();
        }
        if before != Some('\\') {
            return false;
        }
        let n = self
            .st
            .text
            .chars_before(p)
            .take_while(|&(q, c)| q >= self.lo && c == '\\')
            .count();
        n % 2 == 1
    }

    /// Move the characters to `p`.
    fn seek(&mut self, p: usize) {
        if self.at != p {
            self.chars = self.st.text.rope().chars_at(p);
            self.at = p;
        }
    }

    /// A backward scan skips comments only when entering a line from
    /// its newline. Check the line first, and only if it has a possible
    /// delimiter, scan once from the buffer start to exclude quoted
    /// delimiters. Consume those ranges in reverse as the scan proceeds.
    fn comment_before_newline(&mut self) -> Option<usize> {
        // Scanning the characters of a shell heredoc, a hash at a
        // word boundary has comment syntax even without a node.
        if self.st.lang == Some(Lang::Bash) {
            return self
                .st
                .text
                .chars_from(self.st.text.bol(self.at).max(self.lo))
                .take_while(|&(p, _)| p < self.at)
                .find_map(|(p, c)| (c == '#' && !self.st.shell_symbol_hash(p)).then_some(p));
        }
        if self.st.hcl_recovery() {
            // From a newline the backward scan can identify a
            // comment without the earlier string context if quotes
            // pair up between its opener and the newline.
            let t = self.st.text;
            let from = t.line_beginning(self.at).max(self.lo);
            if let Some((Context::Comment, r)) = self.st.hcl_literal_from(from, self.at)
                && r.end == self.at
                && !t
                    .chars_from(r.start)
                    .take_while(|&(p, _)| p < self.at)
                    .filter(|&(p, ch)| {
                        ch == '"'
                            && t.chars_before(p).take_while(|&(_, c)| c == '\\').count() % 2 == 0
                    })
                    .fold(false, |odd, _| !odd)
            {
                return Some(r.start);
            }
            if t.chars_from(from)
                .take_while(|&(p, _)| p < self.at)
                .any(|(_, c)| matches!(c, '#' | '/'))
                && let Some((Context::Comment, r)) = self.st.hcl_literal(self.at)
                && r.end == self.at
            {
                return Some(r.start);
            }
            return None;
        }
        if self.st.lang == Some(Lang::JavaScript) {
            // Coming from the next line, skip the whole // comment,
            // even if its text contains an unmatched quote.
            let start = self
                .st
                .comment_at(self.st.text.prev_char_pos(self.at))?
                .start_byte();
            return self.st.text.starts_with_at(start, "//").then_some(start);
        }
        if matches!(
            self.st.lang,
            Some(Lang::Elixir | Lang::Sql | Lang::Hcl | Lang::Terraform)
        ) {
            let comment = self.st.comment_at(self.at.checked_sub(1)?)?;
            if self.st.lang == Some(Lang::Sql)
                && !self.st.text.starts_with_at(comment.start_byte(), "--")
            {
                return None;
            }
            return Some(comment.start_byte());
        }
        // In damaged JSON an apparent line comment can be inside a
        // multiline string. From the newline the scanner skips it if
        // its quotes pair up. An unmatched quote needs earlier context.
        if self.st.lang == Some(Lang::Json)
            && let Some(comment) = self.st.comment_at(self.st.text.prev_char_pos(self.at))
            && self.st.text.starts_with_at(comment.start_byte(), "//")
            && self
                .st
                .open_quote_in(comment.start_byte()..self.at, "\"")
                .is_none()
        {
            return Some(comment.start_byte());
        }
        let delim = self.st.line_comment_delimiter().or_else(|| {
            matches!(self.st.lang, Some(Lang::Php | Lang::Json | Lang::Go)).then_some("//")
        })?;
        if matches!(
            self.st.lang,
            Some(Lang::Make | Lang::Cmake | Lang::Starlark)
        ) && let Ok(start) = self.st.hash_comment_on_line(self.at)
        {
            return start;
        }
        let t = self.st.text;
        if self.comments.is_none()
            && !t
                .chars_before(self.at)
                .take_while(|&(p, c)| p >= self.lo && (c != '\n' || self.st.continued_newline(p)))
                .any(|(p, c)| c == char::from(delim.as_bytes()[0]) && t.starts_with_at(p, delim))
        {
            return None;
        }
        let comments = self.comments.get_or_insert_with(|| {
            self.st
                .line_comments(self.at, delim)
                .filter(|r| r.end >= self.lo)
                .collect()
        });
        while comments.last().is_some_and(|r| r.end > self.at) {
            comments.pop();
        }
        let r = comments.last()?;
        (r.end == self.at).then_some(r.start)
    }

    /// Comments the character scanner recognizes outside a parsed
    /// token, including a second opener inside a comment.
    fn slash_comments(&self) -> bool {
        matches!(
            self.st.lang,
            Some(
                Lang::Php
                    | Lang::Json
                    | Lang::Go
                    | Lang::Cpp
                    | Lang::C
                    | Lang::CSharp
                    | Lang::Java
                    | Lang::TypeScript
                    | Lang::JavaScript
                    | Lang::Hcl
                    | Lang::Terraform
                    | Lang::Rust
            )
        )
    }

    /// YAML and TOML strings and Markdown code spans are paired from the
    /// current scan position. In code the text of a comment or a
    /// damaged declaration can also contain quoted sexps.
    fn quoted_atom(&mut self, delim: char, start: usize, end: usize) -> Option<Item> {
        let unclosed_is_error = match self.st.lang {
            // Quotes in a shell comment pair from the scan origin.
            Some(Lang::Bash)
                if self
                    .st
                    .comment_at(self.at - usize::from(self.forward))
                    .is_some() =>
            {
                true
            }
            Some(Lang::Markdown) if delim == '`' => true,
            Some(Lang::Hcl | Lang::Terraform | Lang::Json | Lang::Starlark) if delim == '"' => true,
            Some(Lang::Cmake) if self.st.major_mode && delim == '"' => true,
            Some(Lang::Make | Lang::Php | Lang::Ruby) => true,
            Some(Lang::Sql) if delim == '\'' => true,
            Some(Lang::Go | Lang::C | Lang::CSharp | Lang::Css | Lang::Mhtml | Lang::Java)
                if delim != '`' =>
            {
                true
            }
            Some(Lang::JavaScript | Lang::TypeScript) => true,
            Some(
                Lang::Dockerfile
                | Lang::GoMod
                | Lang::GoWork
                | Lang::Proto
                | Lang::Elixir
                | Lang::Rust,
            ) if delim == '"' => true,
            Some(Lang::Toml | Lang::Yaml | Lang::Html) if delim != '`' => true,
            Some(Lang::Python) if self.st.treesit && delim != '`' => true,
            _ => return None,
        };
        let t = self.st.text;
        // The two innermost quotes of a triple-quoted Python string
        // are string fences. A fence pairs with another fence. The
        // outer quotes retain their usual single-character syntax.
        let fence = |p: usize| {
            if self.st.lang != Some(Lang::Python) {
                return false;
            }
            let Some(tree) = self.st.tree else {
                return false;
            };
            let leaf = super::treesit::node_at(tree.root_node(), p);
            if leaf.end_byte() - leaf.start_byte() < 3 {
                return false;
            }
            let start = match leaf.kind() {
                "string_start" if leaf.end_byte() == p + 1 => p - 2,
                "string_end" if leaf.start_byte() == p => p,
                _ => return false,
            };
            t.char_at(start) == t.char_at(start + 1) && t.char_at(start) == t.char_at(start + 2)
        };
        let opening = fence(self.at - usize::from(self.forward));
        // In these modes the forward scan consumes escapes from point.
        // A backslash before point cannot quote the first character.
        let lo = if matches!(
            self.st.lang,
            Some(Lang::Cmake | Lang::Json | Lang::Starlark | Lang::Proto)
        ) {
            start
        } else {
            0
        };
        let quote = |&(p, c): &(usize, char)| {
            (c == delim || (opening && matches!(c, '\'' | '"')))
                && fence(p) == opening
                && (matches!(self.st.lang, Some(Lang::Sql | Lang::Html))
                    || (delim == '`' && self.st.lang == Some(Lang::Markdown))
                    || t.chars_before(p)
                        .take_while(|&(q, c)| q >= lo && c == '\\')
                        .count()
                        % 2
                        == 0)
        };
        // The scanner consumes an escaped character along with
        // its backslash, so do not open a string at that character.
        if self.forward
            && matches!(
                self.st.lang,
                Some(
                    Lang::Toml
                        | Lang::Yaml
                        | Lang::Json
                        | Lang::Starlark
                        | Lang::Cmake
                        | Lang::Dockerfile
                        | Lang::GoMod
                        | Lang::GoWork
                        | Lang::Proto
                        | Lang::Hcl
                        | Lang::Terraform
                        | Lang::Make
                        | Lang::Php
                        | Lang::Ruby
                        | Lang::Elixir
                )
            )
            && !quote(&(self.at - 1, delim))
        {
            return None;
        }
        let pair = if self.forward {
            t.chars_from(self.at)
                .take_while(|&(p, _)| p < end)
                .find(quote)
                .map(|(p, _)| (self.at - 1, p + 1))
        } else {
            t.chars_before(self.at)
                .take_while(|&(p, _)| p >= start)
                .find(quote)
                .map(|(p, _)| (p, self.at + 1))
        };
        let Some((start, end)) = pair else {
            let pos = self.at - usize::from(self.forward);
            return unclosed_is_error.then_some(Item {
                class: Class::Unclosed,
                start: pos,
                end: pos + 1,
                quoted: false,
            });
        };
        self.seek(if self.forward { end } else { start });
        Some(Item {
            class: Class::Atom,
            start,
            end,
            quoted: false,
        })
    }
}

impl Items<'_, '_> {
    /// The next item without taking it.
    pub(super) fn peek(&mut self) -> Option<Item> {
        if self.peeked.is_none() {
            self.peeked = Some(self.next_item(false));
        }
        self.peeked.flatten()
    }

    /// The next item. With `skip`, a whole node whose brackets balance may
    /// be one item, which a scan inside a list can pass over.
    pub(super) fn next_item(&mut self, skip: bool) -> Option<Item> {
        if let Some(it) = self.peeked.take() {
            return it;
        }
        loop {
            if let Some(u) = self.unit {
                let (start, end) = match u {
                    Unit::Chars(s, e)
                    | Unit::TableChars(s, e, _)
                    | Unit::AngleChars(s, e)
                    | Unit::Token {
                        start: s, end: e, ..
                    } => (s, e),
                    _ => unreachable!(),
                };
                if self.forward && self.at < end {
                    let c = self.chars.next().expect("inside the text");
                    let at = self.at;
                    self.at += c.len_utf8();
                    // A character scan can encounter a block comment
                    // without its own node, even within another comment.
                    if c == '/'
                        && (self.slash_comments()
                            || matches!(self.st.lang, Some(Lang::Sql | Lang::Css)))
                        && matches!(u, Unit::Chars(..))
                        && at + 2 <= end
                        && self.st.text.starts_with_at(at, "/*")
                    {
                        let stop = self
                            .st
                            .text
                            .chars_from(at + 2)
                            .take_while(|&(p, _)| p + 2 <= end)
                            .find(|&(p, c)| c == '*' && self.st.text.starts_with_at(p, "*/"))
                            .map_or(end, |(p, _)| p + 2);
                        self.seek(stop);
                        return Some(Item {
                            class: Class::Space,
                            start: at,
                            end: stop,
                            quoted: false,
                        });
                    }
                    // An escape consumes the next character. An
                    // opener right at the start of the scan always counts.
                    if (matches!(c, '#' | '/') || (c == '-' && self.st.lang == Some(Lang::Sql)))
                        && let Some(delim) = self
                            .st
                            .line_comment_delimiter()
                            .or_else(|| {
                                (c == '#'
                                    && (matches!(self.st.lang, Some(Lang::Hcl | Lang::Terraform))
                                        || self.st.lang == Some(Lang::Bash)
                                            && !self.st.shell_symbol_hash(at)))
                                .then_some("#")
                            })
                            .or_else(|| self.slash_comments().then_some("//"))
                            .or_else(|| (self.st.lang == Some(Lang::Sql)).then_some("--"))
                            .or_else(|| {
                                (self.st.lang == Some(Lang::Elixir)
                                    || (self.st.lang == Some(Lang::Ruby)
                                        && matches!(u, Unit::Chars(..))))
                                .then_some("#")
                            })
                        && at + delim.len() <= end
                        && self.st.text.starts_with_at(at, delim)
                        && !self.st.make_symbol_hash(at)
                        && (self.st.lang == Some(Lang::Sql)
                            || self
                                .st
                                .text
                                .chars_before(at)
                                .take_while(|&(p, c)| p >= start && c == '\\')
                                .count()
                                % 2
                                == 0)
                    {
                        self.seek(self.st.line_comment_end(at, end));
                        return Some(Item {
                            class: Class::Space,
                            start: at,
                            end: self.at,
                            quoted: false,
                        });
                    }
                    if matches!(c, '"' | '\'' | '`')
                        && matches!(
                            u,
                            Unit::Chars(..) | Unit::TableChars(_, _, Table::Code { .. })
                        )
                        && let Some(atom) = self.quoted_atom(c, start, end)
                    {
                        return Some(atom);
                    }
                    return Some(Item {
                        class: self.class_in(u, at, c),
                        start: at,
                        end: self.at,
                        quoted: false,
                    });
                }
                if !self.forward && self.at > start {
                    let c = self.chars.prev().expect("inside the text");
                    let end = self.at;
                    self.at -= c.len_utf8();
                    let mut quoted = match u {
                        Unit::Chars(..) => self.quoted(self.at, self.table.escapes()),
                        Unit::TableChars(_, _, table) => self.quoted(self.at, table.escapes()),
                        _ => false,
                    };
                    // A backslash at the end of a JSON line comment
                    // belongs to the comment, not to the newline.
                    if c == '\n'
                        && (!quoted || self.st.lang == Some(Lang::Json))
                        && let Some(p) = self.comment_before_newline()
                    {
                        self.seek(p.max(start));
                        quoted = false;
                    }
                    if c == '/'
                        && !quoted
                        && (self.slash_comments()
                            || matches!(self.st.lang, Some(Lang::Sql | Lang::Css)))
                        && matches!(u, Unit::Chars(..))
                        && end >= start + 4
                        && self.st.text.char_before(self.at) == Some('*')
                        && let Some((p, _)) = self
                            .st
                            .text
                            .chars_before(self.at - 1)
                            .take_while(|&(p, _)| p >= start)
                            .find(|&(p, c)| c == '/' && self.st.text.starts_with_at(p, "/*"))
                    {
                        self.seek(p);
                        return Some(Item {
                            class: Class::Space,
                            start: p,
                            end,
                            quoted: false,
                        });
                    }
                    if matches!(c, '"' | '\'' | '`')
                        && !quoted
                        && matches!(
                            u,
                            Unit::Chars(..) | Unit::TableChars(_, _, Table::Code { .. })
                        )
                        && let Some(atom) = self.quoted_atom(c, start, end)
                    {
                        return Some(atom);
                    }
                    return Some(Item {
                        class: self.class_in(u, self.at, c),
                        start: self.at,
                        end,
                        quoted,
                    });
                }
                self.unit = None;
            }
            let u = self.units.next_unit(skip && self.unit.is_none())?;
            match u {
                Unit::Atom(s, e)
                | Unit::Comment(s, e)
                | Unit::Skipped(s, e)
                | Unit::Unclosed(s, e)
                | Unit::Wall(s, e) => {
                    // A wall is the bracket that ends the list a scan is
                    // in, whichever way it goes.
                    let class = match u {
                        Unit::Atom(..) => Class::Atom,
                        Unit::Unclosed(..) if self.st.lang == Some(Lang::Bash) => Class::Unclosed,
                        // A backward scan can leave a string via its
                        // opening quote. Inside an HTML comment neither
                        // a quote nor a declaration opens a list.
                        Unit::Wall(..) | Unit::Unclosed(..) if self.st.lang == Some(Lang::Html) => {
                            let opener = match u {
                                Unit::Wall(..) => self.st.text.byte_at(s) != Some(b'<'),
                                _ => self.st.text.byte_at(s) == Some(b'<'),
                            };
                            if !self.forward && opener && self.st.comment_at(s).is_none() {
                                Class::Open
                            } else {
                                Class::Unclosed
                            }
                        }
                        Unit::Unclosed(..) | Unit::Wall(..) if self.forward => Class::Close,
                        Unit::Unclosed(..) | Unit::Wall(..) => Class::Open,
                        _ => Class::Space,
                    };
                    return Some(Item {
                        class,
                        start: s,
                        end: e,
                        quoted: false,
                    });
                }
                Unit::Chars(s, e)
                | Unit::TableChars(s, e, _)
                | Unit::AngleChars(s, e)
                | Unit::Token {
                    start: s, end: e, ..
                } => {
                    self.seek(if self.forward { s } else { e });
                    self.unit = Some(u);
                }
            }
        }
    }
}

impl Iterator for Items<'_, '_> {
    type Item = Item;

    fn next(&mut self) -> Option<Item> {
        self.next_item(false)
    }
}
