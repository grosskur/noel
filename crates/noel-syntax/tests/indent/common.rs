//! Shared by the indentation tests: reindent every line of a file and
//! compare. Each test binary uses part of it.

#![allow(dead_code)]

use noel_syntax::indent::indentation_string;
use noel_syntax::{IndentOptions, Indentation, Lang, indent_line};
use noel_text::Text;

/// What reindenting a file would do.
#[derive(Default)]
pub struct Report {
    /// Non-blank lines.
    pub lines: usize,
    /// Lines that keep their indentation.
    pub unchanged: usize,
    /// Lines left alone (`Keep`, `Tab`).
    pub kept: usize,
    /// Lines with candidates (`Cycle`), and those whose indentation is
    /// the first candidate.
    pub cycled: usize,
    pub first: usize,
    /// `(line, expected, actual)`, 1-based.
    pub failures: Vec<(usize, String, String)>,
}

impl Report {
    pub fn add(&mut self, other: Report) {
        self.lines += other.lines;
        self.unchanged += other.unchanged;
        self.kept += other.kept;
        self.cycled += other.cycled;
        self.first += other.first;
        self.failures.extend(other.failures);
    }
}

pub fn parse(lang: Lang, src: &str) -> tree_sitter::Tree {
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&lang.grammar()).unwrap();
    parser.parse(src, None).unwrap()
}

fn column(ws: &str, tab_width: usize) -> usize {
    ws.chars().fold(0, |col, c| {
        if c == '\t' {
            (col / tab_width + 1) * tab_width
        } else {
            col + 1
        }
    })
}

/// Reindent every non-blank line of `src` with the tree of `src` itself,
/// as `indent-region` would, and report the lines that would change.
pub fn reindent(lang: Lang, src: &str, opts: &IndentOptions) -> Report {
    reindent_with(lang, src, opts, lang.info().tabs.unwrap_or(false))
}

/// `reindent`, indenting with tabs or not.
pub fn reindent_with(lang: Lang, src: &str, opts: &IndentOptions, tabs: bool) -> Report {
    let tree = parse(lang, src);
    let text = Text::from_str(src);
    let mut r = Report::default();
    for (i, line) in src.split('\n').enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        r.lines += 1;
        let ws = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
        let expected = match indent_line(lang, &tree, &text, i, opts) {
            Indentation::Column(c) | Indentation::Warning(c, _) => {
                indentation_string(c, tabs, opts.tab_width)
            }
            Indentation::Cycle(cands) => {
                r.cycled += 1;
                let col = column(ws, opts.tab_width);
                if cands.first() == Some(&col) {
                    r.first += 1;
                }
                if cands.contains(&col) {
                    indentation_string(col, tabs, opts.tab_width)
                } else {
                    format!("one of {cands:?}")
                }
            }
            Indentation::Keep => {
                r.kept += 1;
                ws.to_string()
            }
            Indentation::Tab => {
                r.kept += 1;
                if ws.starts_with('\t') {
                    ws.to_string()
                } else {
                    "a tab".to_string()
                }
            }
            Indentation::Relative | Indentation::Error(_) => ws.to_string(),
        };
        if expected == ws {
            r.unchanged += 1;
        } else {
            r.failures.push((i + 1, expected, ws.to_string()));
        }
    }
    r
}

/// For every `step`th non-blank line, empty the line, as if the user were
/// about to type it after `RET`, and check that the blank line gets the
/// line's indentation. Lines that start with a closing bracket or `case`
/// are skipped: a blank line there belongs to what comes before.
pub fn retype(lang: Lang, src: &str, opts: &IndentOptions, step: usize) -> Report {
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&lang.grammar()).unwrap();
    let tree = parser.parse(src, None).unwrap();
    let mut r = Report::default();
    let mut start = 0;
    let lines: Vec<&str> = src.split('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        let line_start = start;
        start += line.len() + 1;
        let content = line.trim_start_matches([' ', '\t']);
        if content.trim().is_empty() || i % step != 0 {
            continue;
        }
        // Nor does typing a line leave lines after it that continue it.
        let ws = &line[..line.len() - content.len()];
        let col = column(ws, opts.tab_width);
        if let Some(next) = lines[i + 1..].iter().find(|l| !l.trim().is_empty()) {
            let next_ws = &next[..next.len() - next.trim_start_matches([' ', '\t']).len()];
            if column(next_ws, opts.tab_width) > col {
                continue;
            }
        }
        // Emptying a line that opens or closes something leaves the rest
        // unbalanced, which typing a line never does.
        let count = |cs: &[char]| content.chars().filter(|c| cs.contains(c)).count();
        if count(&['(', '[', '{']) != count(&[')', ']', '}'])
            || ["`", "/*", "*/", "\"\"\"", "'''", "<<"]
                .iter()
                .any(|s| content.contains(s))
            || content.matches('"').count() % 2 == 1
        {
            continue;
        }
        let first = content
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .next();
        if content.starts_with([')', ']', '}'])
            || content.starts_with("</")
            || content.starts_with("/>")
            || content.starts_with('>')
            || matches!(
                first,
                Some(
                    "case"
                        | "default"
                        | "else"
                        | "elif"
                        | "except"
                        | "finally"
                        | "fi"
                        | "done"
                        | "esac"
                        | "then"
                        | "do"
                        | "where"
                )
            )
        {
            continue;
        }
        let mut new = String::with_capacity(src.len());
        new.push_str(&src[..line_start]);
        new.push_str(&src[line_start + line.len()..]);
        let mut old = tree.clone();
        let end = line_start + line.len();
        old.edit(&tree_sitter::InputEdit {
            start_byte: line_start,
            old_end_byte: end,
            new_end_byte: line_start,
            start_position: tree_sitter::Point::new(i, 0),
            old_end_position: tree_sitter::Point::new(i, line.len()),
            new_end_position: tree_sitter::Point::new(i, 0),
        });
        let new_tree = parser.parse(&new, Some(&old)).unwrap();
        let text = Text::from_str(&new);
        r.lines += 1;
        let got = match indent_line(lang, &new_tree, &text, i, opts) {
            Indentation::Column(c) | Indentation::Warning(c, _) => Some(c),
            Indentation::Cycle(cands) => {
                r.cycled += 1;
                if cands.contains(&col) {
                    r.first += 1;
                }
                cands.first().copied()
            }
            Indentation::Keep
            | Indentation::Tab
            | Indentation::Relative
            | Indentation::Error(_) => {
                r.kept += 1;
                Some(col)
            }
        };
        if got == Some(col) {
            r.unchanged += 1;
        } else {
            r.failures.push((
                i + 1,
                got.map_or("none".into(), |c| c.to_string()),
                col.to_string(),
            ));
        }
    }
    r
}

/// Show a whitespace prefix: tabs as `\t`.
pub fn show(ws: &str) -> String {
    ws.replace('\t', "\\t")
}
