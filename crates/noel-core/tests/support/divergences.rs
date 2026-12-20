//! A named exception permits only its reviewed changes to recorded fields.
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

pub type Ledger = BTreeMap<String, Value>;

pub fn load(cases: &Path) -> Ledger {
    let root = cases.parent().unwrap();
    let reasons = root.join("known-divergences.txt");
    let file = root.join("known-divergences.json");
    if !reasons.exists()
        && !file.exists()
        && cases != Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle/cases")
        && cases != Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle-tty/cases")
    {
        return Ledger::new();
    }
    let mut known = Ledger::new();
    for line in fs::read_to_string(&reasons)
        .unwrap()
        .lines()
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        let (name, reason) = line
            .split_once(char::is_whitespace)
            .expect("missing reason");
        assert!(!reason.trim().is_empty(), "{name}: empty reason");
        assert!(
            cases.join(format!("{name}.case")).is_file(),
            "{name}: case missing"
        );
        assert!(
            known.insert(name.to_string(), Value::Null).is_none(),
            "{name}: duplicate exception"
        );
    }
    if std::env::var_os("NOEL_REVIEW_DELTAS").is_some() {
        return known;
    }
    let saved: Ledger = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert!(
        saved.keys().eq(known.keys()),
        "{}: exception names and reasons disagree",
        file.display()
    );
    saved
}

pub fn changes(want: &Value, got: &Value) -> Value {
    let mut delta = json!({});
    for k in want
        .as_object()
        .unwrap()
        .keys()
        .chain(got.as_object().unwrap().keys())
    {
        if want.get(k) != got.get(k) {
            delta[k] = json!({"emacs":want.get(k), "noel":got.get(k)});
        }
    }
    delta
}

pub fn check(
    name: &str,
    accepted: &mut Value,
    want: Value,
    got: Value,
    failures: &mut Vec<String>,
) {
    let delta = changes(&want, &got);
    if delta == json!({}) {
        failures.push(format!("{name} now matches Emacs, remove the exception"));
    } else if accepted.is_null() && std::env::var_os("NOEL_REVIEW_DELTAS").is_some() {
        *accepted = delta;
    } else if *accepted != delta {
        failures.push(format!(
            "{name} changed its known differences\n  expected {accepted}\n  actual   {delta}"
        ));
    }
}

/// Write a candidate outside the source tree for review. Never replace
/// the checked-in expectations as a side effect of running tests.
pub fn report(suite: &str, ledger: &Ledger) {
    if let Some(dir) = std::env::var_os("NOEL_REVIEW_DELTAS") {
        assert!(
            ledger.values().all(|d| !d.is_null()),
            "review the whole suite without a filter"
        );
        let path = Path::new(&dir).join(format!("{suite}-differences.json"));
        fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(ledger).unwrap()),
        )
        .unwrap();
        panic!("Review the candidate deltas in {}", path.display());
    }
}

#[test]
fn a_text_exception_cannot_hide_an_unrelated_change() {
    let want = json!({"text":"a","point":1});
    let got = json!({"text":"b","point":1});
    let mut allowed = changes(&want, &got);
    let mut failures = Vec::new();
    check(
        "sample",
        &mut allowed,
        want.clone(),
        got.clone(),
        &mut failures,
    );
    assert!(failures.is_empty());
    check(
        "sample",
        &mut allowed,
        want.clone(),
        json!({"text":"b","point":2}),
        &mut failures,
    );
    check(
        "sample",
        &mut allowed,
        json!({"text":"c","point":1}),
        got,
        &mut failures,
    );
    check("sample", &mut allowed, want.clone(), want, &mut failures);
    assert_eq!(failures.len(), 3);
}
