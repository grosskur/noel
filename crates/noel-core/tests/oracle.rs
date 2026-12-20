//! Runs the Emacs batch oracle cases (design §24.4) through headless noel
//! and compares the results with what the oracle Emacs recorded.
//!
//! `ORACLE_CASES=dir` runs the cases in another directory, and
//! `ORACLE_FILTER=substring` runs only matching cases.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use noel_core::editor::{Editor, Options, Paths};
use noel_core::frontend::Event;
use noel_core::testing::{HeadlessFrontend, TempDir, parse_keys_with_wait, signal_description};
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
    // harness.el uses /tmp too: filename components are dabbrev sources,
    // so a host's TMPDIR (such as macOS's /var/folders/...) changes cases.
    let dir = TempDir::new_in("/tmp", "oracle");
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
    // harness.el clears startup messages before queuing the keys.
    ed.buf_mut(ed.messages).set_contents("");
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

#[path = "support/divergences.rs"]
mod divergences;

#[test]
fn oracle_cases() {
    let dir = cases_dir();
    let paths = case_paths(&dir).unwrap();
    assert!(!paths.is_empty(), "no cases in {}", dir.display());
    let filter = std::env::var("ORACLE_FILTER").ok();
    let mut failures = Vec::new();
    let mut ran = 0;
    let mut diverged = 0;
    let mut known = divergences::load(&dir);
    for path in paths {
        let case = Case::load(&path).unwrap();
        if filter
            .as_ref()
            .is_some_and(|f| !case.name.contains(f.as_str()))
        {
            continue;
        }
        let exp_path = path.with_extension("expected.json");
        let json = std::fs::read_to_string(&exp_path)
            .unwrap_or_else(|e| panic!("{}: {e}", exp_path.display()));
        let mut want: Expected =
            serde_json::from_str(&json).unwrap_or_else(|e| panic!("{}: {e}", exp_path.display()));
        if case.name == "shell-command-signal"
            && let Some(message) = &mut want.message
        {
            // This recording's signal name is Linux's. Emacs and noel
            // both use strsignal, whose wording is platform-dependent.
            *message = message.replace(
                "signal Killed)",
                &format!("signal {})", signal_description(libc::SIGKILL)),
            );
        }
        ran += 1;
        let got = std::panic::catch_unwind(|| run_case(&case));
        match got {
            Ok(got) => {
                let d = diff(&want, &got);
                if let Some(allowed) = known.get_mut(&case.name) {
                    diverged += 1;
                    divergences::check(
                        &case.name,
                        allowed,
                        serde_json::json!(want),
                        serde_json::json!(got),
                        &mut failures,
                    );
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
    divergences::report("oracle", &known);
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
/// `NOEL_FUZZ_PROFILE` names what the cases are about (`modes` for a
/// language's buffer), and `NOEL_FUZZ_MODE` the one mode that profile's
/// buffers are in (`lua-ts-mode`), in place of any of them.
mod fuzz {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc::{self, Receiver};
    use std::time::{Duration, Instant};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Profile {
        All,
        Text,
        Modes,
        Minibuffer,
        Windows,
    }

    impl Profile {
        fn from_env() -> Profile {
            match std::env::var("NOEL_FUZZ_PROFILE")
                .unwrap_or_else(|_| "all".to_string())
                .as_str()
            {
                "text" => Profile::Text,
                "modes" => Profile::Modes,
                "minibuffer" => Profile::Minibuffer,
                "windows" => Profile::Windows,
                "all" => Profile::All,
                other => panic!("NOEL_FUZZ_PROFILE: unknown profile {other:?}"),
            }
        }
    }

    /// Texts with words, sentences, paragraphs, parentheses, indentation
    /// and characters wider than a byte. Edits can make a line wider
    /// than the window. In batch mode C-n and C-p use logical lines.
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

    /// Language mode fixtures: `(filename, emacs_mode, text, skip_indent_region, skip_fill)`.
    const MODE_FIXTURES: &[(&str, &str, &str, bool, bool)] = &[
        (
            "a.rs",
            "rust-ts-mode",
            "// comment line\nfn add(a: i32, b: i32) -> i32 {\n    let x = a + b;\n    x\n}\n\nfn main() {\n    let v = vec![1, 2, 3];\n    println!(\"{:?}\", v);\n}\n",
            false,
            false,
        ),
        (
            "a.c",
            "c-ts-mode",
            "/* block comment */\nint add(int a, int b) {\n    if (a > 0) {\n        return a + b;\n    }\n    return b;\n}\n",
            false,
            false,
        ),
        (
            "a.cc",
            "c++-ts-mode",
            "// cpp comment\nnamespace n {\n  class A\n    {\n    public:\n      int add (int a, int b)\n      {\n        if (a > 0)\n          return a + b;\n        return b;\n      }\n    };\n}  // namespace n\n",
            false,
            false,
        ),
        (
            "a.ts",
            "typescript-ts-mode",
            "// ts comment\nfunction greet(name: string): string {\n  const msg = \"hello \" + name;\n  return msg;\n}\n",
            false,
            false,
        ),
        (
            "a.js",
            "js-ts-mode",
            "// js comment\nfunction add(a, b) {\n    if (a > 0) {\n        return a + b;\n    }\n    return b;\n}\n\nconst o = { k: [1, 2], f: () => 3 };\n",
            false,
            false,
        ),
        (
            "a.json",
            "json-ts-mode",
            "{\n  \"name\": \"noel\",\n  \"items\": [1, 2, 3],\n  \"nested\": {\n    \"ok\": true\n  }\n}\n",
            false,
            false,
        ),
        (
            "a.sh",
            "bash-ts-mode",
            "# shell comment\nfoo() {\n  if [ -n \"$1\" ]; then\n    echo \"$1\"\n  fi\n}\n",
            false,
            false,
        ),
        (
            "a.rb",
            "ruby-ts-mode",
            "# greeting\nclass Hello\n  def greet(name)\n    puts \"Hello #{name}\"\n  end\nend\n",
            false,
            false,
        ),
        (
            "a.php",
            "php-ts-mode",
            "<?php\n// greeting\nfunction greet($name) {\n    return \"Hi $name\";\n}\n?>\n<p><?= greet('Sam') ?></p>\n",
            false,
            false,
        ),
        (
            "a.ex",
            "elixir-ts-mode",
            "defmodule Hello do\n  # message\n  def greet(name) do\n    IO.puts(\"Hi #{name}\")\n  end\nend\n",
            false,
            false,
        ),
        (
            "a.heex",
            "heex-ts-mode",
            "<section>\n  <h1>{@title}</h1>\n  <p class=\"name\">Hello</p>\n</section>\n",
            false,
            false,
        ),
        (
            "a.lua",
            "lua-ts-mode",
            "-- lua comment\nlocal M = {}\nfunction M.add(a, b)\n    if a > 0 then\n        return a + b\n    end\n    return b\nend\nreturn M\n",
            false,
            false,
        ),
        (
            "a.cs",
            "csharp-ts-mode",
            "// cs comment\nclass A\n{\n    int x = 1;\n\n    int Add(int a, int b)\n    {\n        if (a > 0)\n        {\n            return a + b;\n        }\n        return b;\n    }\n}\n",
            false,
            false,
        ),
        (
            "a.css",
            "css-ts-mode",
            "/* css comment */\n@media (min-width: 600px) {\n    .card {\n        color: red;\n        margin: 10px auto;\n    }\n}\n",
            false,
            false,
        ),
        (
            "a.html",
            "html-ts-mode",
            "<!DOCTYPE html>\n<!-- note -->\n<div class=\"a\" id=\"b\">\n  <p>Hello world.</p>\n  <img src=\"x.png\" />\n</div>\n",
            false,
            false,
        ),
        (
            "app.html",
            "mhtml-ts-mode",
            "<!DOCTYPE html>\n<html>\n  <style>\n    /* c */\n    .a { color: red; }\n  </style>\n  <body>\n    <p>Hello world.</p>\n    <script>\n      // js\n      function add(a, b) {\n          return a + b;\n      }\n    </script>\n  </body>\n</html>\n",
            false,
            false,
        ),
        (
            "a.py",
            "python-ts-mode",
            "# py comment\ndef add(a, b):\n    if a > 0:\n        return a + b\n    return b\n",
            true,
            false,
        ),
        (
            "a.go",
            "go-ts-mode",
            "package main\n\n// go comment\nfunc add(a, b int) int {\n\tif a > 0 {\n\t\treturn a + b\n\t}\n\treturn b\n}\n",
            true,
            true,
        ),
    ];

    const SECOND_TEXT: &str = "alpha beta gamma\ndelta epsilon\nzeta eta\n";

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

    /// Extra code-oriented keys for tree-sitter language modes.
    const MODE_KEYS: &[&str] = &[
        "TAB", "RET", "C-j", "C-M-\\", "M-;", "C-x C-;", "M-j", "C-M-a", "C-M-e", "C-M-h", "C-M-f",
        "C-M-b", "C-M-k", "C-M-u", "C-M-d", "C-M-n", "C-M-p", "C-M-t", "M-q",
    ];

    /// Complete, non-stalling minibuffer and isearch sequences.
    const MINIBUFFER_KEYS: &[&str] = &[
        "C-s o RET",
        "C-r o RET",
        "C-s a C-s RET",
        "C-r e C-r RET",
        "C-s z z z C-g",
        "C-s o DEL a RET",
        "C-s C-w RET",
        "C-M-s [ a - z ] + RET",
        "M-% o RET O RET y",
        "M-% o RET O RET n",
        "M-% o RET O RET !",
        "M-% o RET O RET q",
        "M-g g 2 RET",
        "M-g g 1 RET",
        "M-g c 5 RET",
        "C-x f 4 0 RET",
        "M-x how-many RET o RET",
        "M-x flush-lines RET z z RET",
        "M-x keep-lines RET . RET",
    ];

    /// Multi-window and multi-buffer keys (used with `t.txt` and `b.txt`).
    const WINDOW_KEYS: &[&str] = &[
        "C-x 2",
        "C-x 3",
        "C-x o",
        "C-x 0",
        "C-x 1",
        "C-x b *scratch* RET",
        "C-x b t.txt RET",
        "C-x 4 b *scratch* RET",
        "C-x C-f b.txt RET",
        "C-x b b.txt RET",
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

    /// A text, optional mode / second file, point as a byte offset, and the keys.
    #[derive(Clone)]
    struct Random {
        filename: &'static str,
        mode: Option<&'static str>,
        text: &'static str,
        second_file: Option<(&'static str, &'static str)>,
        point: usize,
        keys: Vec<&'static str>,
    }

    impl Random {
        fn new(seed: u64, profile: Profile) -> Random {
            let mut rng = Rng::new(seed);
            let effective = match profile {
                Profile::All => match rng.below(100) {
                    0..=39 => Profile::Text,
                    40..=64 => Profile::Modes,
                    65..=84 => Profile::Minibuffer,
                    _ => Profile::Windows,
                },
                p => p,
            };
            let (filename, mode, text, second_file, skip_indent_region, skip_fill) = match effective
            {
                Profile::Modes => {
                    let only = std::env::var("NOEL_FUZZ_MODE").ok();
                    let fixtures: Vec<_> = MODE_FIXTURES
                        .iter()
                        .filter(|f| only.as_ref().is_none_or(|m| m == f.1))
                        .collect();
                    assert!(!fixtures.is_empty(), "NOEL_FUZZ_MODE: no such mode");
                    let &(f, m, t, sir, sf) = fixtures[rng.below(fixtures.len())];
                    (f, Some(m), t, None, sir, sf)
                }
                Profile::Windows => (
                    "t.txt",
                    None,
                    rng.pick(TEXTS),
                    Some(("b.txt", SECOND_TEXT)),
                    false,
                    false,
                ),
                Profile::Text | Profile::Minibuffer | Profile::All => {
                    ("t.txt", None, rng.pick(TEXTS), None, false, false)
                }
            };
            let starts: Vec<usize> = text
                .char_indices()
                .map(|(i, _)| i)
                .chain([text.len()])
                .collect();
            let point = starts[rng.below(starts.len())];
            let mut keys = Vec::new();
            let n = match effective {
                Profile::Minibuffer | Profile::Windows => 2 + rng.below(7),
                _ => 3 + rng.below(12),
            };
            for _ in 0..n {
                match effective {
                    Profile::Modes if rng.below(100) < 45 => {
                        let k = rng.pick(MODE_KEYS);
                        if (skip_indent_region && k == "C-M-\\") || (skip_fill && k == "M-q") {
                            continue;
                        }
                        keys.push(k);
                        continue;
                    }
                    Profile::Minibuffer if rng.below(100) < 55 => {
                        keys.push(rng.pick(MINIBUFFER_KEYS));
                        continue;
                    }
                    Profile::Windows if rng.below(100) < 55 => {
                        keys.push(rng.pick(WINDOW_KEYS));
                        continue;
                    }
                    _ => {}
                }
                match rng.below(100) {
                    0..=7 => {
                        keys.push(rng.pick(MARK));
                    }
                    8..=17 => {
                        keys.push(rng.pick(UNDO));
                    }
                    18..=24 => {
                        let k = rng.pick(KEYS);
                        if skip_fill && k == "M-q" {
                            continue;
                        }
                        keys.push(rng.pick(PREFIX));
                        keys.push(k);
                    }
                    _ => {
                        let k = rng.pick(KEYS);
                        if skip_fill && k == "M-q" {
                            continue;
                        }
                        keys.push(k);
                    }
                }
            }
            Random {
                filename,
                mode,
                text,
                second_file,
                point,
                keys,
            }
        }

        /// The case file (`tests/oracle/README.md`).
        fn source(&self) -> String {
            let (before, after) = self.text.split_at(self.point);
            let eof = if self.text.ends_with('\n') && !after.is_empty() {
                ""
            } else {
                "<eof>\n"
            };
            let mut out = format!(
                "# Random keys (just oracle-fuzz)\n--- file {}\n{before}<point>{after}{eof}",
                self.filename
            );
            if let Some((name, contents)) = self.second_file {
                out.push_str(&format!("--- file {name}\n{contents}"));
            }
            if let Some(m) = self.mode {
                out.push_str(&format!("--- mode {m}\n"));
            }
            out.push_str(&format!("--- keys\n{}\n", self.keys.join(" ")));
            out
        }
    }

    /// Persistent `harness.el --serve` Emacs process for one worker thread.
    struct EmacsWorker {
        emacs: PathBuf,
        child: Option<Child>,
        stdin: Option<ChildStdin>,
        rx: Option<Receiver<bool>>,
    }

    impl EmacsWorker {
        fn new(emacs: PathBuf) -> EmacsWorker {
            EmacsWorker {
                emacs,
                child: None,
                stdin: None,
                rx: None,
            }
        }

        fn reset(&mut self) {
            self.stdin = None;
            self.rx = None;
            if let Some(mut c) = self.child.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }

        fn ensure_started(&mut self) {
            if let Some(c) = &mut self.child {
                if matches!(c.try_wait(), Ok(None)) {
                    return;
                }
                self.reset();
            }
            let harness =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle/harness.el");
            let mut child = Command::new(&self.emacs)
                .args(["-Q", "--batch", "-l"])
                .arg(harness)
                .arg("--serve")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap_or_else(|e| panic!("{}: {e}", self.emacs.display()));
            let stdin = child.stdin.take().unwrap();
            let stderr = child.stderr.take().unwrap();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines().map_while(Result::ok) {
                    if line == "NOEL_HARNESS_OK" {
                        if tx.send(true).is_err() {
                            break;
                        }
                    } else if line == "NOEL_HARNESS_ERR" && tx.send(false).is_err() {
                        break;
                    }
                }
            });
            self.child = Some(child);
            self.stdin = Some(stdin);
            self.rx = Some(rx);
        }

        fn record(&mut self, path: &Path) -> Option<Expected> {
            let out = path.with_extension("expected.json");
            let _ = std::fs::remove_file(&out);
            for attempt in 0..2 {
                self.ensure_started();
                let req = format!("{}\t{}\n", path.display(), out.display());
                let write_ok = self
                    .stdin
                    .as_mut()
                    .is_some_and(|s| s.write_all(req.as_bytes()).and_then(|()| s.flush()).is_ok());
                if !write_ok {
                    self.reset();
                    if attempt == 0 {
                        continue;
                    }
                    return None;
                }
                let res = self
                    .rx
                    .as_ref()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(15));
                match res {
                    Ok(true) => {
                        return serde_json::from_str(&std::fs::read_to_string(&out).ok()?).ok();
                    }
                    Ok(false) => {
                        self.reset();
                        return None;
                    }
                    Err(_) => {
                        self.reset();
                        if attempt == 0 {
                            continue;
                        }
                        return None;
                    }
                }
            }
            None
        }
    }

    impl Drop for EmacsWorker {
        fn drop(&mut self) {
            self.reset();
        }
    }

    /// One-shot `harness.el` run used to verify any finding cleanly without
    /// persistent worker state.
    fn record_oneshot(emacs: &Path, path: &Path) -> Option<Expected> {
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

    /// A random sequence can reproduce a reviewed case. Require
    /// identical inputs, the full recorded GNU result and exactly the
    /// accepted field changes. A seed, mode or shortened sequence alone
    /// never exempts an original finding.
    fn reviewed(case: &Case, want: &Expected, got: &Expected) -> bool {
        use std::sync::OnceLock;
        type Entry = (Case, Expected, serde_json::Value);
        static CASES: OnceLock<Vec<Entry>> = OnceLock::new();
        let entries = CASES.get_or_init(|| {
            let root = cases_dir();
            divergences::load(&root)
                .into_iter()
                .map(|(name, delta)| {
                    let input = Case::load(&root.join(format!("{name}.case"))).unwrap();
                    let data = std::fs::read(root.join(format!("{name}.expected.json"))).unwrap();
                    (input, serde_json::from_slice(&data).unwrap(), delta)
                })
                .collect()
        });
        entries.iter().any(|(input, recorded, accepted)| {
            if input.keys != case.keys || recorded != want {
                return false;
            }
            let mut normalized = case.clone();
            normalized.name.clone_from(&input.name);
            normalized.description.clone_from(&input.description);
            *input == normalized
                && *accepted
                    == divergences::changes(&serde_json::json!(want), &serde_json::json!(got))
        })
    }

    #[test]
    fn reviewed_results_require_the_original_input_and_output() {
        if std::env::var_os("ORACLE_CASES").is_some()
            || std::env::var_os("NOEL_REVIEW_DELTAS").is_some()
        {
            return;
        }
        let path = cases_dir().join("misc-ruby-fill-class.case");
        let mut case = Case::load(&path).unwrap();
        let mut want: Expected =
            serde_json::from_slice(&std::fs::read(path.with_extension("expected.json")).unwrap())
                .unwrap();
        let mut got = run_case(&case);
        case.name = "generated".into();
        assert!(reviewed(&case, &want, &got));
        got.point += 1;
        assert!(!reviewed(&case, &want, &got));
        got.point -= 1;
        want.modified = !want.modified;
        assert!(!reviewed(&case, &want, &got));
        want.modified = !want.modified;
        case.point = Some(0);
        assert!(!reviewed(&case, &want, &got));
    }

    // An absent recording and a line wide enough to wrap say nothing
    // about whether the editors agreed.
    type Comparison = Result<Vec<String>, &'static str>;

    fn compare(name: &str, random: &Random, want: Option<Expected>) -> Comparison {
        let Some(want) = want else {
            return Err("missing");
        };
        // A line as wide as the window may have been made, and moved
        // over by lines of the screen.
        if want.text.lines().any(|l| l.chars().count() >= 72) {
            return Err("width");
        }
        let source = random.source();
        let case = Case::parse(name, &source).unwrap_or_else(|e| panic!("{source}: {e}"));
        Ok(match std::panic::catch_unwind(|| run_case(&case)) {
            Ok(got) if want != got && reviewed(&case, &want, &got) => return Err("reviewed"),
            Ok(got) => diff(&want, &got),
            Err(_) => vec!["  noel panicked".to_string()],
        })
    }

    fn divergence_worker(
        worker: &mut EmacsWorker,
        dir: &Path,
        name: &str,
        random: &Random,
    ) -> Comparison {
        let source = random.source();
        let path = dir.join(format!("{name}.case"));
        std::fs::write(&path, &source).unwrap();
        let want = worker.record(&path);
        compare(name, random, want)
    }

    fn divergence_oneshot(emacs: &Path, dir: &Path, name: &str, random: &Random) -> Comparison {
        let source = random.source();
        let path = dir.join(format!("{name}.case"));
        std::fs::write(&path, &source).unwrap();
        let want = record_oneshot(emacs, &path);
        compare(name, random, want)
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
        let profile = Profile::from_env();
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
        let outcomes = Mutex::new(BTreeMap::new());
        let next = AtomicU64::new(0);
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
        std::thread::scope(|scope| {
            for worker_id in 0..workers {
                let (found, outcomes, next, emacs) = (&found, &outcomes, &next, &emacs);
                scope.spawn(move || {
                    let dir = TempDir::new("oracle-fuzz");
                    let name = format!("w{worker_id}");
                    let mut ew = EmacsWorker::new(emacs.clone());
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= cases {
                            break;
                        }
                        let seed = first.wrapping_add(i);
                        let mut random = Random::new(seed, profile);
                        let mode = random.mode.unwrap_or("text-mode");
                        let record = |outcome: &'static str| {
                            outcomes.lock().unwrap().insert(seed, (mode, outcome));
                        };
                        match divergence_worker(&mut ew, dir.path(), &name, &random) {
                            Ok(d) if d.is_empty() => {
                                record("matched");
                                continue;
                            }
                            Err("reviewed") => {} // Confirm with a fresh process too.
                            Err(reason) => {
                                record(reason);
                                continue;
                            }
                            _ => {}
                        }
                        // Confirm the original too. Reduction in a persistent
                        // worker can turn a real finding into a false one.
                        let original = random.clone();
                        let mut d = match divergence_oneshot(emacs, dir.path(), &name, &original) {
                            Ok(d) if d.is_empty() => {
                                record("matched");
                                ew.reset();
                                continue;
                            }
                            Err(reason) => {
                                record(reason);
                                ew.reset();
                                continue;
                            }
                            Ok(d) => d,
                        };
                        record("different");
                        // Shorten it, from the last key back, using the fast worker.
                        let mut k = random.keys.len();
                        while k > 0 {
                            k -= 1;
                            let mut shorter = random.clone();
                            shorter.keys.remove(k);
                            let ds = divergence_worker(&mut ew, dir.path(), &name, &shorter);
                            if ds.is_ok_and(|d| !d.is_empty()) {
                                random = shorter;
                            }
                        }
                        // Confirm with a fresh one-shot Emacs so worker state
                        // can never produce a false positive.
                        let confirmed = divergence_oneshot(emacs, dir.path(), &name, &random);
                        match confirmed {
                            Ok(diff) if !diff.is_empty() => d = diff,
                            _ => {
                                ew.reset();
                                random = original;
                            }
                        }
                        let key = format!(
                            "{}:{}",
                            random.mode.unwrap_or("text-mode"),
                            random.keys.join(" ")
                        );
                        let mut found = found.lock().unwrap();
                        let e = found.entry(key).or_insert((0, seed, random, d));
                        e.0 += 1;
                    }
                });
            }
        });
        let _ = std::panic::take_hook();

        let outcomes = outcomes.into_inner().unwrap();
        assert_eq!(outcomes.len() as u64, cases);
        let mut table = String::from("seed\tmode\toutcome\n");
        let mut counts = BTreeMap::new();
        for (seed, (mode, status)) in outcomes {
            table.push_str(&format!("{seed}\t{mode}\t{status}\n"));
            *counts.entry(status).or_insert(0_u64) += 1;
        }
        let count = |status| counts.get(status).copied().unwrap_or(0);
        let diverged = count("different");
        let results = out.join(format!("results-{first}-{profile:?}.tsv"));
        std::fs::write(&results, table).unwrap();
        eprintln!(
            "{cases} cases, {} matched, {} reviewed differences, {diverged} unexpected differences, {} withheld for width, {} missing recordings ({})",
            count("matched"),
            count("reviewed"),
            count("width"),
            count("missing"),
            results.display()
        );
        assert!(
            cases == 0 || count("matched") + count("reviewed") + diverged > 0,
            "no comparable cases"
        );
        let mut found: Vec<_> = found.into_inner().unwrap().into_values().collect();
        if found.is_empty() {
            return;
        }
        found.sort_by_key(|(count, seed, _, _)| (std::cmp::Reverse(*count), *seed));
        let mut report = Vec::new();
        for (count, seed, random, original_diff) in &found {
            // Recorded once more, under the name it keeps.
            let name = format!("fuzz-{seed}");
            let d = divergence_oneshot(&emacs, &out, &name, random)
                .unwrap_or_else(|_| original_diff.clone());
            report.push(format!(
                "{name} ({}, {}), from {count} cases, at {:?} in {:?}\n{}",
                random.mode.unwrap_or("text-mode"),
                random.keys.join(" "),
                random.point,
                random.text,
                d.join("\n")
            ));
        }
        panic!(
            "{} of {cases} random cases ({profile:?}, seeds {first} to {}) differ from Emacs, {} \
             once shortened; their cases are in {}:\n\n{}",
            diverged,
            first.wrapping_add(cases).wrapping_sub(1),
            found.len(),
            out.display(),
            report.join("\n\n")
        );
    }
}
