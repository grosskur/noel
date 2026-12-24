//! Reuse visible, complete top-level items between redisplays. Only
//! built-in queries whose patterns stay inside one item qualify.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Weak};

use noel_text::Text;
use tree_sitter::Tree;

use crate::{HighlightQuery, Span, SyntaxState, highlight_query, query_generation};

const MAX_BYTES: usize = 64 << 10;
const MAX_ITEMS: usize = 256;
const MAX_SPANS: usize = 4096;

// sql_strings::is_sql can see a language marker in the preceding item.
// Include room to round down to a character boundary.
const LOOKBEHIND: usize = crate::sql_strings::LOOKBEHIND + 3;

#[derive(Default)]
pub(crate) struct Items(RefCell<Option<Screen>>);

// set_query_dir can discard the compiled queries without a reload.
struct Queries {
    generation: u64,
    compiled: Weak<HighlightQuery>,
}

struct Screen {
    // Keep ids alive until the next screen has checked them. After an
    // edit the new tree may share only a subset of the old subtrees.
    _tree: Tree,
    queries: Queries,
    offset: usize,
    source: String,
    spans: Vec<Span>,
    items: HashMap<(usize, u16), Range<usize>>,
}

impl Screen {
    fn input(&self, r: &Range<usize>) -> &[u8] {
        let bytes = self.source.as_bytes();
        let start = r.start - self.offset;
        let end = r.end - self.offset;
        if bytes[start..end]
            .iter()
            .any(|b| matches!(b, b'"' | b'\'' | b'`'))
        {
            &bytes[start.saturating_sub(LOOKBEHIND)..end]
        } else {
            &bytes[start..end]
        }
    }

    fn copy(&self, from: &Range<usize>, to: usize, out: &mut Vec<Span>) {
        let first = self.spans.partition_point(|s| s.range.end <= from.start);
        for span in &self.spans[first..] {
            if span.range.start >= from.end {
                break;
            }
            out.push(Span {
                range: to + (span.range.start - from.start)..to + (span.range.end - from.start),
                ..span.clone()
            });
        }
    }
}

impl Items {
    pub(crate) fn highlight(
        &self,
        state: &SyntaxState,
        lang: crate::Lang,
        text: &Text,
        tree: &Tree,
        range: Range<usize>,
        mut draw: impl FnMut(Range<usize>) -> Vec<Span>,
    ) -> Vec<Span> {
        let generation = query_generation();
        let query = highlight_query(lang);
        if !query.per_item
            || query.ranks.is_none()
            || !state.is_current()
            || state.tree_for(text).is_none()
            || range.is_empty()
            || range.end > text.len()
            || range.len() > MAX_BYTES
            || !matches!(
                tree.root_node().kind(),
                "source_file" | "program" | "translation_unit"
            )
        {
            return draw(range);
        }
        let queries = Queries {
            generation,
            compiled: Arc::downgrade(&query),
        };
        self.paint(text, tree, range, queries, draw)
    }

    fn paint(
        &self,
        text: &Text,
        tree: &Tree,
        range: Range<usize>,
        queries: Queries,
        mut draw: impl FnMut(Range<usize>) -> Vec<Span>,
    ) -> Vec<Span> {
        let mut cursor = tree.walk();
        if cursor.goto_first_child_for_byte(range.start).is_none()
            || cursor.node().start_byte() >= range.end
            || cursor.node().end_byte() > range.end
        {
            return draw(range);
        }
        let old = self.0.take().filter(|s| {
            s.queries.generation == queries.generation
                && s.queries.compiled.ptr_eq(&queries.compiled)
        });
        let offset = text
            .rope()
            .floor_char_boundary(range.start.saturating_sub(LOOKBEHIND));
        let end = text.rope().floor_char_boundary(range.end);
        let mut screen = Screen {
            _tree: tree.clone(),
            queries,
            offset,
            source: text.slice_string(offset..end),
            spans: Vec::new(),
            items: HashMap::new(),
        };
        let mut out = Vec::with_capacity(old.as_ref().map_or(0, |s| s.spans.len()));
        let mut start = range.start;
        let mut missed = false;
        let mut previous = None;
        for index in 0..MAX_ITEMS {
            let node = cursor.node();
            let r = node.byte_range();
            let next = cursor
                .goto_next_sibling()
                .then(|| cursor.node().start_byte());
            // Keep touching items together: the ranked highlighter can
            // coalesce equal faces across their shared boundary.
            let touches = previous == Some(r.start) || next == Some(r.end);
            previous = Some(r.end);
            let mut hit = false;
            if !touches
                && r.start >= range.start
                && r.end <= range.end
                && !r.is_empty()
                && !node.has_changes()
                && !node.has_error()
            {
                let key = (node.id(), node.kind_id());
                if let Some(old) = &old
                    && let Some(from) = old.items.get(&key)
                    && from.len() == r.len()
                    && old.input(from) == screen.input(&r)
                {
                    if missed {
                        out.extend(draw(start..r.start));
                    }
                    old.copy(from, r.start, &mut out);
                    start = r.end;
                    hit = true;
                }
                screen.items.insert(key, r);
            }
            missed = !hit;
            if next.is_none_or(|p| p >= range.end) {
                break;
            }
            if index + 1 == MAX_ITEMS {
                missed = true;
            }
        }
        // One query on a cold screen. After a hit only query the gaps
        // that contain a changed, new or partially visible item.
        if start == range.start {
            out = draw(range);
        } else if missed {
            out.extend(draw(start..range.end));
        }
        if !screen.items.is_empty() && out.len() <= MAX_SPANS {
            screen.spans.clone_from(&out);
            self.0.replace(Some(screen));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Lang, highlight};
    use std::time::Duration;

    const LONG: Duration = Duration::from_secs(5);

    fn parse(lang: Lang, text: &Text) -> SyntaxState {
        let mut state = SyntaxState::new(lang);
        state.update(text, LONG);
        assert!(state.is_current());
        state
    }

    // Count actual query ranges. Use a private query generation here so
    // a concurrent reload test cannot affect measurements.
    fn compare(
        state: &SyntaxState,
        text: &Text,
        range: Range<usize>,
        generation: u64,
    ) -> Vec<Range<usize>> {
        let tree = state.tree_for(text).unwrap();
        let mut drawn = Vec::new();
        let queries = Queries {
            generation,
            compiled: Weak::new(),
        };
        let spans = state.items.paint(text, tree, range.clone(), queries, |r| {
            drawn.push(r.clone());
            highlight(&parse(state.lang(), text), text, r)
        });
        assert_eq!(spans, highlight(&parse(state.lang(), text), text, range));
        drawn
    }

    #[test]
    fn scrolling_and_reloading_queries() {
        let line = "fn visible() { println!(\"é\"); }\n";
        let text = Text::from_str(&line.repeat(500));
        let state = parse(Lang::Rust, &text);
        let n = line.len();
        let start = 250 * n..270 * n;
        let next = 251 * n..271 * n;
        assert_eq!(
            compare(&state, &text, start.clone(), 0),
            std::slice::from_ref(&start)
        );
        assert!(compare(&state, &text, start, 0).is_empty());
        let drawn = compare(&state, &text, next.clone(), 0);
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0], 270 * n - 1..271 * n);
        assert_eq!(compare(&state, &text, next.clone(), 1), [next]);
    }

    #[test]
    fn reuses_shifted_items_after_edits() {
        let line = "fn visible() { value + 1; }\n";
        let mut text = Text::from_str(&line.repeat(20));
        let mut state = parse(Lang::Rust, &text);
        compare(&state, &text, 0..text.len(), 0);
        let at = line.len() * 5 + line.find("value").unwrap();
        for (offset, count, insert) in [(1, 0, "x"), (0, 1, "V"), (0, 1, "Ünicode"), (0, 8, "")] {
            text.replace(at + offset..at + offset + count, insert)
                .unwrap();
            state.update(&text, LONG);
            if offset == 1 {
                // The fast same-token path edited the old tree in place.
                assert!(state.tree().unwrap().root_node().has_changes());
            }
            let drawn = compare(&state, &text, 0..text.len(), 0);
            assert!(drawn.iter().any(|r| r.contains(&at)), "{insert}: {drawn:?}");
            assert!(
                !drawn.iter().any(|r| r.contains(&(15 * line.len()))),
                "{insert}: {drawn:?}"
            );
        }
    }

    #[test]
    fn offscreen_language_marker_changes_a_visible_string() {
        let src = "/* sql */\n`select a file`;\n";
        let mut text = Text::from_str(src);
        let mut state = parse(Lang::JavaScript, &text);
        let start = src.find('`').unwrap();
        for expected in ["font-lock-keyword-face", "font-lock-string-face"] {
            let spans = highlight(&state, &text, start..text.len());
            let first = spans
                .iter()
                .find(|s| s.range.contains(&(start + 1)))
                .unwrap();
            assert_eq!(first.face, expected);
            text.replace(3..6, "txt").unwrap();
            state.update(&text, LONG);
        }
    }

    #[test]
    fn clipped_edges_touching_items_and_parse_errors() {
        for (lang, item) in [
            (Lang::Rust, "fn f() { return; }"),
            (Lang::Go, "func f() { return }"),
            (
                Lang::JavaScript,
                "/** @returns {number} */\nfunction f() { return 1; }",
            ),
            (Lang::TypeScript, "function f(): number { return 1; }"),
            (Lang::Tsx, "function f() { return <A/>; }"),
            (Lang::C, "int f(void) { return 1; }"),
            (Lang::Cpp, "int f() { return 1; }"),
        ] {
            let src = format!("{item}\n/*a*//*b*/\n{item}\n{item}\n{item}\n");
            let mut text = Text::from_str(&src);
            let mut state = parse(lang, &text);
            let at = src.rfind("return").unwrap();
            for (count, change) in [(0, ""), (0, "/*"), (2, "")] {
                text.replace(at..at + count, change).unwrap();
                state.update(&text, LONG);
                for range in [0..text.len(), 3..text.len() - 3, 0..text.len()] {
                    let actual = highlight(&state, &text, range.clone());
                    let expected = highlight(&parse(lang, &text), &text, range);
                    assert_eq!(actual, expected, "{lang:?}");
                }
            }
        }
    }

    #[test]
    fn large_items_and_stale_positions_do_not_populate_the_cache() {
        let text = Text::from_str(&format!("fn f() {{ /*{}*/ }}", "x".repeat(MAX_BYTES)));
        let state = parse(Lang::Rust, &text);
        let tree = state.tree().unwrap();
        for range in [0..text.len(), 30..50] {
            let mut calls = Vec::new();
            state
                .items
                .highlight(&state, state.lang(), &text, tree, range.clone(), |r| {
                    calls.push(r);
                    Vec::new()
                });
            assert_eq!(calls, [range]);
        }
        assert!(state.items.0.borrow().is_none());
        let mut text = Text::from_str("fn f() {}");
        let state = parse(Lang::Rust, &text);
        let tree = state.tree().unwrap();
        text.replace(3..4, "g").unwrap();
        state
            .items
            .highlight(&state, state.lang(), &text, tree, 0..text.len(), |_| {
                Vec::new()
            });
        assert!(state.items.0.borrow().is_none());
    }
}
