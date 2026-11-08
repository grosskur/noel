//! Runs the terminal oracle cases (design §24.5) through headless noel
//! and compares the screens, cursors and display attributes with what
//! the oracle Emacs `-nw` showed.
//!
//! `ORACLE_TTY_FILTER=substring` runs only matching cases.

use std::path::{Path, PathBuf};

use noel_core::editor::{Editor, Options, Paths};
use noel_core::frontend::Event;
use noel_core::grid::{Color, Grid, UnderlineStyle};
use noel_core::key::parse_keys;
use noel_core::testing::{HeadlessFrontend, TempDir};
use noel_oracle::screen::AttrRun;
use noel_oracle::{Case, TtyExpected, case_paths, mask_screen};

fn cases_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle-tty/cases")
}

/// Runs a case and returns the masked screen, the cursor and the
/// attribute runs.
pub fn run_case(case: &Case) -> (String, Option<(u16, u16)>, Vec<AttrRun>) {
    run_case_with(case, |_| {})
}

/// A cell style as the recordings write attributes (`fg=6 bg=236 bold`).
fn style_attrs(st: &noel_core::grid::Style) -> String {
    let color = |c: &Option<Color>| match c {
        None => None,
        Some(Color::Indexed(i)) => Some(i.to_string()),
        Some(Color::Rgb(r, g, b)) => Some(format!("#{r:02x}{g:02x}{b:02x}")),
    };
    let mut parts = Vec::new();
    if let Some(c) = color(&st.fg) {
        parts.push(format!("fg={c}"));
    }
    if let Some(c) = color(&st.bg) {
        parts.push(format!("bg={c}"));
    }
    for (on, name) in [
        (st.bold, "bold"),
        (st.dim, "dim"),
        (st.italic, "italic"),
        (st.underline != UnderlineStyle::None, "underline"),
        (st.inverse, "inverse"),
    ] {
        if on {
            parts.push(name.to_string());
        }
    }
    parts.join(" ")
}

/// The grid's runs of cells with non-default attributes, as the terminal
/// oracle records them.
fn grid_attrs(grid: &Grid) -> Vec<AttrRun> {
    let mut out = Vec::new();
    for row in 0..grid.height {
        let mut run: Option<AttrRun> = None;
        for col in 0..grid.width {
            let cell = grid.cell(col, row);
            if cell.text.is_empty() && col > 0 {
                // The second cell of a wide character.
                if let Some(r) = &mut run {
                    r.end = col;
                }
                continue;
            }
            let a = style_attrs(&cell.style);
            match &mut run {
                Some(r) if r.attrs == a && r.end + 1 == col => r.end = col,
                _ => {
                    out.extend(run.take());
                    if !a.is_empty() {
                        run = Some(AttrRun {
                            row,
                            start: col,
                            end: col,
                            attrs: a,
                        });
                    }
                }
            }
        }
        out.extend(run);
    }
    out
}

/// Runs a case, calling `setup` before the keys are typed.
fn run_case_with(
    case: &Case,
    setup: impl FnOnce(&mut Editor),
) -> (String, Option<(u16, u16)>, Vec<AttrRun>) {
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
        text_mode_only: true,
        processors: Some(4),
        batch_display: false,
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
        if let Some(m) = case
            .mode
            .as_deref()
            .and_then(noel_core::buffer::Mode::from_command)
        {
            ed.cur_mut().mode = m;
        }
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
        // The runner records Emacs once its output has been quiet for a
        // while after the last key, by when a quick command started with
        // `M-&` has finished.
        ed.wait_for_processes(std::time::Duration::from_millis(300));
        ed.expire_timed_messages();
        ed.redisplay();
        *c2.borrow_mut() = ed.last_grid.clone();
    }));
    ed.run();
    let grid = captured.borrow_mut().take().expect("a frame");
    (mask_screen(&grid.to_text()), grid.cursor, grid_attrs(&grid))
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
    let mut diverged = 0;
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
        let Ok((screen, cursor, attrs)) = got else {
            failures.push(format!("{}: panicked", case.name));
            continue;
        };
        let want_cursor = Some(want.cursor);
        let differs = screen != want.screen || cursor != want_cursor || attrs != want.attrs;
        if let Some(reason) = known.get(&case.name) {
            diverged += 1;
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
            if attrs != want.attrs {
                let show = |a: &AttrRun| format!("{} {}-{} {}", a.row, a.start, a.end, a.attrs);
                for w in want.attrs.iter().filter(|w| !attrs.contains(w)) {
                    d.push_str(&format!("  attrs want {}\n", show(w)));
                }
                for g in attrs.iter().filter(|g| !want.attrs.contains(g)) {
                    d.push_str(&format!("  attrs got  {}\n", show(g)));
                }
            }
            if cursor != want_cursor {
                d.push_str(&format!("  cursor: want {want_cursor:?} got {cursor:?}\n"));
            }
            failures.push(d);
        }
    }
    if !failures.is_empty() {
        let report = failures.join("\n");
        let out = std::env::temp_dir().join("noel-oracle-tty-failures.txt");
        let _ = std::fs::write(&out, &report);
        panic!(
            "{} of {ran} terminal oracle cases failed (full list in {}):\n\n{}",
            failures.len(),
            out.display(),
            report
        );
    }
    eprintln!(
        "{} terminal oracle cases match Emacs; {diverged} are known divergences",
        ran - diverged
    );
}

/// `echo-long-message-80x24` needs `M-:`, which noel doesn't have; this
/// shows the message it echoes directly and compares the recorded screen.
#[test]
fn long_message_matches_recording() {
    let dir = cases_dir();
    let path = dir.join("echo-long-message-80x24.case");
    let mut case = Case::load(&path).unwrap();
    case.keys.clear();
    let src = std::fs::read_to_string(path.with_extension("expected.txt")).unwrap();
    let want = TtyExpected::parse(&src).unwrap();
    let (screen, cursor, _) = run_case_with(&case, |ed| {
        ed.message(format!("\"{}\"", "m".repeat(200)));
    });
    assert_eq!(screen, want.screen);
    assert_eq!(cursor, Some(want.cursor));
}

/// The `shell-output-window-*` cases show `*Shell Command Output*` in text
/// mode, the harness's `major-mode` default, where the author's Emacs and
/// noel use fundamental-mode. Apart from the mode name, which can push
/// the clock off the mode line, the screens must match.
#[test]
fn shell_output_window_matches_but_for_its_mode() {
    let dir = cases_dir();
    for name in ["shell-output-window-80x24", "shell-output-window-200x50"] {
        let path = dir.join(format!("{name}.case"));
        let case = Case::load(&path).unwrap();
        let src = std::fs::read_to_string(path.with_extension("expected.txt")).unwrap();
        let want = TtyExpected::parse(&src).unwrap();
        let (screen, cursor, _) = run_case(&case);
        assert_eq!(
            screen.lines().count(),
            want.screen.lines().count(),
            "{name}"
        );
        for (g, w) in screen.lines().zip(want.screen.lines()) {
            match (g.rsplit_once("(Fundamental"), w.rsplit_once("(Text")) {
                (Some((g0, g1)), Some((w0, w1))) if w.contains("*Shell Command Output*") => {
                    assert_eq!(g0, w0, "{name}");
                    assert!(
                        w1.starts_with(g1.trim_end_matches(" <time>")),
                        "{name}: {g}"
                    );
                }
                _ => assert_eq!(g, w, "{name}"),
            }
        }
        assert_eq!(cursor, Some(want.cursor), "{name}");
    }
}

#[test]
fn markdown_matches_but_for_outline_minor_mode() {
    // markdown-ts-mode turns on outline-minor-mode, whose lighter noel's
    // mode line doesn't have; the rest of the screen, its faces included,
    // is the same.
    let name = "syntax-markdown-80x24";
    let path = cases_dir().join(format!("{name}.case"));
    let case = Case::load(&path).unwrap();
    let src = std::fs::read_to_string(path.with_extension("expected.txt")).unwrap();
    let want = TtyExpected::parse(&src).unwrap();
    let (screen, cursor, attrs) = run_case(&case);
    // The mode line's dashes fill the space the lighter left.
    assert_eq!(
        screen,
        want.screen.replace("(Markdown Outl) ", "(Markdown) -----")
    );
    assert_eq!(cursor, Some(want.cursor));
    let mode_line = want
        .screen
        .lines()
        .position(|l| l.contains("(Markdown Outl)"))
        .unwrap() as u16;
    let rows = |a: &[AttrRun]| -> Vec<String> {
        a.iter()
            .filter(|r| r.row != mode_line)
            .map(|r| format!("{} {}-{} {}", r.row, r.start, r.end, r.attrs))
            .collect()
    };
    assert_eq!(rows(&attrs), rows(&want.attrs));
}

#[test]
fn diff_follow_matches_but_for_diff_faces() {
    let dir = cases_dir();
    for name in ["diff-follow-80x24", "diff-follow-toggle-80x24"] {
        let path = dir.join(format!("{name}.case"));
        let case = Case::load(&path).unwrap();
        let src = std::fs::read_to_string(path.with_extension("expected.txt")).unwrap();
        let want = TtyExpected::parse(&src).unwrap();
        let (screen, cursor, _) = run_case(&case);
        assert_eq!(screen, want.screen, "{name}");
        assert_eq!(cursor, Some(want.cursor), "{name}");
    }
}

/// Prints a case's screen and attributes as noel renders them, for
/// debugging: `CASE=name cargo test -p noel-core --test oracle_tty
/// dump_case -- --ignored --nocapture`.
#[test]
#[ignore]
fn dump_case() {
    let name = std::env::var("CASE").unwrap();
    let case = Case::load(&cases_dir().join(format!("{name}.case"))).unwrap();
    let (screen, cursor, attrs) = run_case(&case);
    println!("{screen}{cursor:?}");
    for a in attrs {
        println!("{} {}-{} {}", a.row, a.start, a.end, a.attrs);
    }
}
