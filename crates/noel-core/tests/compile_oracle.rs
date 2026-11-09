//! Compares noel's reading of compilation output with the oracle Emacs's
//! `compilation-mode`, recorded by `tests/compile/record.el` (design §18,
//! §24.7): the messages, directory changes and faces of every line of the
//! fixtures in `tests/compile/fixtures/`, and the text and faces SGR
//! sequences give in `tests/compile/sgr.jsonl`. `just compile-oracle`
//! re-records the expectations.

use std::path::{Path, PathBuf};

use noel_core::color::parse_color;
use noel_core::compile::patterns::{Line, Message, Parser};
use noel_core::compile::sgr::{Attrs, Filtered, SgrColor, SgrFilter};
use noel_core::face::Faces;
use noel_core::frontend::TermCaps;
use serde_json::{Value, json};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/compile")
}

/// Lines where noel deliberately differs: `KEY  REASON`, where KEY is
/// `FIXTURE.txt:LINE` (the line number in the fixture file) or `sgr:NAME`.
fn known() -> Vec<(String, String)> {
    let text = std::fs::read_to_string(dir().join("known-divergences.txt")).unwrap();
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (k, r) = l.split_once(' ').unwrap_or((l, ""));
            (k.to_string(), r.trim().to_string())
        })
        .collect()
}

/// Character offset of byte offset `b` in `s`.
fn chars(s: &str, b: usize) -> usize {
    s[..b].chars().count()
}

fn range(s: &str, r: &std::ops::Range<usize>) -> Value {
    json!([chars(s, r.start), chars(s, r.end)])
}

/// A message as the recorder writes Emacs's: the end column one past the
/// last column, or -1 for the end of the end line, and the end on the
/// message's line if only an end column is given.
fn message(text: &str, m: &Message) -> Value {
    let has_end = m.end_line.is_some() || m.end_column.is_some();
    let end_line = m.end_line.or(if has_end { m.line } else { None });
    let end_col = match m.end_column {
        Some(c) => Some(c as i64 + 1),
        None if m.end_line.is_some() => Some(-1),
        None => None,
    };
    json!({
        "range": range(text, &m.range),
        "rule": m.rule,
        "type": m.severity.level(),
        "file": m.file.as_deref().unwrap_or("*unknown*"),
        "dir": m.dir,
        "line": m.line,
        "col": m.column,
        "end_line": end_line,
        "end_col": end_col,
    })
}

fn line_json(text: &str, line: &Line, dirs: &[String]) -> Value {
    let mut messages: Vec<(usize, Value)> = line
        .messages
        .iter()
        .map(|m| (m.range.start, message(text, m)))
        .collect();
    if let Some(d) = &line.directory {
        // Emacs's stack, innermost first.
        let stack: Vec<&String> = dirs.iter().rev().collect();
        messages.push((
            d.range.start,
            json!({"range": range(text, &d.range), "directory": stack}),
        ));
    }
    messages.sort_by_key(|(s, _)| *s);
    let faces: Vec<Value> = line
        .spans
        .iter()
        .map(|(r, f)| json!([chars(text, r.start), chars(text, r.end), f.as_slice()]))
        .collect();
    json!({
        "messages": messages.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
        "faces": faces,
    })
}

#[test]
fn fixtures_match_emacs() {
    let known = known();
    let mut fixtures: Vec<PathBuf> = std::fs::read_dir(dir().join("fixtures"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    fixtures.sort();
    assert!(!fixtures.is_empty());
    let (mut total, mut same, mut listed) = (0, 0, 0);
    let mut failures = Vec::new();
    for path in &fixtures {
        let name = path.file_name().unwrap().to_str().unwrap();
        let text = std::fs::read_to_string(path).unwrap();
        let header = text.lines().take_while(|l| l.starts_with(";;")).count();
        let body: Vec<&str> = text.lines().skip(header).collect();
        let expected = std::fs::read_to_string(path.with_extension("expected.jsonl")).unwrap();
        let expected: Vec<Value> = expected
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(
            body.len(),
            expected.len(),
            "{name}: re-run just compile-oracle"
        );
        // Every line first: a later one can revise an earlier one.
        let mut parser = Parser::new();
        let mut parsed: Vec<Value> = Vec::new();
        for (i, line) in body.iter().enumerate() {
            let got = parser.line(line);
            if let Some(rev) = &got.revise {
                let at = i - rev.back;
                let earlier = body[at];
                let mut messages = parsed[at]["messages"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                messages.push(message(earlier, &rev.message));
                messages.sort_by_key(|m| m["range"][0].as_u64());
                let faces: Vec<Value> = rev
                    .spans
                    .iter()
                    .map(|(r, f)| {
                        json!([chars(earlier, r.start), chars(earlier, r.end), f.as_slice()])
                    })
                    .collect();
                parsed[at] = json!({"messages": messages, "faces": faces});
            }
            parsed.push(line_json(line, &got, parser.directories()));
        }
        for (i, ((line, want), got)) in body.iter().zip(&expected).zip(parsed).enumerate() {
            let key = format!("{name}:{}", header + i + 1);
            assert_eq!(want["text"], *line, "{key}: re-run just compile-oracle");
            let want = json!({"messages": want["messages"], "faces": want["faces"]});
            total += 1;
            let reason = known.iter().find(|(k, _)| *k == key).map(|(_, r)| r);
            match (got == want, reason) {
                (true, None) => same += 1,
                (false, Some(_)) => listed += 1,
                (true, Some(r)) => failures.push(format!(
                    "{key} is listed in known-divergences.txt ({r}) but matches Emacs"
                )),
                (false, None) => {
                    failures.push(format!("{key}: {line:?}\n  emacs {want}\n  noel {got}"))
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {total} lines differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    eprintln!("{same} of {total} fixture lines match Emacs, {listed} differ as listed");
}

/// A run's faces as the recorder writes Emacs's, with colors as RGB: the
/// attribute faces, then the background, then the foreground.
fn sgr_faces(attrs: &Attrs, faces: &Faces) -> Value {
    let mut v: Vec<Value> = attrs.basic_faces().iter().map(|f| json!(f)).collect();
    let color = |c: SgrColor, bg: bool| {
        let (r, g, b) = c.rgb(faces, bg).unwrap();
        json!([r, g, b])
    };
    if let Some(c) = attrs.bg {
        v.push(json!({"background": color(c, true)}));
    }
    if let Some(c) = attrs.fg {
        v.push(json!({"foreground": color(c, false)}));
    }
    Value::from(v)
}

/// Emacs's faces with color names as RGB.
fn emacs_colors(faces: &Value) -> Value {
    let rgb = |v: &Value| {
        let (r, g, b) = parse_color(v.as_str().unwrap()).unwrap();
        json!([r, g, b])
    };
    let runs = faces.as_array().unwrap().iter().map(|run| {
        let list: Vec<Value> = run[2]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| match f.as_object() {
                Some(o) => Value::from(
                    o.iter()
                        .map(|(k, v)| (k.clone(), rgb(v)))
                        .collect::<serde_json::Map<_, _>>(),
                ),
                None => f.clone(),
            })
            .collect();
        json!([run[0], run[1], list])
    });
    Value::from(runs.collect::<Vec<_>>())
}

/// The SGR cases are written by hand, except `cargo-output` and
/// `gcc-output`, which are real `cargo build --color=always` and `gcc
/// -fdiagnostics-color=always` output cut into chunks of about 40 bytes.
#[test]
fn sgr_matches_emacs() {
    let known = known();
    let faces = Faces::new(&TermCaps::default(), Some(true));
    let cases = std::fs::read_to_string(dir().join("sgr.jsonl")).unwrap();
    let expected = std::fs::read_to_string(dir().join("sgr.expected.jsonl")).unwrap();
    assert_eq!(cases.lines().count(), expected.lines().count());
    let mut failures = Vec::new();
    for (case, want) in cases.lines().zip(expected.lines()) {
        let case: Value = serde_json::from_str(case).unwrap();
        let want: Value = serde_json::from_str(want).unwrap();
        let name = case["name"].as_str().unwrap();
        let mut filter = SgrFilter::new();
        let mut out = Filtered::default();
        let parts = case["chunks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| filter.push(c.as_str().unwrap()))
            .collect::<Vec<_>>();
        for part in parts.into_iter().chain([filter.finish()]) {
            let base = out.text.len();
            for (r, a) in part.runs {
                let r = base + r.start..base + r.end;
                match out.runs.last_mut() {
                    Some((last, la)) if last.end == r.start && *la == a => last.end = r.end,
                    _ => out.runs.push((r, a)),
                }
            }
            out.text.push_str(&part.text);
        }
        let text = &out.text;
        let got = json!({
            "text": text,
            "faces": out.runs.iter().map(|(r, a)| {
                json!([chars(text, r.start), chars(text, r.end), sgr_faces(a, &faces)])
            }).collect::<Vec<_>>(),
        });
        let want = json!({"text": want["text"], "faces": emacs_colors(&want["faces"])});
        let key = format!("sgr:{name}");
        let reason = known.iter().find(|(k, _)| *k == key).map(|(_, r)| r);
        match (got == want, reason) {
            (true, Some(r)) => failures.push(format!(
                "{key} is listed in known-divergences.txt ({r}) but matches Emacs"
            )),
            (false, None) => failures.push(format!("{key}\n  emacs {want}\n  noel {got}")),
            _ => {}
        }
    }
    assert!(
        failures.is_empty(),
        "{} cases differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
