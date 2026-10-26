//! Checks the terminal oracle's committed cases and recordings
//! (`tests/oracle-tty/cases`) without running Emacs.

use std::path::{Path, PathBuf};

use gmacs_oracle::kbd::parse_keys;
use gmacs_oracle::{Case, TtyExpected, case_paths, mask_screen};

const SIZES: [(u16, u16); 3] = [(80, 24), (100, 30), (200, 50)];

fn cases_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle-tty/cases")
}

/// True if `row` has an unmasked clock such as `6:33PM`.
fn has_clock(row: &str) -> bool {
    let b = row.as_bytes();
    (0..b.len().saturating_sub(4)).any(|i| {
        b[i].is_ascii_digit()
            && b[i + 1] == b':'
            && b[i + 2].is_ascii_digit()
            && b[i + 3].is_ascii_digit()
            && matches!(b.get(i + 4), Some(b'A' | b'P'))
            && b.get(i + 5) == Some(&b'M')
    })
}

#[test]
fn every_case_parses_and_has_a_recording() {
    let dir = cases_dir();
    let paths = case_paths(&dir).unwrap();
    assert!(paths.len() >= 60, "only {} cases", paths.len());
    for path in &paths {
        let case = Case::load(path).unwrap();
        let what = path.display();
        assert!(!case.description.is_empty(), "{what}: no description");
        let size = case.size.unwrap_or_else(|| panic!("{what}: no `--- size`"));
        assert!(
            SIZES.contains(&size),
            "{what}: {size:?} is not a standard size"
        );
        let suffix = format!("-{}x{}", size.0, size.1);
        assert!(
            case.name.ends_with(&suffix),
            "{what}: name should end in {suffix}"
        );
        parse_keys(&case.keys).unwrap_or_else(|e| panic!("{what}: {e}"));

        let exp_path = dir.join(format!("{}.expected.txt", case.name));
        let src = std::fs::read_to_string(&exp_path)
            .unwrap_or_else(|e| panic!("{}: {e}; run `just oracle-tty`", exp_path.display()));
        let exp = TtyExpected::parse(&src).unwrap_or_else(|e| panic!("{what}: {e}"));
        let (cols, rows) = size;
        assert_eq!(exp.rows().count(), rows as usize, "{what}: row count");
        assert!(
            exp.cursor.0 < cols && exp.cursor.1 < rows,
            "{what}: cursor out of bounds"
        );
        assert_eq!(mask_screen(&exp.screen), exp.screen, "{what}: not masked");
        for row in exp.rows() {
            assert!(!has_clock(row), "{what}: unmasked clock in {row:?}");
            assert!(
                row.chars().count() <= cols as usize * 2,
                "{what}: row too long"
            );
        }
        for a in &exp.attrs {
            assert!(
                a.row < rows && a.start <= a.end && a.end < cols,
                "{what}: bad attrs"
            );
        }
        assert_eq!(exp.to_string(), src, "{what}: not in canonical form");
    }
}

#[test]
fn every_recording_has_a_case() {
    let dir = cases_dir();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if let Some(stem) = name.strip_suffix(".expected.txt") {
            assert!(
                dir.join(format!("{stem}.case")).exists(),
                "{name} has no case"
            );
        } else {
            assert!(name.ends_with(".case"), "unexpected file {name}");
        }
    }
}

#[test]
fn clock_detection() {
    assert!(has_clock("(Text) 6:33PM 0.93 ---"));
    assert!(has_clock("(Text) 12:05AM"));
    assert!(!has_clock("(Text) <time>"));
    assert!(!has_clock("line 12:30"));
}
