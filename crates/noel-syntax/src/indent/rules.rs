//! Rule tables (design §15.5, strategy 1): a list of *(matcher, anchor,
//! offset)* rules, checked in order for the node at the first non-blank
//! character of the line. The first rule whose matcher matches and whose
//! anchor exists gives the column: the anchor's column plus the offset.
//!
//! The node is the largest one that starts at the line's first non-blank
//! character; its parent is the node around it. On a blank line there is
//! no node, and the parent is the smallest node around the line's start.
//! This is the same idea as Emacs's tree-sitter indentation; the engine
//! and tables are written for noel (design §4).
//!
//! Tables are Rust data, as in Rust's:
//!
//! ```text
//! rule(node_is(&[")", "]", "}"]), ParentBol, Lvl(0)),
//! rule(parent_is(&["source_file"]), Column0, Lvl(0)),
//! rule(and(&[node_is(&["|"]), parent_is(&["or_pattern"])]), ParentBol, Lvl(0)),
//! rule(Always, ParentBol, Lvl(1)),
//! ```
//!
//! `Matcher::Pred` and `Anchor::Fn` take functions for what the rest of the
//! language can't say.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use streaming_iterator::StreamingIterator;
use tree_sitter::{Node, Query, QueryCursor};

use super::{Cx, Indentation, children, generic};
use crate::Lang;

/// A rule table for one language.
pub struct Table {
    pub rules: &'static [Rule],
    /// Node kinds the rules look through: a node whose parent is one of
    /// these is treated as a child of the grandparent (Go's
    /// `statement_list`).
    pub transparent: &'static [&'static str],
    /// Node kinds whose lines after the first are left alone: multi-line
    /// strings, raw strings, block comments.
    pub keep: &'static [&'static str],
    /// How the lines of a block comment after the first are indented.
    pub comments: Comments,
    /// In broken code, a line in parentheses lines up just after the
    /// opening one (GNU C).
    pub align_in_parens: bool,
}

/// How the lines of a `/* */` comment after the first are indented.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Comments {
    /// If the second line starts with `*`, a line starting with `*` lines
    /// up one column after the `/`. Other lines are left alone.
    Stars,
    /// As `Stars`, and other lines line up with the comment's text after
    /// `/*`, as Emacs's C modes do.
    StarsAndText,
}

pub struct Rule {
    pub when: Matcher,
    pub anchor: Anchor,
    pub offset: Offset,
}

pub const fn rule(when: Matcher, anchor: Anchor, offset: Offset) -> Rule {
    Rule {
        when,
        anchor,
        offset,
    }
}

/// When a rule applies. This is the whole matcher language of design
/// §15.5; the tests cover the parts no table uses yet.
#[allow(dead_code)]
pub enum Matcher {
    /// The parent's kind is one of these.
    ParentIs(&'static [&'static str]),
    /// The node's kind is one of these.
    NodeIs(&'static [&'static str]),
    /// The node is in one of these fields of its parent.
    FieldIs(&'static [&'static str]),
    /// The kinds of the node, parent and grandparent; `None` matches any.
    NPGp(
        Option<&'static [&'static str]>,
        Option<&'static [&'static str]>,
        Option<&'static [&'static str]>,
    ),
    /// The line is blank: there is no node.
    NoNode,
    /// The node's kind, the parent's kind, the node's field, and the
    /// node's index among the parent's children (inclusive range); `None`
    /// matches any.
    Match {
        node: Option<&'static [&'static str]>,
        parent: Option<&'static [&'static str]>,
        field: Option<&'static [&'static str]>,
        index: Option<(usize, usize)>,
    },
    /// The node is captured by this query, run over the parent.
    Query(&'static str),
    And(&'static [Matcher]),
    Or(&'static [Matcher]),
    Not(&'static Matcher),
    /// Anything else.
    Pred(fn(&Site, &Cx) -> bool),
    /// Always.
    Always,
}

pub const fn parent_is(kinds: &'static [&'static str]) -> Matcher {
    Matcher::ParentIs(kinds)
}

pub const fn node_is(kinds: &'static [&'static str]) -> Matcher {
    Matcher::NodeIs(kinds)
}

pub const fn field_is(fields: &'static [&'static str]) -> Matcher {
    Matcher::FieldIs(fields)
}

pub const fn and(ms: &'static [Matcher]) -> Matcher {
    Matcher::And(ms)
}

#[allow(dead_code)]
pub const fn or(ms: &'static [Matcher]) -> Matcher {
    Matcher::Or(ms)
}

#[allow(dead_code)]
pub const fn not(m: &'static Matcher) -> Matcher {
    Matcher::Not(m)
}

/// Where the column comes from.
#[allow(dead_code)]
pub enum Anchor {
    /// The indentation of the line where the parent starts.
    ParentBol,
    /// The column where the parent starts.
    Parent,
    /// The first ancestor, starting with the parent, that is the first
    /// thing on its line.
    StandaloneParent,
    /// The indentation of the line where the grandparent starts.
    GrandParentBol,
    /// The parent's first child.
    FirstSibling,
    /// The node's previous named sibling; on a blank line, the last named
    /// child of the parent before the line.
    PrevSibling,
    /// The indentation of the previous non-blank line.
    PrevLine,
    Column0,
    /// The start of the buffer.
    PointMin,
    /// Anything else: a column, or `None` to try the next rule.
    Fn(fn(&Site, &Cx) -> Option<usize>),
}

/// What to add to the anchor's column.
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum Offset {
    /// Columns.
    Cols(isize),
    /// Levels of the language's `indent-offset`.
    Lvl(isize),
}

/// The node at the start of a line and its parent.
#[derive(Clone, Copy, Debug)]
pub struct Site<'a> {
    pub node: Option<Node<'a>>,
    /// The parent, past transparent nodes.
    pub parent: Node<'a>,
    /// The node's own parent, which may be transparent.
    pub raw_parent: Node<'a>,
    /// The position the site is for.
    pub pos: usize,
    transparent: &'static [&'static str],
}

impl<'a> Site<'a> {
    pub(crate) fn new(cx: &Cx<'a>, transparent: &'static [&'static str]) -> Site<'a> {
        // A blank line has a node only if one starts at its end, as a
        // text block's text after a continued line does.
        let starts_at_end = || {
            let s = cx.smallest_at(cx.bol);
            s.start_byte() == cx.bol && s.id() != cx.root.id()
        };
        if cx.blank && !starts_at_end() {
            let mut parent = cx.smallest_at(cx.start);
            let raw_parent = parent;
            while transparent.contains(&parent.kind())
                && let Some(p) = parent.parent()
            {
                parent = p;
            }
            return Site {
                node: None,
                parent,
                raw_parent,
                pos: cx.start,
                transparent,
            };
        }
        let pos = cx.bol;
        let mut smallest = cx.smallest_at(pos);
        // A hidden external token ending at `pos` (such as Swift's
        // `_implicit_semi`) makes a zero-width lookup stop at its parent;
        // probing the character at `pos` descends into the token starting
        // there.
        if smallest.start_byte() != pos && pos < cx.text.len() {
            let next = cx
                .root
                .descendant_for_byte_range(pos, cx.text.next_char_pos(pos));
            if let Some(n) = next
                && n.start_byte() == pos
            {
                smallest = n;
            }
        }
        if smallest.start_byte() != pos || smallest.id() == cx.root.id() {
            let mut parent = smallest;
            while transparent.contains(&parent.kind())
                && let Some(p) = parent.parent()
            {
                parent = p;
            }
            return Site {
                node: None,
                parent,
                raw_parent: smallest,
                pos,
                transparent,
            };
        }
        let mut node = smallest;
        let mut best = smallest;
        while let Some(p) = node.parent() {
            if p.start_byte() != pos || p.id() == cx.root.id() {
                break;
            }
            node = p;
            if !transparent.contains(&node.kind()) {
                best = node;
            }
        }
        let raw_parent = best.parent().unwrap_or(cx.root);
        let mut parent = raw_parent;
        while transparent.contains(&parent.kind())
            && let Some(p) = parent.parent()
        {
            parent = p;
        }
        Site {
            node: Some(best),
            parent,
            raw_parent,
            pos,
            transparent,
        }
    }

    /// The site with `parent` for the parent.
    pub(crate) fn with_parent(self, parent: Node<'a>) -> Site<'a> {
        Site {
            parent,
            raw_parent: parent,
            ..self
        }
    }

    /// The node's index among its raw parent's children.
    pub fn index(&self) -> Option<usize> {
        let node = self.node?;
        children(self.raw_parent).position(|c| c.id() == node.id())
    }

    /// The field the node is in.
    pub fn field(&self) -> Option<&'a str> {
        let i = self.index()?;
        self.raw_parent.field_name_for_child(i as u32)
    }

    /// The previous named sibling that isn't an extra (a comment), or on
    /// a blank line the last such child of the parent before the line.
    pub fn prev_sibling(&self) -> Option<Node<'a>> {
        let mut prev = match self.node {
            Some(n) => n.prev_named_sibling(),
            None => children(self.raw_parent)
                .rev()
                .find(|c| c.end_byte() <= self.pos && c.is_named()),
        };
        while let Some(p) = prev
            && p.is_extra()
        {
            prev = p.prev_named_sibling();
        }
        prev
    }

    /// The last child of the raw parent before the site, named or not.
    pub fn prev_child(&self) -> Option<Node<'a>> {
        match self.node {
            Some(n) => n.prev_sibling(),
            None => children(self.raw_parent)
                .rev()
                .find(|c| c.end_byte() <= self.pos),
        }
    }

    /// The parent's parent, past transparent nodes.
    pub fn grandparent(&self) -> Option<Node<'a>> {
        let mut g = self.parent.parent()?;
        while self.transparent.contains(&g.kind()) {
            g = g.parent()?;
        }
        Some(g)
    }
}

impl Matcher {
    pub fn matches(&self, s: &Site, cx: &Cx) -> bool {
        match self {
            Matcher::ParentIs(k) => k.contains(&s.parent.kind()),
            Matcher::NodeIs(k) => s.node.is_some_and(|n| k.contains(&n.kind())),
            Matcher::FieldIs(f) => s.field().is_some_and(|x| f.contains(&x)),
            Matcher::NPGp(n, p, gp) => {
                n.is_none_or(|n| s.node.is_some_and(|x| n.contains(&x.kind())))
                    && p.is_none_or(|p| p.contains(&s.parent.kind()))
                    && gp.is_none_or(|gp| s.grandparent().is_some_and(|g| gp.contains(&g.kind())))
            }
            Matcher::NoNode => s.node.is_none(),
            Matcher::Match {
                node,
                parent,
                field,
                index,
            } => {
                node.is_none_or(|n| s.node.is_some_and(|x| n.contains(&x.kind())))
                    && parent.is_none_or(|p| p.contains(&s.parent.kind()))
                    && field.is_none_or(|f| s.field().is_some_and(|x| f.contains(&x)))
                    && index.is_none_or(|(lo, hi)| s.index().is_some_and(|i| lo <= i && i <= hi))
            }
            Matcher::Query(q) => s.node.is_some_and(|n| query_captures(cx, q, s.parent, n)),
            Matcher::And(ms) => ms.iter().all(|m| m.matches(s, cx)),
            Matcher::Or(ms) => ms.iter().any(|m| m.matches(s, cx)),
            Matcher::Not(m) => !m.matches(s, cx),
            Matcher::Pred(f) => f(s, cx),
            Matcher::Always => true,
        }
    }
}

impl Anchor {
    pub fn column(&self, s: &Site, cx: &Cx) -> Option<usize> {
        match self {
            Anchor::ParentBol => Some(cx.bol_column(s.parent.start_byte())),
            Anchor::Parent => Some(cx.column(s.parent.start_byte())),
            Anchor::StandaloneParent => {
                let mut n = s.parent;
                loop {
                    if cx.standalone(n) || n.parent().is_none() {
                        return Some(cx.column(n.start_byte()));
                    }
                    n = n.parent()?;
                }
            }
            Anchor::GrandParentBol => Some(cx.bol_column(s.grandparent()?.start_byte())),
            Anchor::FirstSibling => Some(cx.column(s.parent.child(0)?.start_byte())),
            Anchor::PrevSibling => Some(cx.column(s.prev_sibling()?.start_byte())),
            Anchor::PrevLine => Some(cx.prev_nonblank_line().map_or(0, |l| cx.line_indent(l))),
            Anchor::Column0 | Anchor::PointMin => Some(0),
            Anchor::Fn(f) => f(s, cx),
        }
    }
}

impl Offset {
    pub fn apply(self, col: usize, level: usize) -> usize {
        let delta = match self {
            Offset::Cols(n) => n,
            Offset::Lvl(n) => n * level as isize,
        };
        col.saturating_add_signed(delta)
    }
}

/// Indent the line with `table`, falling back to generic nesting.
pub(crate) fn indent(cx: &Cx, table: &Table) -> Indentation {
    if let Some(i) = keep(cx, table) {
        return i;
    }
    if let Some(col) = generic::recover(cx, table.align_in_parens) {
        return Indentation::Column(col);
    }
    let site = Site::new(cx, table.transparent);
    match column(cx, table, &site) {
        Some(col) => Indentation::Column(col),
        None => generic::indent(cx, &generic::BRACKETS),
    }
}

/// [`indent`] for a table that has every line its language's formatter
/// starts: with no rule the line stays as it is, and so does point, as
/// in the Emacs modes.
pub(crate) fn indent_or_keep(cx: &Cx, table: &Table) -> Indentation {
    if let Some(i) = keep(cx, table) {
        return i;
    }
    if let Some(col) = generic::recover(cx, table.align_in_parens) {
        return Indentation::Column(col);
    }
    let site = Site::new(cx, table.transparent);
    match column(cx, table, &site) {
        Some(col) => Indentation::Column(col),
        None => Indentation::Keep,
    }
}

/// The column the first matching rule gives.
pub(crate) fn column(cx: &Cx, table: &Table, site: &Site) -> Option<usize> {
    table.rules.iter().find_map(|r| {
        if !r.when.matches(site, cx) {
            return None;
        }
        let col = r.anchor.column(site, cx)?;
        Some(r.offset.apply(col, cx.opts.offset))
    })
}

/// `Keep` for a line inside a multi-line string or comment; a column for
/// a `*` line in a block comment.
pub(crate) fn keep(cx: &Cx, table: &Table) -> Option<Indentation> {
    let pos = cx.bol;
    let mut n = Some(cx.smallest_at(pos));
    while let Some(node) = n {
        if node.start_byte() < cx.start
            && node.end_byte() > pos
            && table.keep.contains(&node.kind())
        {
            if !cx.blank && block_comment(cx, node) {
                if cx.starts_with("*") && star_comment(cx, node) {
                    return Some(Indentation::Column(cx.column(node.start_byte()) + 1));
                }
                if table.comments == Comments::StarsAndText && !cx.starts_with("*") {
                    return Some(Indentation::Column(comment_text(cx, node)));
                }
            }
            return Some(Indentation::Keep);
        }
        n = node.parent();
    }
    None
}

fn block_comment(cx: &Cx, node: Node) -> bool {
    let start = node.start_byte();
    cx.has_at(start, "/*")
}

/// The column of a block comment's text: the first non-blank after `/*`
/// on its first line, or three columns after the `/`.
fn comment_text(cx: &Cx, node: Node) -> usize {
    let start = node.start_byte() + 2;
    let end = cx.text.eol(start);
    let mut pos = start;
    while pos < end && matches!(cx.text.byte_at(pos), Some(b' ' | b'\t')) {
        pos += 1;
    }
    if pos < end {
        cx.column(pos)
    } else {
        cx.column(node.start_byte()) + 3
    }
}

/// Whether the block comment `node`'s second line starts with `*`, so its
/// `*` lines line up.
fn star_comment(cx: &Cx, node: Node) -> bool {
    let start = node.start_byte();
    let second = cx.text.line_of(start) + 1;
    second <= cx.line && cx.text.byte_at(cx.first_nonblank(second)) == Some(b'*')
}

/// Whether `query`, run over `parent`, captures `node`.
fn query_captures(cx: &Cx, query: &'static str, parent: Node, node: Node) -> bool {
    static CACHE: OnceLock<Mutex<HashMap<(Lang, usize), Query>>> = OnceLock::new();
    let lang = cx.lang;
    let key = (lang, query.as_ptr() as usize);
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let q = cache.entry(key).or_insert_with(|| {
        Query::new(&lang.grammar(), query)
            .unwrap_or_else(|e| panic!("bad indentation query for {lang:?}: {e}"))
    });
    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(node.byte_range());
    let text = cx.text;
    let mut matches = cursor.matches(q, parent, |n: Node| {
        text.slice(n.byte_range())
            .chunks()
            .map(str::as_bytes)
            .collect::<Vec<_>>()
            .into_iter()
    });
    while let Some(m) = matches.next() {
        if m.captures().iter().any(|c| c.node.id() == node.id()) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use noel_text::Text;

    use super::*;
    use crate::indent::IndentOptions;

    const SRC: &str =
        "fn f(\n    a: u32,\n    b: u32,\n)\n{\n    let x = [\n        1,\n\n    ];\n}\n";

    /// Evaluate `test` on line `line` of `SRC`.
    fn on_line<T>(line: usize, test: impl FnOnce(&Site, &Cx) -> T) -> T {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&Lang::Rust.grammar()).unwrap();
        let tree = parser.parse(SRC, None).unwrap();
        let text = Text::from_str(SRC);
        let opts = IndentOptions::new(Lang::Rust, 8);
        let cx = Cx::new(Lang::Rust, &tree, &text, line, opts);
        let site = Site::new(&cx, &[]);
        test(&site, &cx)
    }

    fn matches(line: usize, m: &Matcher) -> bool {
        on_line(line, |s, cx| m.matches(s, cx))
    }

    fn anchor(line: usize, a: &Anchor) -> Option<usize> {
        on_line(line, |s, cx| a.column(s, cx))
    }

    #[test]
    fn sites() {
        on_line(2, |s, _| {
            assert_eq!(s.node.map(|n| n.kind()), Some("parameter"));
            assert_eq!(s.parent.kind(), "parameters");
            assert_eq!(s.index(), Some(3));
            assert_eq!(s.prev_sibling().map(|n| n.kind()), Some("parameter"));
        });
        // A blank line has no node; its parent is the node around it.
        on_line(7, |s, _| {
            assert!(s.node.is_none());
            assert_eq!(s.parent.kind(), "array_expression");
            assert_eq!(s.prev_sibling().map(|n| n.kind()), Some("integer_literal"));
        });
    }

    #[test]
    fn matchers() {
        assert!(matches(1, &parent_is(&["parameters"])));
        assert!(!matches(1, &parent_is(&["block"])));
        assert!(matches(1, &node_is(&["parameter"])));
        assert!(matches(3, &node_is(&[")"])));
        assert!(matches(4, &field_is(&["body"])));
        assert!(!matches(1, &field_is(&["body"])));
        assert!(matches(
            1,
            &Matcher::NPGp(
                Some(&["parameter"]),
                Some(&["parameters"]),
                Some(&["function_item"])
            )
        ));
        assert!(!matches(1, &Matcher::NPGp(None, None, Some(&["block"]))));
        assert!(matches(7, &Matcher::NoNode));
        assert!(!matches(6, &Matcher::NoNode));
        let second = Matcher::Match {
            node: Some(&["parameter"]),
            parent: None,
            field: None,
            index: Some((3, 3)),
        };
        assert!(matches(2, &second));
        assert!(!matches(1, &second));
        let query = Matcher::Query("(parameters (parameter) @p)");
        assert!(matches(1, &query));
        assert!(!matches(3, &query));
        static AND: Matcher = and(&[parent_is(&["parameters"]), node_is(&["parameter"])]);
        static OR: Matcher = or(&[parent_is(&["block"]), node_is(&["parameter"])]);
        assert!(matches(1, &AND));
        assert!(!matches(6, &AND));
        assert!(matches(1, &OR));
        assert!(!matches(6, &OR));
        assert!(matches(1, &not(&Matcher::NoNode)));
        assert!(matches(1, &Matcher::Pred(|s, _| s.node.is_some())));
        assert!(matches(7, &Matcher::Always));
    }

    #[test]
    fn anchors() {
        // Line 6 is `        1,`, in the array that starts on line 5.
        assert_eq!(anchor(6, &Anchor::ParentBol), Some(4));
        assert_eq!(anchor(6, &Anchor::Parent), Some(12));
        assert_eq!(anchor(6, &Anchor::StandaloneParent), Some(4));
        assert_eq!(anchor(6, &Anchor::GrandParentBol), Some(4));
        assert_eq!(anchor(6, &Anchor::FirstSibling), Some(12));
        assert_eq!(anchor(2, &Anchor::PrevSibling), Some(4));
        assert_eq!(anchor(1, &Anchor::PrevSibling), None);
        assert_eq!(anchor(7, &Anchor::PrevLine), Some(8));
        assert_eq!(anchor(6, &Anchor::Column0), Some(0));
        assert_eq!(anchor(6, &Anchor::PointMin), Some(0));
        assert_eq!(anchor(6, &Anchor::Fn(|_, _| Some(7))), Some(7));
    }

    #[test]
    fn offsets() {
        assert_eq!(Offset::Cols(3).apply(4, 2), 7);
        assert_eq!(Offset::Lvl(2).apply(4, 2), 8);
        assert_eq!(Offset::Lvl(-1).apply(4, 8), 0);
        assert_eq!(Offset::Cols(-2).apply(4, 2), 2);
    }
}
