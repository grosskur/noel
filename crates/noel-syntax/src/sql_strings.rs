//! SQL in string literals (design §15.4). A tag, a language comment,
//! or a recognizable SQL statement selects a literal. Only the parts
//! the host query paints as string text get SQL faces.

use std::ops::Range;

use noel_text::Text;
use tree_sitter::{Node, Parser, Tree};

use crate::{Lang, Span, highlight::highlight_tree, overlay, parse::point};

pub(super) const LOOKBEHIND: usize = 64;
const STRING: &str = "font-lock-string-face";

/// Leave out prefixes, raw string markers and quotes, including
/// Python's triple quotes. Work in buffer offsets even in a fence.
fn contents(text: &Text, node: Node) -> Option<Range<usize>> {
    if node.kind() == "heredoc_body" {
        let end = node.named_child(node.named_child_count().checked_sub(1)? as u32)?;
        return (end.kind() == "heredoc_end").then(|| node.start_byte()..end.start_byte());
    }
    if matches!(node.kind(), "heredoc" | "nowdoc") {
        return node.child_by_field_name("value").map(|v| v.byte_range());
    }
    let mut r = node.byte_range();
    let quote = loop {
        match text.byte_at(r.start)? {
            b @ (b'"' | b'\'' | b'`') => break b,
            b'r' | b'b' | b'u' | b'f' | b'R' | b'B' | b'U' | b'F' | b'#' if r.start < r.end => {
                r.start += 1
            }
            _ => return None,
        }
    };
    if node.kind() == "raw_string_literal" {
        while r.end > r.start && text.byte_at(r.end - 1) == Some(b'#') {
            r.end -= 1;
        }
    }
    if r.len() < 2 || text.byte_at(r.end - 1) != Some(quote) {
        return None;
    }
    let triple = r.len() >= 6
        && (1..3).all(|i| {
            text.byte_at(r.start + i) == Some(quote) && text.byte_at(r.end - i - 1) == Some(quote)
        });
    let n = if triple { 3 } else { 1 };
    Some(r.start + n..r.end - n)
}

fn is_sql(text: &Text, start: usize, body: &Range<usize>) -> bool {
    let floor = |p| text.rope().floor_char_boundary(p);
    let before = text.slice_string(floor(start.saturating_sub(LOOKBEHIND))..start);
    let prefix = before.trim_end();
    if prefix.ends_with("/* sql */")
        || prefix.ends_with("/*sql*/")
        || prefix.ends_with("/* language=SQL */")
        || prefix
            .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("sql"))
    {
        return true;
    }
    // Keep prose such as "select a file" out. Only look at the start
    // of the literal, even for a multi-megabyte string.
    let head = text.slice_string(body.start..floor(body.end.min(body.start + 512)));
    let head = head.trim_start();
    if head.starts_with("-- sql") || head.starts_with("/* sql */") || head.starts_with("/*sql*/") {
        return true;
    }
    let mut words = head.split_ascii_whitespace();
    let Some(verb) = words.next() else {
        return false;
    };
    let Some(next) = words.next() else {
        return false;
    };
    match verb.to_ascii_uppercase().as_str() {
        "SELECT" => {
            next == "*"
                || next.as_bytes()[0].is_ascii_digit()
                || words.any(|s| s.eq_ignore_ascii_case("from"))
        }
        "INSERT" => next.eq_ignore_ascii_case("into"),
        "DELETE" => next.eq_ignore_ascii_case("from"),
        "UPDATE" => words.next().is_some_and(|s| s.eq_ignore_ascii_case("set")),
        "CREATE" | "ALTER" | "DROP" => matches!(
            next.to_ascii_uppercase().as_str(),
            "TABLE" | "VIEW" | "INDEX"
        ),
        "WITH" => words.any(|s| s.eq_ignore_ascii_case("select")),
        _ => false,
    }
}

pub(super) fn highlight(
    layers: &crate::layers::Layers,
    lang: Lang,
    tree: &Tree,
    text: &Text,
    spans: Vec<Span>,
) -> Vec<Span> {
    if !matches!(
        lang,
        Lang::Rust
            | Lang::Go
            | Lang::JavaScript
            | Lang::TypeScript
            | Lang::Tsx
            | Lang::Python
            | Lang::Ruby
            | Lang::Php
            | Lang::Elixir
    ) {
        return spans;
    }
    let root = tree.root_node();
    let mut parser = None;
    let mut sql = Vec::new();
    let mut seen = 0;
    for (i, span) in spans.iter().enumerate() {
        let pos = span.range.start;
        if span.face != STRING || pos < seen {
            continue;
        }
        let Some(leaf) = root.descendant_for_byte_range(pos, pos + 1) else {
            continue;
        };
        // Ruby's heredoc opener can share a continuous string face
        // with its body, even though they are separate syntax nodes.
        let leaf = if lang == Lang::Ruby && leaf.kind() == "heredoc_beginning" {
            root.descendant_for_byte_range(span.range.end - 1, span.range.end)
                .unwrap_or(leaf)
        } else {
            leaf
        };
        let Some(node) = crate::up::chain(root, leaf).find(|n| {
            (lang == Lang::Ruby && n.kind() == "heredoc_body")
                || matches!(
                    n.kind(),
                    "string"
                        | "encapsed_string"
                        | "heredoc"
                        | "nowdoc"
                        | "template_string"
                        | "string_literal"
                        | "raw_string_literal"
                        | "interpreted_string_literal"
                )
        }) else {
            continue;
        };
        seen = node.end_byte();
        let Some(body) = contents(text, node) else {
            continue;
        };
        if body.is_empty() || !is_sql(text, node.start_byte(), &body) {
            continue;
        }
        let parser = parser.get_or_insert_with(|| {
            let mut p = Parser::new();
            p.set_language(&Lang::Sql.grammar()).expect("SQL grammar");
            p
        });
        let range = tree_sitter::Range {
            start_byte: body.start,
            end_byte: body.end,
            start_point: point(text.point_at(body.start)),
            end_point: point(text.point_at(body.end)),
        };
        let Some(embedded) = layers.parse(parser, text, range) else {
            continue;
        };
        let hits = highlight_tree(
            layers,
            Lang::Sql,
            &embedded,
            text,
            body.start.max(pos)..body.end.min(spans.last().unwrap().range.end),
        );
        // A host escape or an interpolation splits a string into several
        // spans. Never paint across such a gap.
        let mut j = i;
        for hit in hits {
            while j < spans.len() && spans[j].range.end <= hit.range.start {
                j += 1;
            }
            for host in spans[j..]
                .iter()
                .take_while(|s| s.range.start < hit.range.end)
            {
                if host.face == STRING {
                    let range =
                        host.range.start.max(hit.range.start)..host.range.end.min(hit.range.end);
                    sql.push(Span {
                        range,
                        ..hit.clone()
                    });
                }
            }
        }
    }
    overlay(spans, sql)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SyntaxState;
    use std::time::Duration;

    // These injections are noel's own. Emacs's modes color the whole string.
    #[test]
    fn sql_has_host_offsets_and_only_covers_string_text() {
        for (lang, src) in [
            (Lang::Go, "package p\nvar q = `SELECT id\nFROM people`"),
            (Lang::Ruby, "q = \"SELECT #{id} FROM people\""),
            (Lang::Ruby, "q = <<~SQL\n SELECT id FROM people\nSQL\n"),
            (Lang::Php, "<?php $q = 'SELECT id FROM people';"),
            (Lang::Php, "<?php $q = \"SELECT $id FROM people\";"),
            (Lang::Php, "<?php $q = <<<SQL\nSELECT id FROM people\nSQL;"),
            (Lang::Elixir, "q = \"SELECT #{id} FROM people\""),
            (Lang::Elixir, "q = \"\"\"\nSELECT id FROM people\n\"\"\""),
            (Lang::Rust, "let q = r##\"SELECT 'é' FROM people\"##;"),
            (Lang::TypeScript, "const q = sql`SELECT ${id} FROM people`;"),
            (
                Lang::JavaScript,
                "let q = /* sql */ 'SELECT id FROM people';",
            ),
            (Lang::Python, "q = f\"\"\"SELECT {id} FROM people\"\"\""),
        ] {
            let text = Text::from_str(src);
            let mut state = SyntaxState::new(lang);
            state.update(&text, Duration::from_secs(1));
            let from = src.find("FROM").unwrap();
            for range in [0..text.len(), from + 1..from + 3] {
                let spans = crate::highlight(&state, &text, range.clone());
                assert!(
                    spans.iter().any(
                        |s| s.face == "font-lock-keyword-face" && s.range.contains(&(from + 1))
                    ),
                    "{lang:?} {spans:?}"
                );
                assert!(spans.windows(2).all(|s| s[0].range.end <= s[1].range.start));
                assert!(
                    spans
                        .iter()
                        .all(|s| range.start <= s.range.start && s.range.end <= range.end)
                );
                if let Some(p) = src.find("{id}") {
                    assert!(
                        !spans
                            .iter()
                            .any(|s| s.face == STRING && s.range.contains(&(p + 1)))
                    );
                }
            }
        }
    }

    #[test]
    fn tag_matters_and_edits_change_the_decision() {
        let mut text = Text::from_str("let q = sql`select a file`;");
        let mut state = SyntaxState::new(Lang::JavaScript);
        for tagged in [true, false] {
            state.update(&text, Duration::from_secs(1));
            let spans = crate::highlight(&state, &text, 0..text.len());
            let at = text.to_string_lossless().find("select").unwrap();
            let face = spans.iter().find(|s| s.range.contains(&at)).unwrap().face;
            assert_eq!(
                face,
                if tagged {
                    "font-lock-keyword-face"
                } else {
                    STRING
                }
            );
            if tagged {
                text.delete(8..11).unwrap();
            }
        }
    }
}
