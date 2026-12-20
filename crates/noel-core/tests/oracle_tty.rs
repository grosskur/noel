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
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    for f in &case.files {
        let p = home.join(&f.path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, &f.contents).unwrap();
    }
    let (cols, rows) = case.size.unwrap_or((80, 24));
    let frontend = HeadlessFrontend::new(cols, rows);
    // The terminal oracle waits for Emacs to go idle after each key.
    frontend.state.borrow_mut().idle_between_events = true;
    let options = Options {
        cwd: home.clone(),
        no_config: true,
        text_mode_only: true,
        processors: Some(4),
        batch_display: false,
        paths: Paths {
            state_dir: None,
            config_file: None,
            home: Some(home.clone()),
        },
    };
    let mut ed = Editor::new(Box::new(frontend.clone()), options);
    for b in ed.buffer_list.clone() {
        ed.buf_mut(b).default_directory = home.clone();
    }
    // The case's settings, as the config's [settings] would set them.
    for (name, value) in &case.settings {
        let id = noel_core::settings::SettingId::from_name(name)
            .unwrap_or_else(|| panic!("{}: no setting {name}", case.name));
        let v = id
            .parse_emacs(value)
            .unwrap_or_else(|e| panic!("{}: {name}: {e}", case.name));
        ed.settings.user.insert(id, v);
    }
    if let Some(script) = &case.server {
        let path = dir.path().join("script.json");
        std::fs::write(&path, script).unwrap();
        let program = format!(
            "(\"{}\" \"{}\")",
            env!("CARGO_BIN_EXE_noel-fake-lsp"),
            path.display()
        );
        let id = noel_core::settings::SettingId::EglotServerProgram;
        ed.settings
            .user
            .insert(id, id.parse_emacs(&program).unwrap());
    }
    if let Some(first) = case.files.first() {
        ed.visit_startup_file(&home.join(&first.path), None)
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
        if case.server.is_some() {
            noel_core::lsp::eglot(&mut ed, noel_core::command::PrefixArg::None)
                .unwrap_or_else(|e| panic!("{}: eglot: {e:?}", case.name));
            noel_core::lsp::sync_all(&mut ed, std::time::Duration::from_secs(10));
            ed.clear_message();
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
    let has_server = case.server.is_some();
    ed.on_input_closed = Some(Box::new(move |ed: &mut Editor| {
        // The runner records Emacs once its output has been quiet for a
        // while after the last key, by when a quick command started with
        // `M-&` has finished.
        ed.wait_for_processes(std::time::Duration::from_millis(1000));
        if has_server {
            noel_core::lsp::sync_all(ed, std::time::Duration::from_secs(10));
        }
        ed.expire_timed_messages();
        ed.redisplay();
        *c2.borrow_mut() = ed.last_grid.clone();
    }));
    ed.run();
    let grid = captured.borrow_mut().take().expect("a frame");
    (mask_screen(&grid.to_text()), grid.cursor, grid_attrs(&grid))
}

#[path = "support/divergences.rs"]
mod divergences;

#[test]
fn oracle_tty_cases() {
    let dir = cases_dir();
    let paths = case_paths(&dir).unwrap();
    assert!(!paths.is_empty(), "no cases in {}", dir.display());
    let filter = std::env::var("ORACLE_TTY_FILTER").ok();
    let mut known = divergences::load(&dir);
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
        let exp_path = path.with_extension("expected.txt");
        let src = std::fs::read_to_string(&exp_path)
            .unwrap_or_else(|e| panic!("{}: {e}", exp_path.display()));
        let want = TtyExpected::parse(&src).unwrap_or_else(|e| panic!("{}: {e}", case.name));
        ran += 1;
        #[cfg(debug_assertions)]
        let _trace = noel_core::testing::CommandTrace::start("tty", &case.name);
        let got = std::panic::catch_unwind(|| run_case(&case));
        let Ok((screen, cursor, attrs)) = got else {
            failures.push(format!("{}: panicked", case.name));
            continue;
        };
        let want_cursor = Some(want.cursor);
        let differs = screen != want.screen || cursor != want_cursor || attrs != want.attrs;
        if let Some(allowed) = known.get_mut(&case.name) {
            diverged += 1;
            let fields = |screen: &str, attrs: &[AttrRun], cursor: Option<(u16, u16)>| {
                let mut fields = serde_json::json!({"cursor":cursor});
                for (i, row) in screen.lines().enumerate() {
                    fields[format!("row {i:02}")] = row.into();
                }
                for a in attrs {
                    let k = format!("attributes {:02}", a.row);
                    if fields[&k].is_null() {
                        fields[&k] = serde_json::json!([]);
                    }
                    fields[&k]
                        .as_array_mut()
                        .unwrap()
                        .push(format!("{}-{} {}", a.start, a.end, a.attrs).into());
                }
                fields
            };
            divergences::check(
                &case.name,
                allowed,
                fields(&want.screen, &want.attrs, want_cursor),
                fields(&screen, &attrs, cursor),
                &mut failures,
            );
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
    divergences::report("oracle_tty", &known);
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

#[test]
fn markdown_autolinks_match_but_for_html_faces() {
    let name = "markdown-hide-markup-autolinks-80x24";
    let path = cases_dir().join(format!("{name}.case"));
    let case = Case::load(&path).unwrap();
    let src = std::fs::read_to_string(path.with_extension("expected.txt")).unwrap();
    let want = TtyExpected::parse(&src).unwrap();
    let (screen, cursor, _) = run_case(&case);
    assert_eq!(screen, want.screen);
    assert_eq!(cursor, Some(want.cursor));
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
