//! Indentation (design §15.5): the column a line should be indented to,
//! computed from the syntax tree. The editor does the buffer edits
//! (`indent-for-tab-command`, electric indentation, `indent-region`); this
//! module only computes columns.
//!
//! Each language has one of the strategies of [`IndentStrategy`]:
//!
//! - rule tables (`rules`), written for noel from each grammar's node
//!   types and checked against canonical formatters and real-world corpora;
//! - generic nesting (`generic`), retained as the fallback for code that
//!   doesn't parse and for non-recipe lines in Makefiles;
//! - cycling (`cycle`) for Python and Starlark;
//! - recipe tabs for Makefiles (`make`);
//! - recipes that keep their lines' indentation for justfiles (`just`);
//! - `zig fmt`'s scopes for Zig (`zig`), counted as its renderer counts
//!   them.

mod bash;
mod c_common;
mod clojure;
mod cmake;
mod cpp;
mod csharp;
mod css;
mod cue;
mod cycle;
mod dart;
mod dockerfile;
mod erlang;
mod fish;
mod generic;
mod gleam;
mod glsl;
mod go;
mod gomod;
mod gowork;
mod graphql;
mod haskell;
mod hcl;
mod html;
mod java;
mod js;
mod json;
mod just;
mod kotlin;
mod latex;
mod lua;
mod make;
mod mhtml;
mod nix;
mod nu;
mod ocaml;
mod odin;
mod php;
mod prisma;
mod proto;
mod query;
mod rego;
mod rules;
mod rust;
mod scala;
mod scripts;
mod scss;
mod swift;
mod textproto;
mod toml;
mod typst;
mod wgsl;
mod xml;
mod zig;

use noel_text::Text;
use tree_sitter::{Node, Tree};

use crate::{IndentStrategy, Lang, MhtmlTrees};

/// What `indent_line` needs besides the text and tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndentOptions {
    /// Use the selected major mode's indentation commands, which can
    /// differ from the language formatter's conventions.
    pub major_mode: bool,
    /// Electric RET at the end of a line being typed at the end of
    /// the buffer. Lua can indent an as-yet unclosed block there.
    pub typing_newline: bool,
    /// TAB immediately before a closing delimiter in Python.
    pub python_before_closer: bool,
    /// Columns per level (`indent-offset`).
    pub offset: usize,
    /// The buffer's `tab-width`, for the columns of tabs.
    pub tab_width: usize,
    /// `c-ts-mode-indent-style`, for C++.
    pub style: CStyle,
    /// `lua-ts-indent-continuation-lines`, for Lua: whether a line that
    /// continues an expression is a level in.
    pub continuation_lines: bool,
    /// `mhtml-ts-mode-tag-relative-indent`, for MHTML: how `<script>` and
    /// `<style>` bodies indent relative to their opening tag.
    pub tag_relative_indent: TagRelativeIndent,
    /// `mhtml-ts-js-css-indent-offset`, for MHTML: extra indentation of
    /// `<script>` and `<style>` bodies relative to the opening tag when
    /// `tag_relative_indent` is [`TagRelativeIndent::True`].
    pub mhtml_js_css_offset: usize,
    /// For MHTML: JavaScript's `indent-offset`, for a `<script>`'s lines
    /// (Emacs's `js-indent-level`).
    pub js_offset: usize,
    /// For MHTML: CSS's `indent-offset`, for a `<style>`'s lines (Emacs's
    /// `css-indent-offset`).
    pub css_offset: usize,
}

/// How `<script>` and `<style>` bodies indent relative to their tag in
/// `mhtml-ts-mode` (`mhtml-ts-mode-tag-relative-indent`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TagRelativeIndent {
    /// Indented by `mhtml-ts-js-css-indent-offset` past the tag.
    #[default]
    True,
    /// Aligned directly under the tag (0 extra columns).
    Nil,
    /// Started at column 0 regardless of the tag's column.
    Ignore,
}

impl TagRelativeIndent {
    /// The setting's values.
    pub const NAMES: &'static [&'static str] = &["t", "nil", "ignore"];

    pub fn from_name(name: &str) -> Option<TagRelativeIndent> {
        Some(match name {
            "t" => TagRelativeIndent::True,
            "nil" => TagRelativeIndent::Nil,
            "ignore" => TagRelativeIndent::Ignore,
            _ => return None,
        })
    }
}

/// c-ts-mode's indentation styles (`c-ts-mode-indent-style`). They
/// differ in where a label goes and, for BSD, a block's braces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CStyle {
    #[default]
    Gnu,
    KAndR,
    Linux,
    Bsd,
}

impl CStyle {
    /// The styles' names, as `c-ts-mode-set-style` offers them.
    pub const NAMES: &'static [&'static str] = &["gnu", "k&r", "linux", "bsd"];

    pub fn from_name(name: &str) -> Option<CStyle> {
        Some(match name {
            "gnu" => CStyle::Gnu,
            "k&r" => CStyle::KAndR,
            "linux" => CStyle::Linux,
            "bsd" => CStyle::Bsd,
            _ => return None,
        })
    }
}

impl IndentOptions {
    /// Interactive indentation, including the author's package modes.
    pub fn for_mode(lang: Lang, tab_width: usize) -> IndentOptions {
        IndentOptions {
            major_mode: true,
            ..Self::new(lang, tab_width)
        }
    }

    /// The options for `lang` in a buffer whose `tab-width` is
    /// `tab_width`: the language's `indent-offset`, or one tab per level
    /// for a language indented with tabs (Go, Makefile).
    pub fn new(lang: Lang, tab_width: usize) -> IndentOptions {
        IndentOptions {
            major_mode: false,
            typing_newline: false,
            python_before_closer: false,
            offset: lang.info().indent_offset,
            tab_width,
            style: CStyle::default(),
            continuation_lines: true,
            tag_relative_indent: TagRelativeIndent::default(),
            mhtml_js_css_offset: 2,
            js_offset: Lang::JavaScript.info().indent_offset,
            css_offset: Lang::Css.info().indent_offset,
        }
    }
}

/// How to indent a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Indentation {
    /// Indent the line to this column.
    Column(usize),
    /// Indent to the fallback column and report the mode's diagnostic.
    Warning(usize, String),
    /// Candidate columns, best first (YAML, Python, Starlark). The first
    /// `TAB` goes to the first; repeated `TAB` goes to the one after the
    /// line's column, wrapping around. `indent-region` keeps a line whose
    /// column is a candidate, as the round-trip tests assume.
    Cycle(Vec<usize>),
    /// Leave the line alone: it is inside a multi-line string, raw string,
    /// block comment or heredoc.
    Keep,
    /// A Makefile recipe line: `TAB` inserts a tab.
    Tab,
    /// No engine (text-like languages): the editor runs `indent-relative`.
    Relative,
    /// The Emacs mode's indentation signals an error for the line, and
    /// leaves it: the error's message.
    Error(String),
}

/// The indentation for `line` (0-based) of `text`, whose syntax tree is
/// `tree` (up to date with `text`).
///
/// The line may be empty or whitespace-only, as after `RET`: then the
/// result is for what the user is about to type there, from the nodes
/// around the line's position.
pub fn indent_line(
    lang: Lang,
    tree: &Tree,
    text: &Text,
    line: usize,
    opts: &IndentOptions,
) -> Indentation {
    indent_line_in_region(lang, tree, None, text, line, opts, Batch::Moved(&[]))
}

/// How many lines treesit's `indent-region` works out before it changes
/// any of them.
pub const REGION_BATCH: usize = 400;

/// How far `indent-region` has got with the batch of [`REGION_BATCH`]
/// lines that a line is in, in one of the two ways there are to go
/// through a batch.
#[derive(Clone, Copy, Debug)]
pub enum Batch<'a> {
    /// The lines reindented so far, each with the column it had: the
    /// text and the tree have them where they are now.
    Moved(&'a [(usize, usize)]),
    /// The lines worked out so far, in order, each with the column it is
    /// going to have: the text and the tree are as they were, and no
    /// line is changed until the batch is worked out.
    Planned(&'a [(usize, usize)]),
}

/// [`indent_line`] for a line `indent-region` has come to. Emacs's
/// tree-sitter modes work out [`REGION_BATCH`] lines at a time and then
/// indent them, so a rule that goes by another line's column sees the
/// one it had before the batch, where a rule that is a place and an
/// offset from it has the place where the lines before have put it.
/// `batch` has the lines of the batch done so far.
///
/// `mhtml` has the embedded trees of an `mhtml-ts-mode` buffer
/// (`SyntaxState::mhtml_trees`). Without them a line in a `<script>` or a
/// `<style>` has all of the buffer's embedded code parsed for it.
pub fn indent_line_in_region(
    lang: Lang,
    tree: &Tree,
    mhtml: Option<&MhtmlTrees>,
    text: &Text,
    line: usize,
    opts: &IndentOptions,
    batch: Batch,
) -> Indentation {
    if line >= text.line_count() {
        return Indentation::Column(0);
    }
    let mut cx = Cx::new(lang, tree, text, line, *opts);
    cx.batch = batch;
    if matches!(lang, Lang::Heex | Lang::Vue | Lang::Svelte | Lang::Astro)
        && let Some(ind) = mhtml::template_indent(tree, &cx, mhtml)
    {
        return ind;
    }
    match lang.info().indent {
        IndentStrategy::None => Indentation::Relative,
        IndentStrategy::Rules => match lang {
            Lang::Bash => bash::indent(&cx),
            Lang::Go => go::indent(&cx),
            Lang::Rust => rust::indent(&cx),
            Lang::JavaScript | Lang::TypeScript | Lang::Tsx => js::indent(&cx),
            Lang::Json => json::indent(&cx),
            Lang::Hcl | Lang::Terraform => hcl::indent(&cx, tree),
            Lang::Proto => proto::indent(&cx),
            Lang::Toml => toml::indent(&cx),
            Lang::Dockerfile => dockerfile::indent(&cx),
            Lang::GoMod if opts.major_mode => gomod::mode_indent(
                &cx,
                tree,
                &["exclude", "module", "replace", "require", "retract"],
            ),
            Lang::GoWork if opts.major_mode => gomod::mode_indent(&cx, tree, &["replace", "use"]),
            Lang::GoMod => gomod::indent(&cx),
            Lang::GoWork => gowork::indent(&cx),
            Lang::TextProto => textproto::indent(&cx),
            Lang::C => cpp::indent(&cx),
            Lang::Cpp => cpp::indent(&cx),
            Lang::Java => rules::indent(&cx, &java::TABLE),
            Lang::Cmake => cmake::indent(&cx),
            Lang::Lua => lua::indent(&cx),
            Lang::CSharp => csharp::indent(&cx),
            Lang::Css => css::indent(&cx),
            Lang::Html => html::indent(&cx),
            Lang::Mhtml | Lang::Vue | Lang::Svelte | Lang::Astro => mhtml::indent(tree, &cx, mhtml),
            Lang::Erb => mhtml::erb(tree, &cx, mhtml),
            Lang::Query => query::indent(&cx),
            Lang::Ruby | Lang::Elixir | Lang::Heex => scripts::indent(&cx),
            Lang::Php => scripts::php(tree, &cx, mhtml),
            Lang::Swift => swift::indent(&cx),
            Lang::Zig => zig::indent(&cx),
            Lang::Kotlin => rules::indent(&cx, &kotlin::TABLE),
            Lang::Nix => nix::indent(&cx),
            Lang::Dart => dart::indent(&cx),
            Lang::Scala => scala::indent(&cx),
            Lang::Xml => xml::indent(&cx),
            Lang::Graphql => graphql::indent(&cx),
            Lang::Scss => scss::indent(&cx),
            Lang::Prisma => prisma::indent(&cx),
            Lang::Latex => latex::indent(&cx),
            Lang::Typst => typst::indent(&cx),
            Lang::Haskell => haskell::indent(&cx),
            Lang::Ocaml | Lang::OcamlInterface => ocaml::indent(&cx),
            Lang::Clojure => clojure::indent(&cx),
            Lang::Erlang => erlang::indent(&cx),
            Lang::Gleam => gleam::indent(&cx),
            Lang::Fish => fish::indent(&cx),
            Lang::Nu => nu::indent(&cx),
            Lang::Odin => odin::indent(&cx),
            Lang::Glsl => glsl::indent(&cx),
            Lang::Wgsl => wgsl::indent(&cx),
            Lang::Cue => cue::indent(&cx),
            Lang::Rego => rego::indent(&cx),
            _ => generic::indent(&cx, generic::nesting_for(lang)),
        },
        IndentStrategy::Generic => generic::indent(&cx, generic::nesting_for(lang)),
        // bazel-mode inherits indent-relative. The language formatter
        // can still suggest Python-style levels for standalone Starlark.
        IndentStrategy::Cycling if lang == Lang::Starlark && opts.major_mode => {
            Indentation::Relative
        }
        IndentStrategy::Cycling => cycle::python(&cx),
        IndentStrategy::Makefile => make::indent(&cx),
        IndentStrategy::Justfile => just::indent(&cx),
    }
}

/// Whether typing `c`, which ends just before `pos`, reindents the line
/// (`electric-indent-mode`): `c` is one of the language's electric
/// characters. python-mode sets `electric-indent-inhibit` and reindents
/// only a line that starts with `else`, `elif`, `except` or `finally`,
/// when a colon ends it.
pub fn electric(lang: Lang, text: &Text, pos: usize, c: char) -> bool {
    if lang == Lang::Ruby
        && let Some(before) = pos.checked_sub(c.len_utf8())
    {
        // A leading closer or method-chain dot, or an insertion
        // directly in front of it, can change the indentation.
        let punctuation = |c| matches!(c, '.' | ')' | '}' | ']');
        if punctuation(c) || text.char_at(pos).is_some_and(punctuation) {
            return skip_blanks(text, text.bol(pos)) == before;
        }
        // A completed keyword can outdent. Typing one more character
        // turns it back into an ordinary identifier.
        if c.is_ascii_lowercase() || matches!(c, '_' | '!' | '?' | ':') {
            let start = skip_blanks(text, text.bol(pos));
            return [
                "end", "else", "elsif", "in", "when", "ensure", "rescue", "then",
            ]
            .iter()
            .any(|word| {
                let end = start + word.len();
                (end == pos || end == before)
                    && text.slice_string(start..end).eq_ignore_ascii_case(word)
            });
        }
    }
    if c == '\n' || !lang.info().electric.contains(c) {
        return false;
    }
    match lang {
        Lang::Python => cycle::electric_colon(text, pos),
        _ => true,
    }
}

/// Whether python-mode's `indent-region` leaves `line` (0-based) alone:
/// a line after a blank one, or after a comment unless it is one too, and
/// one that starts, closes or ends a block (`if`, `else`, `return`).
pub fn region_skips(lang: Lang, text: &Text, line: usize) -> bool {
    const KEYWORDS: &[&str] = &[
        "def", "class", "if", "elif", "else", "try", "except", "finally", "for", "while", "with",
        "match", "case", "async", "break", "continue", "pass", "raise", "return",
    ];
    if lang != Lang::Python || line >= text.line_count() {
        return false;
    }
    let first = |l: usize| {
        let start = skip_blanks(text, text.line_start(l));
        (start, text.line_end(l))
    };
    let (start, end) = first(line);
    let comment = text.byte_at(start) == Some(b'#');
    if line > 0 {
        let (p, pend) = first(line - 1);
        if p == pend || (text.byte_at(p) == Some(b'#') && !comment) {
            return true;
        }
    }
    let mut word_end = start;
    while word_end < end
        && text
            .byte_at(word_end)
            .is_some_and(|b| b == b'_' || b.is_ascii_alphanumeric())
    {
        word_end += 1;
    }
    let word = text.slice_string(start..word_end);
    KEYWORDS.contains(&word.as_str())
        && (word != "async"
            || ["def", "for", "with"]
                .iter()
                .any(|k| text.slice_string(word_end..end).trim_start().starts_with(k)))
}

/// For a Python line (0-based) that starts with `else`, `elif`, `except`
/// or `finally`, the start of the block it closes at its current column,
/// which python-mode names in a "Closes ..." message.
pub fn closed_block(tree: &Tree, text: &Text, line: usize, opts: &IndentOptions) -> Option<usize> {
    if line >= text.line_count() {
        return None;
    }
    cycle::closed_block(&Cx::new(Lang::Python, tree, text, line, *opts))
}

/// How many of the root's children before a line its indentation looks
/// at, at most.
pub(crate) const ROOT_LOOKBACK: usize = 256;

/// The line being indented, and ways to look at the text around it.
pub(crate) struct Cx<'a> {
    pub lang: Lang,
    pub text: &'a Text,
    pub root: Node<'a>,
    pub opts: IndentOptions,
    pub line: usize,
    /// The start of the line.
    pub start: usize,
    /// The first non-blank character of the line, or its end if it is
    /// blank.
    pub bol: usize,
    pub blank: bool,
    /// What `indent-region` has done of the line's batch
    /// ([`indent_line_in_region`]).
    pub batch: Batch<'a>,
}

impl<'a> Cx<'a> {
    pub(crate) fn new(
        lang: Lang,
        tree: &'a Tree,
        text: &'a Text,
        line: usize,
        opts: IndentOptions,
    ) -> Cx<'a> {
        let start = text.line_start(line);
        let bol = skip_blanks(text, start);
        let blank = bol == text.line_end(line);
        Cx {
            lang,
            text,
            root: tree.root_node(),
            opts,
            line,
            start,
            bol,
            blank,
            batch: Batch::Moved(&[]),
        }
    }

    /// The indentation `line` had when `indent-region` started its
    /// batch: its own, unless the batch has reindented it.
    pub fn indent_before(&self, line: usize) -> usize {
        match self.batch {
            Batch::Moved(moved) => moved
                .iter()
                .find(|(l, _)| *l == line)
                .map_or_else(|| self.line_indent(line), |&(_, col)| col),
            Batch::Planned(_) => {
                let start = self.text.line_start(line);
                self.column_from(start, 0, skip_blanks(self.text, start))
            }
        }
    }

    /// The column a line of the batch is going to be indented to, if it
    /// has been worked out and the text doesn't have it there yet.
    fn planned(&self, line: usize) -> Option<usize> {
        let Batch::Planned(planned) = self.batch else {
            return None;
        };
        let i = planned.binary_search_by_key(&line, |&(l, _)| l).ok()?;
        Some(planned[i].1)
    }

    /// The column of `pos`, counted from `from` on its line, which is at
    /// column `col`.
    fn column_from(&self, from: usize, mut col: usize, pos: usize) -> usize {
        let tw = self.opts.tab_width.max(1);
        for (p, c) in self.text.chars_from(from) {
            if p >= pos {
                break;
            }
            col = if c == '\t' {
                (col / tw + 1) * tw
            } else {
                col + 1
            };
        }
        col
    }

    /// The children of `node` that start before `pos`, in order. Of the
    /// root's, which a large file has thousands of, only the last
    /// [`ROOT_LOOKBACK`]: code further up doesn't change how a line
    /// indents, and there is no bracket around the root to miss.
    pub fn kids_before(&self, node: Node<'a>, pos: usize) -> Vec<Node<'a>> {
        if node.id() != self.root.id() {
            let mut kids: Vec<Node<'a>> = children(node).collect();
            kids.truncate(kids.partition_point(|c| c.start_byte() < pos));
            return kids;
        }
        let mut c = node.walk();
        if c.goto_first_child_for_byte(pos).is_none() && !c.goto_last_child() {
            return Vec::new();
        }
        let mut kids = Vec::new();
        if c.node().start_byte() < pos {
            kids.push(c.node());
        }
        while kids.len() < ROOT_LOOKBACK && c.goto_previous_sibling() {
            kids.push(c.node());
        }
        kids.reverse();
        kids
    }

    /// The display column of `pos`, with tabs expanded: where it is, or
    /// on a line of the batch that has been worked out, where it will
    /// be.
    pub fn column(&self, pos: usize) -> usize {
        let bol = self.text.bol(pos);
        if let Batch::Planned(planned) = self.batch
            && !planned.is_empty()
            && let Some(indent) = self.planned(self.text.line_of(bol))
        {
            let text = skip_blanks(self.text, bol);
            if pos >= text {
                return self.column_from(text, indent, pos);
            }
            return self.column_from(bol, 0, pos).min(indent);
        }
        self.column_from(bol, 0, pos)
    }

    /// The indentation of the line containing `pos`.
    pub fn bol_column(&self, pos: usize) -> usize {
        self.column(skip_blanks(self.text, self.text.bol(pos)))
    }

    /// The indentation of line `line`.
    pub fn line_indent(&self, line: usize) -> usize {
        self.bol_column(self.text.line_start(line))
    }

    /// The current indentation of the line being indented.
    pub fn current(&self) -> usize {
        self.column(self.bol)
    }

    /// The first non-blank position of `line`.
    pub fn first_nonblank(&self, line: usize) -> usize {
        skip_blanks(self.text, self.text.line_start(line))
    }

    pub fn is_blank_line(&self, line: usize) -> bool {
        self.first_nonblank(line) == self.text.line_end(line)
    }

    /// The nearest non-blank line before the one being indented.
    pub fn prev_nonblank_line(&self) -> Option<usize> {
        (0..self.line).rev().find(|&l| !self.is_blank_line(l))
    }

    /// Whether `node` is the first thing on its line.
    pub fn standalone(&self, node: Node) -> bool {
        let pos = node.start_byte();
        skip_blanks(self.text, self.text.bol(pos)) == pos
    }

    /// Whether the line, from its first non-blank character, starts with
    /// `s`.
    pub fn starts_with(&self, s: &str) -> bool {
        self.bol + s.len() <= self.text.line_end(self.line) && self.has_at(self.bol, s)
    }

    /// Whether the text at `pos` is `s`.
    pub fn has_at(&self, pos: usize, s: &str) -> bool {
        s.bytes()
            .enumerate()
            .all(|(i, b)| self.text.byte_at(pos + i) == Some(b))
    }

    /// The smallest node containing `pos`, or the root.
    pub fn smallest_at(&self, pos: usize) -> Node<'a> {
        self.root
            .descendant_for_byte_range(pos, pos)
            .unwrap_or(self.root)
    }
}

fn skip_blanks(text: &Text, mut pos: usize) -> usize {
    while let Some(b' ' | b'\t') = text.byte_at(pos) {
        pos += 1;
    }
    pos
}

/// A bracket token's side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bracket {
    Open,
    Close,
}

/// Which side of a bracket `node` is, if it is a bracket token.
pub(crate) fn bracket(node: Node) -> Option<Bracket> {
    if node.is_named() || node.is_missing() {
        return None;
    }
    match node.kind() {
        "(" | "[" | "{" | "${" | "#{" | "#[" | "#![" | "@{" | "$(" | "$((" | "((" | "${{" => {
            Some(Bracket::Open)
        }
        ")" | "]" | "}" | "))" | "}}" => Some(Bracket::Close),
        _ => None,
    }
}

/// The children of `node`. A cursor walks them in linear time, where
/// fetching each by index would take quadratic time over the many
/// children of a large file's root.
pub(crate) fn children<'t>(node: Node<'t>) -> impl DoubleEndedIterator<Item = Node<'t>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).collect::<Vec<_>>().into_iter()
}

/// The indentation of a column, as the round-trip tests and the editor
/// write it: tabs then spaces when `tabs`, otherwise spaces.
pub fn indentation_string(col: usize, tabs: bool, tab_width: usize) -> String {
    if tabs && tab_width > 0 {
        let mut s = "\t".repeat(col / tab_width);
        s.push_str(&" ".repeat(col % tab_width));
        s
    } else {
        " ".repeat(col)
    }
}
