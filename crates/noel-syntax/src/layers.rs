//! Trees for independently parsed ranges, in buffer coordinates.
//! The host always chooses the grammar and the extent. Reuse is lazy:
//! no need to visit every fence or string in the document after an edit.

use std::cell::RefCell;
use std::collections::VecDeque;

use noel_text::Text;
use tree_sitter::{InputEdit, Parser, Range, Tree};

use crate::{Lang, MhtmlTrees, mhtml, parse::input_edit, ranked};

// Bound both the many-small-comments and the few-large-fences cases.
// Bytes measure covered source, not the allocator's tree overhead.
const MAX_LAYERS: usize = 128;
const MAX_BYTES: usize = 2 << 20;

#[derive(Default)]
pub(crate) struct Layers(RefCell<Cache>);

#[derive(Default)]
struct Cache {
    tick: u64,
    layers: VecDeque<Layer>,
    bytes: usize,
    #[cfg(test)]
    counts: Counts,
}

#[cfg(test)]
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct Counts {
    fresh: usize,
    incremental: usize,
    reused: usize,
}

struct Layer {
    range: Range,
    tree: Tree,
    page_lang: Option<Lang>,
    page: Option<Box<MhtmlTrees>>,
    dirty: bool,
}

impl Layer {
    fn len(&self) -> usize {
        self.range.end_byte - self.range.start_byte
    }

    fn edit(&mut self, edit: &InputEdit) -> bool {
        if edit.start_byte >= self.range.end_byte {
            return true;
        }
        if edit.old_end_byte > self.range.start_byte {
            // An edit crossing a delimiter can join, split or replace
            // an injection. Rediscover it on the next host query.
            if edit.start_byte < self.range.start_byte || edit.old_end_byte > self.range.end_byte {
                return false;
            }
            self.dirty = true;
        }
        edit.edit_range(&mut self.range);
        if self.range.start_byte >= self.range.end_byte || self.len() > MAX_BYTES {
            return false;
        }
        self.tree.edit(edit);
        if let Some(page) = &mut self.page {
            page.edit(edit);
        }
        true
    }
}

impl Cache {
    fn update(&mut self, text: &Text) {
        if self.tick == text.tick() {
            return;
        }
        if let Some(edits) = text.changes_since(self.tick) {
            for edit in edits {
                let edit = input_edit(edit);
                self.layers.retain_mut(|layer| layer.edit(&edit));
            }
        } else {
            self.layers.clear();
        }
        self.tick = text.tick();
        self.bytes = self.layers.iter().map(Layer::len).sum();
        self.trim();
    }

    fn trim(&mut self) {
        while self.bytes > MAX_BYTES || self.layers.len() > MAX_LAYERS {
            self.bytes -= self.layers.pop_front().unwrap().len();
        }
    }
}

impl Layers {
    pub(crate) fn parse(&self, parser: &mut Parser, text: &Text, range: Range) -> Option<Tree> {
        self.with_tree(parser, text, range, None, |tree, _| tree.clone())
    }

    /// Take the layer out while drawing it. The drawing code may ask
    /// for a nested layer, e.g. SQL in a fenced Rust string.
    pub(crate) fn with_tree<T>(
        &self,
        parser: &mut Parser,
        text: &Text,
        range: Range,
        page_lang: Option<Lang>,
        draw: impl FnOnce(&Tree, Option<&MhtmlTrees>) -> T,
    ) -> Option<T> {
        let old = {
            let grammar = parser.language()?;
            let mut c = self.0.borrow_mut();
            c.update(text);
            let found = c.layers.iter().position(|l| {
                l.range == range && l.page_lang == page_lang && *l.tree.language() == *grammar
            });
            found.map(|i| {
                let layer = c.layers.remove(i).unwrap();
                c.bytes -= layer.len();
                layer
            })
        };
        let layer = match old {
            Some(layer) if !layer.dirty => {
                #[cfg(test)]
                {
                    self.0.borrow_mut().counts.reused += 1;
                }
                layer
            }
            old => {
                #[cfg(test)]
                {
                    let counts = &mut self.0.borrow_mut().counts;
                    if old.is_some() {
                        counts.incremental += 1;
                    } else {
                        counts.fresh += 1;
                    }
                }
                let tree = ranked::parse_range(parser, text, range, old.as_ref().map(|l| &l.tree))?;
                let page = page_lang.and_then(|lang| {
                    let previous = old
                        .as_ref()
                        .and_then(|l| l.page.as_deref().map(|p| (&l.tree, p)));
                    mhtml::parse_page(lang, &tree, text.rope(), previous, &|| false).map(Box::new)
                });
                Layer {
                    range,
                    tree,
                    page_lang,
                    page,
                    dirty: false,
                }
            }
        };
        let result = draw(&layer.tree, layer.page.as_deref());
        if layer.len() <= MAX_BYTES {
            let mut c = self.0.borrow_mut();
            c.bytes += layer.len();
            c.layers.push_back(layer);
            c.trim();
        }
        Some(result)
    }
}

/// Structural queries can also run on a standalone tree without a buffer.
pub(crate) fn parse_local(
    layers: Option<&Layers>,
    parser: &mut Parser,
    text: &Text,
    node: tree_sitter::Node,
) -> Option<Tree> {
    match layers {
        Some(layers) => layers.parse(parser, text, node.range()),
        None => ranked::parse_node(parser, text, node),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SyntaxState, highlight, markdown};
    use std::time::Duration;

    // Batch snapshots cannot tell which parser ran or inspect all the
    // nested nodes' byte and row coordinates. Compare to a cold state.
    fn check(state: &mut SyntaxState, text: &Text) {
        let mut fresh = SyntaxState::new(state.lang());
        for st in [&mut *state, &mut fresh] {
            st.update(text, Duration::from_secs(10));
            assert!(st.is_current());
        }
        let nodes = |tree: &Tree| {
            let mut stack = vec![tree.root_node()];
            let mut ranges = Vec::new();
            while let Some(n) = stack.pop() {
                ranges.push((n.kind_id(), n.range()));
                stack.extend(n.children(&mut n.walk()));
            }
            ranges
        };
        assert_eq!(nodes(state.tree().unwrap()), nodes(fresh.tree().unwrap()));
        for r in [0..text.len(), text.line_start(1)..text.len()] {
            assert_eq!(
                highlight(state, text, r.clone()),
                highlight(&fresh, text, r)
            );
        }
        let a = state.layers.0.borrow();
        let b = fresh.layers.0.borrow();
        for new in &b.layers {
            let old = a
                .layers
                .iter()
                .find(|l| l.range == new.range && *l.tree.language() == *new.tree.language())
                .expect("visible layer");
            assert_eq!(nodes(&old.tree), nodes(&new.tree));
        }
    }

    #[test]
    fn moving_a_fence_reuses_its_tree_and_inner_edits_parse_incrementally() {
        let mut text = Text::from_str("\n\n```rust\nfn test() { let a = 1; }\n```\n");
        let mut state = SyntaxState::new(Lang::Markdown);
        check(&mut state, &text);
        let counts = |s: &SyntaxState| s.layers.0.borrow().counts;
        assert_eq!(counts(&state).fresh, 1);
        text.insert(0, "\n\n").unwrap();
        check(&mut state, &text);
        let range = 0..text.len();
        assert_eq!(
            markdown::indent_blocks(&state, &text, range).unwrap().len(),
            1
        );
        assert_eq!(
            counts(&state),
            Counts {
                fresh: 1,
                incremental: 0,
                reused: 4
            }
        );
        let at = text.to_string_lossless().find("test").unwrap();
        for (n, s) in [
            (0, "x"),
            (1, ""),
            (4, "café"),
            (5, "hello\nworld"),
            (11, "ok"),
        ] {
            text.replace(at..at + n, s).unwrap();
            check(&mut state, &text);
        }
        assert_eq!(counts(&state).incremental, 5);
        let tag = text.to_string_lossless().find("rust").unwrap();
        text.replace(tag..tag + 4, "ruby").unwrap();
        check(&mut state, &text);
        assert_eq!(counts(&state).fresh, 2);
        text.delete(tag - 3..tag).unwrap();
        check(&mut state, &text);
    }

    #[test]
    fn embedded_faces_match_fresh_queries_across_edits() {
        for (lang, source, word) in [
            (
                Lang::Markdown,
                "title\n\n**word** and <b>hello</b>\n",
                "word",
            ),
            (
                Lang::Markdown,
                "\n```js\nconst t = sql`SELECT word FROM items`;\n```\n",
                "word",
            ),
            (
                Lang::Markdown,
                "\n```html\n<script>const word = 1;</script>\n```\n",
                "word",
            ),
            (
                Lang::JavaScript,
                "/** @param {string} word */\nfunction fn(word) {}\n",
                "word",
            ),
            (
                Lang::Rust,
                "fn f() {\n let s = \"SELECT word FROM t\";\n}\n",
                "word",
            ),
            (
                Lang::Mhtml,
                "<script>\n/** @param {number} word */\nfunction f(){}\n</script>\n",
                "word",
            ),
            (
                Lang::Vue,
                "<template>\n<div>{{ word + 1 }}</div>\n</template>\n",
                "word",
            ),
            (
                Lang::Php,
                "<?php\n/** @param string $word */\nfunction f() {}\n",
                "word",
            ),
        ] {
            let mut text = Text::from_str(source);
            let mut state = SyntaxState::new(lang);
            check(&mut state, &text);
            assert!(state.layers.0.borrow().counts.fresh > 0, "{lang:?}");
            let pos = source.find(word).unwrap() + 1;
            for value in ["x", "é", "\n", " + "] {
                text.insert(pos, value).unwrap();
                check(&mut state, &text);
                text.delete(pos..pos + value.len()).unwrap();
                check(&mut state, &text);
            }
            text.insert(0, "\n").unwrap();
            check(&mut state, &text);
        }
    }

    #[test]
    fn letter_edits_leave_the_fence_opaque_but_not_its_contents() {
        let source = "intro\n\n```rust\nconst NAME: usize = 1;\nfn f() { a.b() }\n```\n";
        let mut text = Text::from_str(source);
        let mut state = SyntaxState::new(Lang::Markdown);
        check(&mut state, &text);
        // Punctuation must be reparsed even between two letters.
        let dot = source.find('.').unwrap();
        text.delete(dot..dot + 1).unwrap();
        check(&mut state, &text);
        text.insert(dot, ".").unwrap();
        check(&mut state, &text);
        for at in [
            source.find("NAME").unwrap(),
            source.find("const").unwrap() + 1,
        ] {
            for word in ["xyz", "t"] {
                for i in 0..word.len() {
                    text.insert(at + i, &word[i..i + 1]).unwrap();
                    check(&mut state, &text);
                    assert!(state.tree().unwrap().root_node().has_changes());
                }
                for i in (0..word.len()).rev() {
                    text.delete(at + i..at + i + 1).unwrap();
                    check(&mut state, &text);
                }
            }
        }
        assert_eq!(text.to_string_lossless(), source);
        // A genuine host change after several such edits still has to
        // reparse the delimiters and drop syntax after a missing closer.
        let end = source.rfind("```").unwrap();
        text.insert(end, "x").unwrap();
        check(&mut state, &text);
        text.delete(end..end + 1).unwrap();
        check(&mut state, &text);
    }

    #[test]
    fn many_layers_and_a_gap_in_the_edit_log() {
        let mut text = Text::from_str(&"foo\n\n".repeat(MAX_LAYERS + 7));
        let mut state = SyntaxState::new(Lang::Markdown);
        state.update_for_display(&text);
        highlight(&state, &text, 0..text.len());
        assert_eq!(state.layers.0.borrow().layers.len(), MAX_LAYERS);
        let tick = text.tick();
        for _ in 0..4100 {
            text.insert(text.len(), " ").unwrap();
        }
        assert!(text.changes_since(tick).is_none());
        state.update(&text, Duration::from_secs(10));
        highlight(&state, &text, 0..3);
        assert_eq!(state.layers.0.borrow().layers.len(), 1);
    }
}
