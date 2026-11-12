//! Runs the Emacs batch oracle cases (design §24.4) through headless noel
//! and compares the results with what the oracle Emacs recorded.
//!
//! `ORACLE_CASES=dir` runs the cases in another directory, and
//! `ORACLE_FILTER=substring` runs only matching cases.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use noel_core::editor::{Editor, Options, Paths};
use noel_core::frontend::Event;
use noel_core::testing::{HeadlessFrontend, TempDir, parse_keys_with_wait};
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
    // `<wait>` is a key bound to `harness-wait`, as in the harness.
    if case.server.is_some() {
        noel_core::testing::bind_wait(&mut ed);
    }
    {
        let keys =
            parse_keys_with_wait(&case.keys).unwrap_or_else(|e| panic!("{}: {e}", case.name));
        let mut s = frontend.state.borrow_mut();
        s.queue.extend(keys.into_iter().map(Event::Key));
    }
    let captured = std::rc::Rc::new(std::cell::RefCell::new(None));
    let c2 = captured.clone();
    let dpath = dir.path().to_path_buf();
    ed.on_input_closed = Some(Box::new(move |ed: &mut Editor| {
        *c2.borrow_mut() = Some(snapshot(ed, &dpath));
    }));
    ed.input_closed = false;
    ed.run();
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

/// Random keys typed at noel and at the oracle Emacs (design §24.9), by
/// `just oracle-fuzz`: where the hand-written cases check what someone
/// thought to check, these check what nobody did.
///
/// Each case is a short text, point somewhere in it, and a few of the
/// editing keys the batch oracle can judge in text mode. The oracle
/// Emacs records it, noel runs it, and a case they disagree on is
/// shortened a key at a time, recording again each time, until every
/// key left is needed. Cases shortened to the same keys are one
/// finding, written to `target/oracle-fuzz` as a case and its
/// recording, to move into `tests/oracle/cases` with the fix.
///
/// `NOEL_FUZZ_SEED` is the first case's seed and `NOEL_FUZZ_CASES` how
/// many there are; `NOEL_ORACLE_EMACS` is the Emacs to ask.
mod fuzz {
    use super::*;
    use std::process::{Command, Stdio};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    /// Texts with words, sentences, paragraphs, parentheses, indentation
    /// and characters wider than a byte. No line reaches the window's
    /// width, where batch Emacs, with no window, moves by lines of text
    /// and noel by lines of the screen.
    const TEXTS: &[&str] = &[
        "The quick brown fox jumps over the lazy dog.  It was (very) quick; the\n\
         dog was not.  Is that so?  Yes.\n\nSecond paragraph here, with a list: one, two, three.\n\
         And some \"quoted\ntext\" too.\n\n    indented line\n\tTabbed line\n\nlast paragraph, no newline",
        "foo(bar, baz[1], {a: b})\n  (nested (parens (go here)) and more)\n\
         x = \"a string (with parens)\" + 'c'\n\n\n\nword-with-dashes and under_scores\n\
         CamelCase and ALLCAPS\nend.\n",
        "café naïve 漢字 テスト — em dash… and émoji 👍 ok\nline two\n\n  third   with   spaces   \n",
        "one\n",
        "a b c d e f g h i j k l m n o p q r s t u v w x y z a b c d e f\nshort\n\n\nlast\n",
        "",
    ];

    /// Keys that set the mark and may leave it active.
    const MARK: &[&str] = &[
        "C-SPC",
        "C-SPC C-SPC",
        "C-x C-x",
        "C-x h",
        "M-@",
        "M-h",
        "C-M-SPC",
        "C-u C-SPC",
    ];

    /// Undo, alone and in the sequences that make it redo.
    const UNDO: &[&str] = &[
        "C-/",
        "C-/",
        "C-/ C-/",
        "C-/ C-/ C-/",
        "C-/ C-?",
        "C-/ C-f C-/",
        "C-?",
    ];

    /// Prefix arguments, which need a command after them.
    const PREFIX: &[&str] = &["C-u", "C-u 3", "C-u 0", "M--", "M-2", "C-u - 2"];

    /// Commands that prompt for nothing and show no window, so that a
    /// case ends at the top level with only the buffer to compare.
    const KEYS: &[&str] = &[
        // Motion.
        "C-f",
        "C-f",
        "C-b",
        "C-b",
        "C-n",
        "C-n",
        "C-p",
        "C-p",
        "C-a",
        "C-e",
        "M-f",
        "M-f",
        "M-b",
        "M-b",
        "M-a",
        "M-e",
        "M-{",
        "M-}",
        "M-<",
        "M->",
        "M-m",
        "C-M-f",
        "C-M-b",
        "C-M-u",
        "C-M-d",
        "C-M-n",
        "C-M-p",
        // Inserting.
        "a",
        "b",
        "SPC",
        "SPC",
        "RET",
        "RET",
        "x",
        "(",
        ")",
        ".",
        ",",
        "Z",
        "é",
        "TAB",
        "C-j",
        "C-o",
        "C-M-o",
        "M-i",
        "M-j",
        "C-q a",
        "M-/",
        // Deleting and killing.
        "DEL",
        "DEL",
        "C-d",
        "C-d",
        "M-d",
        "M-DEL",
        "C-k",
        "C-k",
        "C-k C-k",
        "M-\\",
        "M-SPC",
        "C-x C-o",
        "M-^",
        "M-z o",
        "C-w",
        "M-w",
        "C-M-w",
        "C-M-k",
        // Yanking: M-y only after a yank, as alone it asks which kill.
        "C-y",
        "C-y",
        "C-y M-y",
        "C-y M-y M-y",
        // Changing.
        "C-t",
        "M-t",
        "C-x C-t",
        "C-M-t",
        "M-u",
        "M-l",
        "M-c",
        "M-q",
        // Information, for its messages.
        "M-=",
        "C-x =",
        "C-g",
    ];

    /// xorshift64.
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

        fn pick(&mut self, v: &[&'static str]) -> &'static str {
            v[self.below(v.len())]
        }
    }

    /// A text, point as a byte offset in it, and the keys, in the units
    /// they were chosen in.
    #[derive(Clone)]
    struct Random {
        text: &'static str,
        point: usize,
        keys: Vec<&'static str>,
    }

    impl Random {
        fn new(seed: u64) -> Random {
            let mut rng = Rng::new(seed);
            let text = rng.pick(TEXTS);
            let starts: Vec<usize> = text
                .char_indices()
                .map(|(i, _)| i)
                .chain([text.len()])
                .collect();
            let point = starts[rng.below(starts.len())];
            let mut keys = Vec::new();
            // Undo with the region active is undo in the region, which
            // noel doesn't have (design §8.4): C-g goes first.
            let mut region = false;
            for _ in 0..3 + rng.below(12) {
                match rng.below(100) {
                    0..=7 => {
                        keys.push(rng.pick(MARK));
                        region = true;
                    }
                    8..=17 => {
                        if std::mem::take(&mut region) {
                            keys.push("C-g");
                        }
                        keys.push(rng.pick(UNDO));
                    }
                    18..=24 => {
                        keys.push(rng.pick(PREFIX));
                        keys.push(rng.pick(KEYS));
                    }
                    _ => keys.push(rng.pick(KEYS)),
                }
            }
            Random { text, point, keys }
        }

        /// The case file (`tests/oracle/README.md`).
        fn source(&self) -> String {
            let (before, after) = self.text.split_at(self.point);
            let eof = if self.text.ends_with('\n') {
                ""
            } else {
                "<eof>\n"
            };
            format!(
                "# Random keys (just oracle-fuzz)\n--- file t.txt\n{before}<point>{after}{eof}--- keys\n{}\n",
                self.keys.join(" ")
            )
        }
    }

    /// What the oracle Emacs records for the case in `path`, or `None`
    /// if the harness won't take it (keys that end in a prefix argument,
    /// say) or Emacs doesn't finish.
    fn record(emacs: &Path, path: &Path) -> Option<Expected> {
        let out = path.with_extension("expected.json");
        let _ = std::fs::remove_file(&out);
        let harness = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle/harness.el");
        let mut child = Command::new(emacs)
            .args(["-Q", "--batch", "-l"])
            .arg(harness)
            .arg(path)
            .arg(&out)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|e| panic!("{}: {e}", emacs.display()));
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) | Err(_) => return None,
                Ok(None) if started.elapsed() > Duration::from_secs(60) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        serde_json::from_str(&std::fs::read_to_string(&out).ok()?).ok()
    }

    /// How noel differs from Emacs on `random`, written as a case in
    /// `dir`: nothing if it doesn't, or if Emacs won't record it.
    fn divergence(emacs: &Path, dir: &Path, name: &str, random: &Random) -> Vec<String> {
        let source = random.source();
        let path = dir.join(format!("{name}.case"));
        std::fs::write(&path, &source).unwrap();
        let Some(want) = record(emacs, &path) else {
            return Vec::new();
        };
        // A line as wide as the window may have been made, and moved
        // over by lines of the screen.
        if want.text.lines().any(|l| l.chars().count() >= 72) {
            return Vec::new();
        }
        let case = Case::parse(name, &source).unwrap_or_else(|e| panic!("{source}: {e}"));
        match std::panic::catch_unwind(|| run_case(&case)) {
            Ok(got) => diff(&want, &got),
            Err(_) => vec!["  noel panicked".to_string()],
        }
    }

    #[test]
    #[ignore = "asks the oracle Emacs: run it with `just oracle-fuzz`"]
    fn random_keys_match_emacs() {
        let number = |name: &str, default: u64| match std::env::var(name) {
            Ok(v) => v
                .parse()
                .unwrap_or_else(|_| panic!("{name}: not a number: {v}")),
            Err(_) => default,
        };
        let first = number("NOEL_FUZZ_SEED", 1);
        let cases = number("NOEL_FUZZ_CASES", 500);
        let emacs = PathBuf::from(
            std::env::var("NOEL_ORACLE_EMACS").unwrap_or_else(|_| "/opt/bin/emacs".to_string()),
        );
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/oracle-fuzz");
        std::fs::create_dir_all(&out).unwrap();
        // noel's panics are findings, reported with their keys.
        std::panic::set_hook(Box::new(|_| {}));

        // The keys each divergence was shortened to: how many cases came
        // to them, and the first, with its differences.
        type Found = BTreeMap<String, (usize, u64, Random, Vec<String>)>;
        let found: Mutex<Found> = Mutex::new(BTreeMap::new());
        let diverged = AtomicU64::new(0);
        let next = AtomicU64::new(0);
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
        std::thread::scope(|scope| {
            for worker in 0..workers {
                let (found, diverged, next, emacs) = (&found, &diverged, &next, &emacs);
                scope.spawn(move || {
                    let dir = TempDir::new("oracle-fuzz");
                    let name = format!("w{worker}");
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= cases {
                            break;
                        }
                        let seed = first.wrapping_add(i);
                        let mut random = Random::new(seed);
                        let mut d = divergence(emacs, dir.path(), &name, &random);
                        if d.is_empty() {
                            continue;
                        }
                        diverged.fetch_add(1, Ordering::Relaxed);
                        // Shorten it, from the last key back.
                        let mut k = random.keys.len();
                        while k > 0 {
                            k -= 1;
                            let mut shorter = random.clone();
                            shorter.keys.remove(k);
                            let ds = divergence(emacs, dir.path(), &name, &shorter);
                            if !ds.is_empty() {
                                (random, d) = (shorter, ds);
                            }
                        }
                        let mut found = found.lock().unwrap();
                        let e = found
                            .entry(random.keys.join(" "))
                            .or_insert((0, seed, random, d));
                        e.0 += 1;
                    }
                });
            }
        });
        let _ = std::panic::take_hook();

        let mut found: Vec<_> = found.into_inner().unwrap().into_values().collect();
        if found.is_empty() {
            eprintln!("{cases} random cases, from seed {first}, match Emacs");
            return;
        }
        found.sort_by_key(|(count, seed, _, _)| (std::cmp::Reverse(*count), *seed));
        let mut report = Vec::new();
        for (count, seed, random, _) in &found {
            // Recorded once more, under the name it keeps.
            let name = format!("fuzz-{seed}");
            let d = divergence(&emacs, &out, &name, random);
            report.push(format!(
                "{name} ({}), from {count} cases, at {:?} in {:?}\n{}",
                random.keys.join(" "),
                random.point,
                random.text,
                d.join("\n")
            ));
        }
        panic!(
            "{} of {cases} random cases (seeds {first} to {}) differ from Emacs, {} once \
             shortened; their cases are in {}:\n\n{}",
            diverged.into_inner(),
            first.wrapping_add(cases).wrapping_sub(1),
            found.len(),
            out.display(),
            report.join("\n\n")
        );
    }
}
