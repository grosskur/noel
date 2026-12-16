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

mod fuzz {
    use super::*;
    use std::process::Command;

    struct Rng(u64);
    impl Rng {
        fn new(seed: u64) -> Rng {
            let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            for _ in 0..8 {
                r.next();
            }
            r
        }
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
        fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
            v[self.below(v.len())]
        }
    }

    const ATOMS: &[&str] = &[
        "a",
        "b",
        "c",
        "A",
        "0",
        " ",
        ".",
        "[a-z]",
        "[^a-c]",
        "[[:digit:]]",
        "[[:alpha:]]",
        "[[:space:]]",
        "\\w",
        "\\W",
        "\\s-",
        "\\sw",
        "\\s_",
        "\\`",
        "\\'",
        "^",
        "$",
        "\\(",
        "\\)",
        "\\1",
        "\\9",
        "\\(?:",
        "\\|",
        "*",
        "+",
        "?",
        "*?",
        "+?",
        "??",
        "\\{1,3\\}",
        "\\{2\\}",
        "\\{,2\\}",
        "é",
        "漢",
    ];

    const SAFE_ATOMS: &[&str] = &[
        "a",
        "b",
        "A",
        "1",
        " ",
        ".",
        "[a-c]",
        "[^0-9\n]",
        "[[:digit:]]",
        "[[:alpha:]]",
        "[[:space:]]",
        "\\w",
        "\\W",
        "\\s-",
        "\\`",
        "\\'",
        "^",
        "$",
        "é",
    ];

    const QUANTS: &[&str] = &["", "", "", "*", "+", "?", "*?", "+?", "??", "\\{1,2\\}"];

    const TEXTS: &[&str] = &[
        "abc ABC 123\nfoo bar\ncafé 漢字\n",
        "aaabbbccc\n\n  12345  \nabc",
        "",
        "a",
        "foo_bar baz-qux it's (ok)\nline2",
    ];

    fn random_arbitrary(rng: &mut Rng) -> String {
        let len = 1 + rng.below(12);
        let mut s = String::new();
        for _ in 0..len {
            s.push_str(rng.pick(ATOMS));
        }
        s
    }

    fn random_well_formed(rng: &mut Rng) -> String {
        if rng.below(6) == 0 {
            let atom = rng.pick(&["a", ".", "[a-c]", "[[:alpha:]]", r"\w", r"\W", "é"]);
            let count = rng.pick(&["", "+", "+?", r"\{1,2\}"]);
            let sep = rng.pick(&["", " ", ".", r"\s-*"]);
            return format!(r"\({atom}{count}\){sep}\1");
        }
        let branches = 1 + rng.below(2);
        let mut parts = Vec::new();
        for _ in 0..branches {
            let terms = 1 + rng.below(4);
            let mut b = String::new();
            for _ in 0..terms {
                let atom = if rng.below(5) == 0 {
                    let inner = rng.pick(SAFE_ATOMS);
                    if rng.below(2) == 0 {
                        format!("\\({inner}\\)")
                    } else {
                        format!("\\(?:{inner}\\)")
                    }
                } else {
                    rng.pick(SAFE_ATOMS).to_string()
                };
                b.push_str(&atom);
                if !matches!(atom.as_str(), "^" | "$" | "\\`" | "\\'") {
                    b.push_str(rng.pick(QUANTS));
                }
            }
            parts.push(b);
        }
        parts.join("\\|")
    }

    /// Arbitrary random Emacs regex syntax must never panic or hang noel-text.
    #[test]
    fn random_patterns_never_panic() {
        let mut rng = Rng::new(0x5EED_CAFE);
        for _ in 0..150 {
            let pat = random_arbitrary(&mut rng);
            let fold = rng.below(2) == 0;
            let text = Text::from_str(rng.pick(TEXTS));
            if let Ok(re) = Regex::new(&pat, fold) {
                let _ = forward(&text, &re);
                let _ = backward(&text, &re);
            }
        }
    }

    /// Differential fuzzer against the oracle Emacs's `re-search-forward`
    /// and `re-search-backward` (`just regex-fuzz`).
    #[test]
    #[ignore = "asks the oracle Emacs: run it with `just regex-fuzz`"]
    fn random_patterns_match_emacs() {
        let number = |name: &str, default: u64| match std::env::var(name) {
            Ok(v) => v.parse().expect(name),
            Err(_) => default,
        };
        let seed = number("NOEL_FUZZ_SEED", 1);
        let count = number("NOEL_FUZZ_CASES", 300) as usize;
        let emacs =
            std::env::var("NOEL_ORACLE_EMACS").unwrap_or_else(|_| "/opt/bin/emacs".to_string());

        let mut rng = Rng::new(seed);
        let mut cases = Vec::with_capacity(count);
        for _ in 0..count {
            let re = random_well_formed(&mut rng);
            let text = rng.pick(TEXTS);
            let fold = rng.below(2) == 0;
            cases.push((re, text, fold));
        }

        let tmp = std::env::temp_dir().join(format!("noel-regex-fuzz-{seed}"));
        let _ = std::fs::create_dir_all(&tmp);
        let in_path = tmp.join("fuzz.jsonl");
        let out_path = tmp.join("fuzz.expected.jsonl");
        let mut body = String::new();
        for (re, text, fold) in &cases {
            body.push_str(&serde_json::json!({ "re": re, "text": text, "fold": fold }).to_string());
            body.push('\n');
        }
        std::fs::write(&in_path, body).unwrap();

        let status = Command::new(&emacs)
            .env("LANG", "C.UTF-8")
            .env("LC_ALL", "C.UTF-8")
            .args(["-Q", "--batch", "-l"])
            .arg(dir().join("record.el"))
            .arg(&in_path)
            .status()
            .expect("spawn oracle emacs");
        assert!(status.success(), "record.el failed: {status}");

        let expected = std::fs::read_to_string(&out_path).unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        let mut failures = Vec::new();
        for ((re, text, fold), want_line) in cases.iter().zip(expected.lines()) {
            let want: Value = serde_json::from_str(want_line).unwrap();
            let t = Text::from_str(text);
            let got = match Regex::new(re, *fold) {
                Ok(r) => {
                    serde_json::json!({ "forward": forward(&t, &r), "backward": backward(&t, &r) })
                }
                Err(e) if e.unsupported => serde_json::json!({ "unsupported": e.message }),
                Err(e) => serde_json::json!({ "error": e.message }),
            };
            // Both reporting an error (with differing wording) is fine.
            if want.get("error").is_some() && got.get("error").is_some() {
                continue;
            }
            if got != want {
                failures.push(format!(
                    "{re:?} (fold {fold}, text {text:?})\n  emacs {want}\n  noel  {got}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "{} of {count} random regex cases (seed {seed}) differ:\n{}",
            failures.len(),
            failures.into_iter().take(20).collect::<Vec<_>>().join("\n")
        );
        eprintln!("{count} random regex cases (seed {seed}) match Emacs");
    }
}
