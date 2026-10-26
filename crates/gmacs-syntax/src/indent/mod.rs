//! Indentation (design §15.5): the column a line should be indented to,
//! computed from the syntax tree. The editor does the buffer edits
//! (`indent-for-tab-command`, electric indentation, `indent-region`); this
//! module only computes columns.
//!
//! Each language has one of the strategies of [`IndentStrategy`]:
//!
//! - rule tables (`rules`) for Go, Rust, JavaScript/TypeScript, JSON and
//!   C, written for gmacs from each grammar's node types and checked
//!   against the formatters' output;
//! - generic nesting (`generic`), also the fallback for the others and
//!   for code that doesn't parse;
//! - cycling (`cycle`) for Python, Starlark and YAML;
//! - recipe tabs for Makefiles (`make`).

mod c;
mod cycle;
mod generic;
mod go;
mod js;
mod json;
mod make;
mod rules;
mod rust;

use gmacs_text::Text;
use tree_sitter::{Node, Tree};

use crate::{IndentStrategy, Lang};

/// What `indent_line` needs besides the text and tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndentOptions {
    /// Columns per level (`indent-offset`).
    pub offset: usize,
    /// The buffer's `tab-width`, for the columns of tabs.
    pub tab_width: usize,
}

impl IndentOptions {
    /// The options for `lang` in a buffer whose `tab-width` is
    /// `tab_width`: the language's `indent-offset`, or one tab per level
    /// for a language indented with tabs (Go, Makefile).
    pub fn new(lang: Lang, tab_width: usize) -> IndentOptions {
        let info = lang.info();
        let offset = if info.tabs {
            tab_width
        } else {
            info.indent_offset
        };
        IndentOptions { offset, tab_width }
    }
}

/// How to indent a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Indentation {
    /// Indent the line to this column.
    Column(usize),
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
    if line >= text.line_count() {
        return Indentation::Column(0);
    }
    let cx = Cx::new(lang, tree, text, line, *opts);
    match lang.info().indent {
        IndentStrategy::None => Indentation::Relative,
        IndentStrategy::Rules => match lang {
            Lang::Go => rules::indent(&cx, &go::TABLE),
            Lang::Rust => rules::indent(&cx, &rust::TABLE),
            Lang::JavaScript | Lang::TypeScript | Lang::Tsx => rules::indent(&cx, &js::TABLE),
            Lang::Json => rules::indent(&cx, &json::TABLE),
            Lang::C => rules::indent(&cx, &c::TABLE),
            _ => generic::indent(&cx, generic::nesting_for(lang)),
        },
        IndentStrategy::Generic => generic::indent(&cx, generic::nesting_for(lang)),
        IndentStrategy::Cycling => match lang {
            Lang::Yaml => cycle::yaml(&cx),
            _ => cycle::python(&cx),
        },
        IndentStrategy::Makefile => make::indent(&cx),
    }
}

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
}

impl<'a> Cx<'a> {
    fn new(lang: Lang, tree: &'a Tree, text: &'a Text, line: usize, opts: IndentOptions) -> Cx<'a> {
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
        }
    }

    /// The display column of `pos`, with tabs expanded.
    pub fn column(&self, pos: usize) -> usize {
        let tw = self.opts.tab_width.max(1);
        let mut col = 0;
        for (p, c) in self.text.chars_from(self.text.bol(pos)) {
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

/// The children of `node`.
pub(crate) fn children<'t>(node: Node<'t>) -> impl DoubleEndedIterator<Item = Node<'t>> {
    (0..node.child_count()).filter_map(move |i| node.child(i))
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
