//! Checks the committed batch oracle cases and their recorded expectations
//! without running Emacs or noel, so that format drift between
//! `tests/oracle/harness.el` and this crate shows up in `cargo test`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use noel_oracle::{Case, Expected, case_paths};

/// Case name prefixes, one per command group (tests/oracle/README.md).
const GROUPS: &[&str] = &[
    "motion",
    "insert",
    "delete",
    "kill",
    "yank",
    "mark",
    "undo",
    "case",
    "transpose",
    "indent",
    "arg",
    "macro",
    "info",
    "minibuf",
    "complete",
    "file",
    "buffer",
    "goto",
    "help",
    "isearch",
    "replace",
    "shell",
    "lsp",
    "fill",
    "narrow",
    "register",
    "window",
    "workflow",
    "session",
    "occur",
    "dired",
    "fuzz",
    "misc",
];

fn cases_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle/cases")
}

fn expected_path(case: &Path) -> PathBuf {
    case.with_extension("expected.json")
}

fn load(path: &Path) -> (Case, Expected) {
    let case = Case::load(path).unwrap_or_else(|e| panic!("{e}"));
    let json_path = expected_path(path);
    let src = std::fs::read_to_string(&json_path)
        .unwrap_or_else(|e| panic!("{}: {e} (run `just oracle`)", json_path.display()));
    let expected: Expected =
        serde_json::from_str(&src).unwrap_or_else(|e| panic!("{}: {e}", json_path.display()));
    // Every field the harness writes must be one `Expected` knows about.
    let raw: serde_json::Value = serde_json::from_str(&src).unwrap();
    let back = serde_json::to_value(&expected).unwrap();
    assert_eq!(
        raw,
        back,
        "{}: fields differ from Expected",
        json_path.display()
    );
    (case, expected)
}

#[test]
fn every_case_parses_and_has_an_expectation() {
    let paths = case_paths(&cases_dir()).unwrap();
    assert!(paths.len() > 100, "only {} cases found", paths.len());
    for path in &paths {
        let (case, expected) = load(path);
        let name = &case.name;
        assert!(!case.description.is_empty(), "{name}: no description");
        assert!(
            GROUPS.iter().any(|g| name.starts_with(&format!("{g}-"))),
            "{name}: name has no known group prefix"
        );
        assert!(case.size.is_none(), "{name}: batch cases have no size");

        let chars = expected.text.chars().count();
        assert!(
            (1..=chars + 1).contains(&expected.point),
            "{name}: point out of range"
        );
        if let Some(mark) = expected.mark {
            assert!((1..=chars + 1).contains(&mark), "{name}: mark out of range");
        }
        assert!(
            !expected.mark_active || expected.mark.is_some(),
            "{name}: active without mark"
        );
        assert!(
            expected.buffers.contains(&expected.buffer),
            "{name}: current buffer not in the buffer list"
        );
        if let Some(mb) = &expected.minibuffer {
            let n = mb.contents.chars().count();
            assert!(
                (1..=n + 1).contains(&mb.point),
                "{name}: minibuffer point out of range"
            );
        }
    }
}

#[test]
fn every_expectation_has_a_case() {
    for entry in std::fs::read_dir(cases_dir()).unwrap() {
        let path = entry.unwrap().path();
        let file = path.file_name().unwrap().to_str().unwrap().to_string();
        if let Some(stem) = file.strip_suffix(".expected.json") {
            assert!(
                path.with_file_name(format!("{stem}.case")).exists(),
                "{file} has no case"
            );
        } else {
            assert!(file.ends_with(".case"), "unexpected file {file}");
        }
    }
}

/// With no keys, the recorded state is the case's starting state, so these
/// cases check that harness.el and `Case::parse` read case files alike.
#[test]
fn keyless_cases_record_the_starting_state() {
    let mut seen = 0;
    for path in case_paths(&cases_dir()).unwrap() {
        let (case, expected) = load(&path);
        if !case.keys.is_empty() {
            continue;
        }
        seen += 1;
        let name = &case.name;
        let files: BTreeMap<String, String> = case
            .files
            .iter()
            .map(|f| (f.path.clone(), f.contents.clone()))
            .collect();
        assert_eq!(expected.files, files, "{name}: files");
        match case.files.first() {
            Some(first) => {
                let base = first.path.rsplit('/').next().unwrap();
                assert_eq!(expected.buffer, base, "{name}: buffer");
                assert_eq!(expected.text, first.contents, "{name}: text");
            }
            None => {
                assert_eq!(expected.buffer, "*scratch*", "{name}: buffer");
                assert_eq!(expected.text, "", "{name}: text");
            }
        }
        assert_eq!(
            expected.point,
            case.point_char().unwrap_or(1),
            "{name}: point"
        );
        assert_eq!(expected.mark, case.mark_char(), "{name}: mark");
        assert!(!expected.mark_active && !expected.modified, "{name}: flags");
        assert!(expected.kill_ring.is_empty() && expected.message.is_none());
        assert!(expected.minibuffer.is_none() && !expected.exited);
    }
    assert!(seen >= 5, "only {seen} keyless cases");
}
