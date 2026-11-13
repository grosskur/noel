//! Indentation round trips (design §24.6): every line of each sample under
//! `tests/indent/samples/` reindents to itself. The samples are
//! formatter-clean: gofmt, rustfmt, dprint, or the formatter's style where
//! the formatter isn't available (see each sample's first comment).

#[path = "indent/common.rs"]
mod common;

use std::path::Path;

use noel_syntax::{Detected, IndentOptions, detect};

#[test]
fn samples_reindent_unchanged() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/indent/samples");
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file() && !p.file_name().unwrap().to_string_lossy().starts_with('.'))
        .collect();
    paths.sort();
    let mut failures = Vec::new();
    let mut checked = 0;
    for path in &paths {
        let src = std::fs::read_to_string(path).unwrap();
        let first = src.lines().next().unwrap_or("");
        let Detected::Lang(lang) = detect(path, first) else {
            panic!("no language for {}", path.display());
        };
        // A tab-indented language must come out the same whatever the
        // tab width.
        let widths: &[usize] = if lang.info().tabs == Some(true) {
            &[8, 4]
        } else {
            &[8]
        };
        for &tw in widths {
            let mut opts = IndentOptions::new(lang, tw);
            // A level is a tab, as gofmt has it.
            if lang.info().tabs == Some(true) {
                opts.offset = tw;
            }
            // dprint's offset, which js-ts-mode's 4 isn't.
            if lang == noel_syntax::Lang::JavaScript {
                opts.offset = 2;
            }
            let r = common::reindent(lang, &src, &opts);
            checked += r.lines;
            let name = path.file_name().unwrap().to_string_lossy();
            for (line, want, got) in r.failures {
                failures.push(format!(
                    "{name}:{line} (tab-width {tw}): want {:?}, have {:?}",
                    common::show(&want),
                    common::show(&got)
                ));
            }
        }
    }
    assert!(checked > 0, "no samples in {}", dir.display());
    assert!(
        failures.is_empty(),
        "{} lines would change:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// noel's own queries are the samples for tree-sitter's queries: every
/// line of each one under `runtime/queries` reindents to itself. Those
/// `just sync-queries` vendors keep their upstream's indentation.
#[test]
fn noels_queries_reindent_unchanged() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime/queries");
    let mut failures = Vec::new();
    let mut checked = 0;
    let mut langs: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    langs.sort();
    for lang_dir in langs {
        let path = lang_dir.join("highlights.scm");
        let src = std::fs::read_to_string(&path).unwrap();
        if src.lines().next().unwrap_or("").contains("vendored by") {
            continue;
        }
        let Detected::Lang(lang) = detect(&path, "") else {
            panic!("no language for {}", path.display());
        };
        let r = common::reindent(lang, &src, &IndentOptions::new(lang, 8));
        checked += r.lines;
        for (line, want, got) in r.failures {
            failures.push(format!(
                "{}:{line}: want {:?}, have {:?}",
                path.display(),
                common::show(&want),
                common::show(&got)
            ));
        }
    }
    assert!(checked > 500, "{checked} lines in {}", dir.display());
    assert!(
        failures.is_empty(),
        "{} lines would change:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
