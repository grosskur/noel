//! Runs the terminal oracle cases (design §24.5) through headless gmacs
//! and compares the screens with what Emacs 30.1 `-nw` showed.
//!
//! `ORACLE_TTY_FILTER=substring` runs only matching cases.

use std::path::{Path, PathBuf};

use gmacs_core::editor::{Editor, Options, Paths};
use gmacs_core::frontend::Event;
use gmacs_core::key::parse_keys;
use gmacs_core::testing::{HeadlessFrontend, TempDir};
use gmacs_oracle::{Case, TtyExpected, case_paths, mask_screen};

fn cases_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle-tty/cases")
}

/// Runs a case and returns the masked screen and the cursor.
pub fn run_case(case: &Case) -> (String, Option<(u16, u16)>) {
    run_case_with(case, |_| {})
}

/// Runs a case, calling `setup` before the keys are typed.
fn run_case_with(case: &Case, setup: impl FnOnce(&mut Editor)) -> (String, Option<(u16, u16)>) {
    let dir = TempDir::new("oracle-tty");
    for f in &case.files {
        let p = dir.path().join(&f.path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, &f.contents).unwrap();
    }
    let (cols, rows) = case.size.unwrap_or((80, 24));
    let frontend = HeadlessFrontend::new(cols, rows);
    // The terminal oracle waits for Emacs to go idle after each key.
    frontend.state.borrow_mut().idle_between_events = true;
    let options = Options {
        cwd: dir.path().to_path_buf(),
        no_config: true,
        paths: Paths {
            state_dir: None,
            config_file: None,
            home: Some(dir.path().to_path_buf()),
        },
    };
    let mut ed = Editor::new(Box::new(frontend.clone()), options);
    for b in ed.buffer_list.clone() {
        ed.buf_mut(b).default_directory = dir.path().to_path_buf();
    }
    if let Some(first) = case.files.first() {
        ed.visit_startup_file(&dir.path().join(&first.path), None)
            .expect("visit");
        if let Some(p) = case.point {
            ed.set_point(p);
        }
        if let Some(m) = case.mark {
            ed.cur_mut().set_mark_pos(m);
        }
    }
    ed.redisplay();
    setup(&mut ed);
    {
        let keys = parse_keys(&case.keys).unwrap_or_else(|e| panic!("{}: {e}", case.name));
        let mut s = frontend.state.borrow_mut();
        for k in keys {
            s.queue.push_back(Event::Key(k));
        }
    }
    // Capture the screen when the keys run out, before a prompt that is
    // still open unwinds.
    let captured = std::rc::Rc::new(std::cell::RefCell::new(None));
    let c2 = captured.clone();
    ed.on_input_closed = Some(Box::new(move |ed: &mut Editor| {
        ed.expire_timed_messages();
        ed.redisplay();
        *c2.borrow_mut() = ed.last_grid.clone();
    }));
    ed.run();
    let grid = captured.borrow_mut().take().expect("a frame");
    (mask_screen(&grid.to_text()), grid.cursor)
}

/// Cases listed in `known-divergences.txt` next to the cases directory.
fn known_divergences(cases: &Path) -> std::collections::BTreeMap<String, String> {
    let file = cases.parent().unwrap().join("known-divergences.txt");
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            l.split_once(char::is_whitespace)
                .map(|(n, r)| (n.to_string(), r.trim().to_string()))
        })
        .collect()
}

#[test]
fn oracle_tty_cases() {
    let dir = cases_dir();
    let Ok(paths) = case_paths(&dir) else {
        eprintln!("no terminal oracle cases");
        return;
    };
    let filter = std::env::var("ORACLE_TTY_FILTER").ok();
    let known = known_divergences(&dir);
    let mut failures = Vec::new();
    let mut ran = 0;
    for path in paths {
        let case = Case::load(&path).unwrap();
        if filter
            .as_ref()
            .is_some_and(|f| !case.name.contains(f.as_str()))
        {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(path.with_extension("expected.txt")) else {
            continue;
        };
        let want = TtyExpected::parse(&src).unwrap_or_else(|e| panic!("{}: {e}", case.name));
        ran += 1;
        let got = std::panic::catch_unwind(|| run_case(&case));
        let Ok((screen, cursor)) = got else {
            failures.push(format!("{}: panicked", case.name));
            continue;
        };
        let want_cursor = Some(want.cursor);
        let differs = screen != want.screen || cursor != want_cursor;
        if let Some(reason) = known.get(&case.name) {
            if !differs {
                failures.push(format!("{}: listed in known-divergences.txt ({reason}) but now matches Emacs; remove it", case.name));
            }
            continue;
        }
        if differs {
            let mut d = format!("{} ({}): {}\n", case.name, case.keys, case.description);
            for (i, (w, g)) in want.screen.lines().zip(screen.lines()).enumerate() {
                if w != g {
                    d.push_str(&format!("  row {i:2} want |{w}|\n         got  |{g}|\n"));
                }
            }
            if want.screen.lines().count() != screen.lines().count() {
                d.push_str(&format!(
                    "  rows: want {} got {}\n",
                    want.screen.lines().count(),
                    screen.lines().count()
                ));
            }
            if cursor != want_cursor {
                d.push_str(&format!("  cursor: want {want_cursor:?} got {cursor:?}\n"));
            }
            failures.push(d);
        }
    }
    if !failures.is_empty() {
        let report = failures.join("\n");
        let out = std::env::temp_dir().join("gmacs-oracle-tty-failures.txt");
        let _ = std::fs::write(&out, &report);
        panic!(
            "{} of {ran} terminal oracle cases failed (full list in {}):\n\n{}",
            failures.len(),
            out.display(),
            report
        );
    }
    eprintln!(
        "{} terminal oracle cases match Emacs; {} are known divergences",
        ran - known.len().min(ran),
        known.len().min(ran)
    );
}

/// `echo-long-message-80x24` needs `M-:`, which gmacs doesn't have; this
/// shows the message it echoes directly and compares the recorded screen.
#[test]
fn long_message_matches_recording() {
    let dir = cases_dir();
    let path = dir.join("echo-long-message-80x24.case");
    let mut case = Case::load(&path).unwrap();
    case.keys.clear();
    let src = std::fs::read_to_string(path.with_extension("expected.txt")).unwrap();
    let want = TtyExpected::parse(&src).unwrap();
    let (screen, cursor) = run_case_with(&case, |ed| {
        ed.message(format!("\"{}\"", "m".repeat(200)));
    });
    assert_eq!(screen, want.screen);
    assert_eq!(cursor, Some(want.cursor));
}
