//! Compares noel's regexp search with the oracle Emacs's `re-search-forward`
//! and `re-search-backward`, recorded by `tests/regex/record.el` (design
//! §8.6). `just regex-oracle` re-records the expectations.

use std::path::{Path, PathBuf};

use noel_text::{Regex, Text};
use serde_json::Value;

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/regex")
}

/// Patterns where noel deliberately differs: `PATTERN<TAB>REASON` lines.
fn known() -> Vec<(String, String)> {
    let text = std::fs::read_to_string(dir().join("known-divergences.txt")).unwrap_or_default();
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .map(|(p, r)| (p.to_string(), r.to_string()))
        .collect()
}

/// One match as Emacs records it: each group as `[start, end]` in
/// characters, or null, with trailing unmatched groups left out.
fn record(t: &Text, m: &noel_text::Match) -> Value {
    let mut groups: Vec<Value> = (0..m.len())
        .map(|i| match m.group(i) {
            Some(r) => Value::from(vec![t.char_index(r.start), t.char_index(r.end)]),
            None => Value::Null,
        })
        .collect();
    while groups.last() == Some(&Value::Null) {
        groups.pop();
    }
    Value::from(groups)
}

fn forward(t: &Text, re: &Regex) -> Value {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(m) = t.search_forward(re, pos, t.len()) {
        out.push(record(t, &m));
        pos = m.end();
        if m.start() == m.end() {
            if pos == t.len() {
                break;
            }
            pos = t.next_char_pos(pos);
        }
    }
    Value::from(out)
}

fn backward(t: &Text, re: &Regex) -> Value {
    let mut out = Vec::new();
    let mut pos = t.len();
    while let Some(m) = t.search_backward(re, pos, 0) {
        out.push(record(t, &m));
        pos = m.start();
        if m.start() == m.end() {
            if pos == 0 {
                break;
            }
            pos = t.prev_char_pos(pos);
        }
    }
    Value::from(out)
}

fn run(name: &str) -> Vec<String> {
    let cases = std::fs::read_to_string(dir().join(format!("{name}.jsonl"))).unwrap();
    let expected = std::fs::read_to_string(dir().join(format!("{name}.expected.jsonl"))).unwrap();
    let known = known();
    let mut failures = Vec::new();
    for (case, want) in cases.lines().zip(expected.lines()) {
        let case: Value = serde_json::from_str(case).unwrap();
        let want: Value = serde_json::from_str(want).unwrap();
        let re = case["re"].as_str().unwrap();
        let text = Text::from_str(case["text"].as_str().unwrap());
        let fold = case["fold"].as_bool().unwrap();
        let reason = known.iter().find(|(p, _)| p == re).map(|(_, r)| r.clone());
        let got = match Regex::new(re, fold) {
            Ok(r) => {
                serde_json::json!({ "forward": forward(&text, &r), "backward": backward(&text, &r) })
            }
            Err(e) if e.unsupported => serde_json::json!({ "unsupported": e.message }),
            Err(e) => serde_json::json!({ "error": e.message }),
        };
        match (got == want, reason) {
            (true, Some(r)) => failures.push(format!(
                "{re:?} (fold {fold}) is listed in known-divergences.txt ({r}) but matches Emacs"
            )),
            (false, None) => failures.push(format!(
                "{re:?} (fold {fold})\n  emacs {want}\n  noel {got}"
            )),
            _ => {}
        }
    }
    failures
}

#[test]
fn corpus_matches_emacs() {
    let f = run("corpus");
    assert!(f.is_empty(), "{} cases differ:\n{}", f.len(), f.join("\n"));
}

/// Random patterns over the supported constructs (`generate.py`).
#[test]
fn generated_patterns_match_emacs() {
    let f = run("generated");
    assert!(f.is_empty(), "{} cases differ:\n{}", f.len(), f.join("\n"));
}
