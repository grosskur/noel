//! Runs the Emacs batch oracle cases (design §24.4) through headless noel
//! and compares the results with what the oracle Emacs recorded.
//!
//! `ORACLE_CASES=dir` runs the cases in another directory, and
//! `ORACLE_FILTER=substring` runs only matching cases.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use noel_core::editor::{Editor, Options, Paths};
use noel_core::frontend::Event;
use noel_core::key::parse_keys;
use noel_core::testing::{HeadlessFrontend, TempDir};
use noel_oracle::{Case, Expected, MinibufferState, case_paths};

fn cases_dir() -> PathBuf {
    match std::env::var_os("ORACLE_CASES") {
        Some(d) => PathBuf::from(d),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle/cases"),
    }
}

/// Every file under `dir`, by relative path.
fn read_files(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = p.strip_prefix(dir).unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(s) = std::fs::read_to_string(&p) {
                out.insert(name, s);
            }
        }
    }
    out
}

/// What the oracle records, read from noel.
fn snapshot(ed: &Editor, dir: &Path) -> Expected {
    // The directory, and its name, which eglot calls the project's.
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let sub = |s: &str| {
        s.replace(&dir.to_string_lossy().into_owned(), "<dir>")
            .replace(&name, "<dir-name>")
    };
    // `minibuffer-selected-window`, which is nil unless the minibuffer's
    // window is selected.
    let win = match &ed.mini {
        Some(m) if ed.selected == ed.mini_window => m.selected_window,
        _ => ed.selected,
    };
    let b = ed.win(win).buffer;
    let buf = ed.buf(b);
    let pt = if win == ed.selected {
        buf.point()
    } else {
        ed.window_point(win)
    };
    let t = &buf.text;
    let minibuffer = ed.mini.as_ref().map(|m| {
        let mb = ed.buf(ed.minibuffer);
        let contents = mb.contents();
        let before = sub(&contents[..mb.point()]);
        MinibufferState {
            prompt: sub(&m.prompt),
            contents: sub(&contents),
            point: before.chars().count() + 1,
        }
    });
    // Positions count in the text with the directory replaced.
    let contents = buf.contents();
    let pos = |p: usize| sub(&contents[..p.min(contents.len())]).chars().count() + 1;
    let _ = t;
    Expected {
        buffer: sub(&buf.name),
        text: sub(&contents),
        point: pos(pt),
        mark: buf.mark_pos().map(pos),
        mark_active: buf.mark_active,
        modified: buf.is_modified(),
        kill_ring: ed.kill_ring.entries().map(str::to_string).collect(),
        message: ed
            .echo
            .message
            .clone()
            .or_else(|| {
                ed.echo
                    .minibuffer_message
                    .as_ref()
                    .map(|(m, _)| m.trim_start().to_string())
            })
            .as_deref()
            .map(sub),
        buffers: ed
            .buffer_list
            .iter()
            .map(|&b| ed.buf(b).name.clone())
            .filter(|n| !n.starts_with(' '))
            .map(|n| sub(&n))
            .collect(),
        files: read_files(dir),
        minibuffer,
        exited: ed.exiting.is_some(),
        server_text: None,
    }
}

/// The text the fake server started for a case, `sid`, holds for its
/// first file, if that server still runs: the harness asks only the one
/// it started.
fn server_text(
    ed: &mut Editor,
    dir: &Path,
    case: &Case,
    sid: Option<noel_core::lsp::ServerId>,
) -> Option<String> {
    let sid = sid?;
    let first = case.files.first()?;
    let uri = noel_lsp::path_to_uri(&dir.join(&first.path));
    ed.lsp.servers.get(&sid)?;
    let docs = noel_core::lsp::request(ed, sid, "noel/documents", noel_lsp::Value::Null).ok()?;
    let sub = |s: &str| s.replace(&dir.to_string_lossy().into_owned(), "<dir>");
    docs[uri.as_str()]["text"].as_str().map(sub)
}

fn run_case(case: &Case) -> Expected {
    let dir = TempDir::new("oracle");
    // The fake server's script lives outside the case directory, whose
    // files are recorded.
    let scripts = TempDir::new("oracle-server");
    for f in &case.files {
        let p = dir.path().join(&f.path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, &f.contents).unwrap();
    }
    let frontend = HeadlessFrontend::new(80, 24);
    let options = Options {
        cwd: dir.path().to_path_buf(),
        no_config: true,
        text_mode_only: true,
        processors: Some(4),
        batch_display: true,
        paths: Paths {
            state_dir: None,
            config_file: None,
            home: Some(PathBuf::from("/nonexistent-home")),
        },
    };
    let mut ed = Editor::new(Box::new(frontend.clone()), options);
    let mut started = None;
    for b in ed.buffer_list.clone() {
        ed.buf_mut(b).default_directory = dir.path().to_path_buf();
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
        let path = scripts.path().join("script.json");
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
        ed.visit_startup_file(&dir.path().join(&first.path), None)
            .expect("visit");
        ed.clear_message();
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
        // A case with a server starts it for the file, as `M-x eglot`
        // does, before the keys (the harness's `eglot` call).
        if case.server.is_some() {
            noel_core::lsp::eglot(&mut ed, noel_core::command::PrefixArg::None)
                .unwrap_or_else(|e| panic!("{}: eglot: {e:?}", case.name));
            noel_core::lsp::sync_all(&mut ed, std::time::Duration::from_secs(10));
            ed.clear_message();
            started = ed.lsp.servers.keys().next().copied();
        }
    }
    // `<wait>` waits for the server, as the harness's does: everything
    // it sent before is handled by then. The keys between are run in
    // turn.
    let words: Vec<&str> = case.keys.split_whitespace().collect();
    let segments: Vec<String> = words
        .split(|w| *w == "<wait>")
        .map(|ws| ws.join(" "))
        .collect();
    let captured = std::rc::Rc::new(std::cell::RefCell::new(None));
    for (i, seg) in segments.iter().enumerate() {
        let last = i + 1 == segments.len();
        {
            let keys = parse_keys(seg).unwrap_or_else(|e| panic!("{}: {e}", case.name));
            let mut s = frontend.state.borrow_mut();
            for k in keys {
                s.queue.push_back(Event::Key(k));
            }
        }
        if last {
            let c2 = captured.clone();
            let dpath = dir.path().to_path_buf();
            ed.on_input_closed = Some(Box::new(move |ed: &mut Editor| {
                *c2.borrow_mut() = Some(snapshot(ed, &dpath));
            }));
        }
        ed.input_closed = false;
        ed.run();
        if !last {
            // Reading `<wait>' clears the echo area, as reading any key
            // does; what the server's messages show while waiting stays.
            ed.clear_message();
            noel_core::lsp::sync_all(&mut ed, std::time::Duration::from_secs(10));
        }
    }
    let got = captured.borrow_mut().take();
    let mut got = got.unwrap_or_else(|| snapshot(&ed, dir.path()));
    ed.input_closed = false;
    got.server_text = server_text(&mut ed, dir.path(), case, started);
    got
}

fn diff(want: &Expected, got: &Expected) -> Vec<String> {
    let mut d = Vec::new();
    macro_rules! field {
        ($f:ident) => {
            if want.$f != got.$f {
                d.push(format!(
                    "  {}: want {:?}\n  {}  got  {:?}",
                    stringify!($f),
                    want.$f,
                    " ".repeat(stringify!($f).len()),
                    got.$f
                ));
            }
        };
    }
    field!(buffer);
    field!(text);
    field!(point);
    field!(mark);
    field!(mark_active);
    field!(modified);
    field!(kill_ring);
    field!(message);
    field!(buffers);
    field!(files);
    field!(minibuffer);
    field!(exited);
    field!(server_text);
    d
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
fn oracle_cases() {
    let dir = cases_dir();
    let Ok(paths) = case_paths(&dir) else {
        eprintln!("no oracle cases in {}", dir.display());
        return;
    };
    let filter = std::env::var("ORACLE_FILTER").ok();
    let mut failures = Vec::new();
    let mut ran = 0;
    let mut diverged = 0;
    let known = known_divergences(&dir);
    for path in paths {
        let case = Case::load(&path).unwrap();
        if filter
            .as_ref()
            .is_some_and(|f| !case.name.contains(f.as_str()))
        {
            continue;
        }
        let exp_path = path.with_extension("expected.json");
        let Ok(json) = std::fs::read_to_string(&exp_path) else {
            continue;
        };
        let want: Expected =
            serde_json::from_str(&json).unwrap_or_else(|e| panic!("{}: {e}", exp_path.display()));
        ran += 1;
        let got = std::panic::catch_unwind(|| run_case(&case));
        match got {
            Ok(got) => {
                let d = diff(&want, &got);
                if let Some(reason) = known.get(&case.name) {
                    diverged += 1;
                    if d.is_empty() {
                        failures.push(format!("{}: listed in known-divergences.txt ({reason}) but now matches Emacs; remove it", case.name));
                    }
                    continue;
                }
                if !d.is_empty() {
                    failures.push(format!(
                        "{} ({}): {}\n{}",
                        case.name,
                        case.keys,
                        case.description,
                        d.join("\n")
                    ));
                }
            }
            Err(p) => {
                let msg = p
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                failures.push(format!("{} ({}): panicked: {msg}", case.name, case.keys));
            }
        }
    }
    if !failures.is_empty() {
        let report = failures.join("\n\n");
        let out = std::env::temp_dir().join("noel-oracle-failures.txt");
        let _ = std::fs::write(&out, &report);
        panic!(
            "{} of {ran} oracle cases failed (full list in {}):\n\n{}",
            failures.len(),
            out.display(),
            report
        );
    }
    eprintln!(
        "{} oracle cases match Emacs; {diverged} are known divergences",
        ran - diverged
    );
}
