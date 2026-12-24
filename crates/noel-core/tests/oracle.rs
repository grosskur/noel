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
    // Emacs runs the recording hook before adjusting point out of
    // invisible text. A following key sees the adjusted point.
    let pt = if win == ed.selected {
        ed.point_before_adjustment
            .filter(|&(id, _)| id == b)
            .map_or_else(|| buf.point(), |(_, p)| p)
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
    // Keep the same basename as harness.el inside a private directory.
    // M-/ can insert the directory name, then editing can leave a
    // fragment which the path substitution in snapshot cannot recognize.
    // Reuse the prefix of /tmp, already a source for expansions.
    let root = tempfile::Builder::new()
        .prefix("tmp-")
        .tempdir_in("/tmp")
        .unwrap();
    let dir = root
        .path()
        .canonicalize()
        .unwrap()
        .join("noel-oracle-buffer");
    std::fs::create_dir(&dir).unwrap();
    // The fake server's script lives outside the case directory, whose
    // files are recorded.
    let scripts = TempDir::new("oracle-server");
    for f in &case.files {
        let p = dir.join(&f.path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, &f.contents).unwrap();
    }
    let frontend = HeadlessFrontend::new(80, 24);
    let options = Options {
        cwd: dir.clone(),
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
        ed.buf_mut(b).default_directory = dir.clone();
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
        ed.visit_startup_file(&dir.join(&first.path), None)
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
    let dpath = dir.clone();
    ed.on_input_closed = Some(Box::new(move |ed: &mut Editor| {
        *c2.borrow_mut() = Some(snapshot(ed, &dpath));
    }));
    ed.input_closed = false;
    ed.run();
    let got = captured.borrow_mut().take();
    let mut got = got.unwrap_or_else(|| snapshot(&ed, &dir));
    ed.input_closed = false;
    got.server_text = server_text(&mut ed, &dir, case, started);
    got
}

fn diff(want: &Expected, got: &Expected) -> Vec<String> {
    let mut d = Vec::new();
    changed_fields(want, got, |name, left, right| {
        d.push(format!(
            "  {name}: want {left:?}\n  {}  got  {right:?}",
            " ".repeat(name.len())
        ));
    });
    d
}

fn changed_fields(
    want: &Expected,
    got: &Expected,
    mut changed: impl FnMut(&'static str, &dyn std::fmt::Debug, &dyn std::fmt::Debug),
) {
    macro_rules! field {
        ($f:ident) => {
            if want.$f != got.$f {
                changed(stringify!($f), &want.$f, &got.$f);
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
        #[cfg(debug_assertions)]
        let _trace = noel_core::testing::CommandTrace::start("batch", &case.name);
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
/// The seed and profile choose the input, point and command sequence.
/// See tests/oracle/README.md for the original and expanded generators.
/// Record every original session before grouping by mode, changed
/// fields and reduced keys. Verify disagreements and proposed reductions
/// in fresh Emacs processes so worker state cannot create a finding.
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
        Expanded,
        Languages,
        Config,
        Varied,
        Workflows,
        Sessions,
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
                "expanded" => Profile::Expanded,
                "languages" => Profile::Languages,
                "config" => Profile::Config,
                "varied" => Profile::Varied,
                "workflows" => Profile::Workflows,
                "sessions" => Profile::Sessions,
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
    type ModeFixture = (&'static str, &'static str, &'static str, bool, bool);
    const MODE_FIXTURES: &[ModeFixture] = &[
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

    // The original random stream depends on MODE_FIXTURES having
    // exactly the same entries in the same order. The languages and
    // expanded profiles also draw from these oracle-backed modes.
    const EXTRA_MODES: &[ModeFixture] = &[
        (
            "a.tsx",
            "tsx-ts-mode",
            "export function Hello({name}: Props) {\n  return <p>Hi {name}</p>;\n}\n",
            false,
            false,
        ),
        (
            "a.yaml",
            "yaml-ts-mode",
            "# settings\nserver:\n  name: local\n  ports:\n    - 80\n    - 443\n",
            false,
            false,
        ),
        (
            "a.sql",
            "sql-mode",
            "-- customers\nSELECT id, name\nFROM users\nWHERE id > 3\nORDER BY name;\n",
            false,
            false,
        ),
        (
            "a.proto",
            "protobuf-ts-mode",
            "syntax = \"proto3\";\n\nmessage Greeting {\n  string name = 1;\n}\n",
            false,
            false,
        ),
        (
            "a.tf",
            "terraform-mode",
            "variable \"region\" {\n  type = string\n  default = \"us-east-1\"\n}\n",
            false,
            false,
        ),
        (
            "a.hcl",
            "hcl-mode",
            "# example\njob \"web\" {\n  group \"api\" {\n    count = 2\n  }\n}\n",
            false,
            false,
        ),
        (
            "BUILD",
            "bazel-mode",
            "# client\ncc_library(\n    name = \"hello\",\n    srcs = [\"hello.cc\"],\n)\n",
            false,
            false,
        ),
        (
            "Makefile",
            "makefile-gmake-mode",
            "# build\nall: app\n\napp: main.c\n\t$(CC) -o $@ $<\n",
            false,
            false,
        ),
        (
            "a.md",
            "markdown-ts-mode",
            "# Notes\n\nA **small** example.  Read [more](docs).\n\n- apples\n- pears\n",
            false,
            false,
        ),
        (
            "a.toml",
            "toml-ts-mode",
            "# settings\n[package]\nname = \"hello\"\nversion = \"0.1\"\n\n[dependencies]\n",
            false,
            false,
        ),
        (
            "A.java",
            "java-ts-mode",
            "// add two numbers\nclass A {\n    int add(int a, int b) {\n        return a + b;\n    }\n}\n",
            false,
            false,
        ),
        (
            "a.diff",
            "diff-mode",
            "diff -u a/file.txt b/file.txt\n@@ -1,2 +1,2 @@\n-hello\n+world\n unchanged\n",
            false,
            false,
        ),
        (
            "Dockerfile",
            "dockerfile-ts-mode",
            "# build\nFROM alpine\nWORKDIR /src\nCOPY . .\nRUN echo hello\n",
            false,
            false,
        ),
        (
            "go.mod",
            "go-mod-ts-mode",
            "module example.org/app\n\ngo 1.24\n\nrequire (\n\texample.org/lib v1.0.0\n)\n",
            false,
            false,
        ),
        (
            "go.work",
            "go-work-ts-mode",
            "go 1.24\n\nuse (\n\t./client\n\t./server\n)\n",
            false,
            false,
        ),
        (
            "CMakeLists.txt",
            "cmake-ts-mode",
            "# build\nproject(hello)\nif(DEBUG)\n  add_executable(hello main.c)\nendif()\n",
            false,
            false,
        ),
    ];

    // Alternative starting documents have a separate profile so that
    // the language and expanded seed streams still reproduce old cases.
    const CONFIG_FIXTURES: &[ModeFixture] = &[
        (
            "go.mod",
            "go-mod-ts-mode",
            "module example.org/web\n\nrequire example.org/core v1.3.0 // indirect\n",
            false,
            false,
        ),
        (
            "go.mod",
            "go-mod-ts-mode",
            "go 1.24\n\nreplace (\n\texample.org/a => ../a\n\texample.org/b => ../b\n)\n",
            false,
            false,
        ),
        (
            "go.mod",
            "go-mod-ts-mode",
            "// application\nmodule example.org/demo\n\nrequire (\n\t\"example.org/x\" v1.2.0\n",
            false,
            false,
        ),
        (
            "a.yaml",
            "yaml-ts-mode",
            "items: [{name: 'café', id: 1}, {name: b, id: 2}]\nactive: true\n",
            false,
            false,
        ),
        (
            "a.yaml",
            "yaml-ts-mode",
            "defaults: &base\n  limit: 20 # rows\njob:\n  <<: *base\n  label: \"#1\"\n",
            false,
            false,
        ),
        (
            "a.yaml",
            "yaml-ts-mode",
            "steps:\n  - run: |\n      echo one\n      echo two\n  - run: done\n",
            false,
            false,
        ),
        (
            "Dockerfile",
            "dockerfile-ts-mode",
            "FROM alpine\nRUN apk add \\\n    git \\\n    curl\nCMD [\"echo\", \"ok\"]\n",
            false,
            false,
        ),
        (
            "Dockerfile",
            "dockerfile-ts-mode",
            "ARG BASE=alpine\nFROM ${BASE} AS build\nCOPY src /work\nFROM scratch\nCOPY --from=build /work /app\n",
            false,
            false,
        ),
        (
            "Dockerfile",
            "dockerfile-ts-mode",
            "FROM busybox\nRUN <<EOF\n  echo hello\n  echo done\nEOF\nUSER nobody\n",
            false,
            false,
        ),
    ];

    // The varied profile also accepts the original config modes. Keep
    // their mixed stream above fixed so existing seeds remain reproducible.
    const MORE_FIXTURES: &[ModeFixture] = &[
        (
            "Makefile",
            "makefile-gmake-mode",
            "CFLAGS := -Wall\nifdef DEBUG\nCFLAGS += -g\nelse\nCFLAGS += -O2\nendif\n",
            false,
            false,
        ),
        (
            "Makefile",
            "makefile-gmake-mode",
            "# Compile objects\n%.o: %.c\n\t$(CC) $(CFLAGS) -c $< -o $@\n",
            false,
            false,
        ),
        (
            "Makefile",
            "makefile-gmake-mode",
            "SOURCES = main.c \\\n          util.c\n\n.PHONY: test\ntest:\n\t@echo \"café\"\n",
            false,
            false,
        ),
        (
            "a.ex",
            "elixir-ts-mode",
            "def names(items) do\n  items\n  |> Enum.map(& &1.name)\n  |> Enum.sort()\nend\n",
            false,
            false,
        ),
        (
            "a.ex",
            "elixir-ts-mode",
            "case fetch(id) do\n  {:ok, value} -> value\n  :error -> nil\nend\n",
            false,
            false,
        ),
        (
            "a.ex",
            "elixir-ts-mode",
            "defmodule Welcome do\n  @doc \"\"\"\n  Say hello.\n  \"\"\"\n  def hi, do: :ok\nend\n",
            false,
            false,
        ),
        (
            "go.work",
            "go-work-ts-mode",
            "go 1.24\n\nreplace example.org/lib => ../lib\nuse ./cmd\n",
            false,
            false,
        ),
        (
            "go.work",
            "go-work-ts-mode",
            "// local modules\ngo 1.24\nuse (\n\t./api // server\n\t\"./client\"\n)\n",
            false,
            false,
        ),
        (
            "go.work",
            "go-work-ts-mode",
            "go 1.24\n\ntoolchain go1.24.1\n\nuse (\n\t./app\n",
            false,
            false,
        ),
    ];

    // These additional documents are selected by mode. Keep the
    // unfiltered varied stream stable for existing seed ranges.
    const FILTERED_FIXTURES: &[ModeFixture] = &[
        (
            "a.tsx",
            "tsx-ts-mode",
            "const Badge = ({ label }: Props) => (\n  <span className=\"badge\">{label}</span>\n);\n",
            false,
            false,
        ),
        (
            "a.tsx",
            "tsx-ts-mode",
            "function Menu() {\n  return (\n    <ul>\n      {items.map(x => <li key={x.id}>{x.title}</li>)}\n    </ul>\n  );\n}\n",
            false,
            false,
        ),
        (
            "a.tsx",
            "tsx-ts-mode",
            "// Profile\nexport function Card() {\n  return <div>{/* user */}<Avatar size={24} /></div>;\n}\n",
            false,
            false,
        ),
        (
            "a.php",
            "php-ts-mode",
            "<?php\n$opts = [\n    'name' => 'Zoë',\n    'debug' => true,\n];\n",
            false,
            false,
        ),
        (
            "a.php",
            "php-ts-mode",
            "<?php\nclass User {\n    /** Display name */\n    public function name(): string {\n        return $this->name;\n    }\n}\n",
            false,
            false,
        ),
        (
            "a.php",
            "php-ts-mode",
            "<section>\n<?php if ($user): ?>\n  <h1><?= $user->name ?></h1>\n<?php endif; ?>\n</section>\n",
            false,
            false,
        ),
        (
            "a.rb",
            "ruby-ts-mode",
            "def names(users)\n  users.map do |user|\n    user.name.upcase\n  end\nend\n",
            false,
            false,
        ),
        (
            "a.rb",
            "ruby-ts-mode",
            "opts = {\n  host: 'localhost',\n  ports: [80, 443], # web\n}\n",
            false,
            false,
        ),
        (
            "a.rb",
            "ruby-ts-mode",
            "def render(title)\n  <<~HTML\n    <h1>#{title}</h1>\n  HTML\nend\n",
            false,
            false,
        ),
        (
            "a.heex",
            "heex-ts-mode",
            "<.card id={@id}>\n  <:title>{@name}</:title>\n  Hello\n</.card>\n",
            false,
            false,
        ),
        (
            "a.heex",
            "heex-ts-mode",
            "<ul>\n  <%= for item <- @items do %>\n    <li>{item}</li>\n  <% end %>\n</ul>\n",
            false,
            false,
        ),
        (
            "a.heex",
            "heex-ts-mode",
            "<div class=\"box\">\n  <%!-- greeting --%>\n  <span :if={@ok}>Hi</span>\n</div>\n",
            false,
            false,
        ),
        (
            "a.sh",
            "bash-ts-mode",
            "#!/bin/bash\nfor file in \"$@\"; do\n    grep -n '^key=' \"$file\" | sort\ndone\n",
            false,
            false,
        ),
        (
            "a.sh",
            "bash-ts-mode",
            "case \"$1\" in\n    start) run \"$@\" ;;\n    *) echo \"unknown\" ;;\nesac\n",
            false,
            false,
        ),
        (
            "a.sh",
            "bash-ts-mode",
            "greet() {\n    local name=${1:-world}\n    cat <<EOF\nHello, $name\nEOF\n}\n",
            false,
            false,
        ),
        (
            "a.sql",
            "sql-mode",
            "SELECT 'a;b' AS label;\n-- next query\nSELECT count(*) FROM users;\n",
            false,
            false,
        ),
        (
            "a.sql",
            "sql-mode",
            "/* update a row */\nUPDATE users\nSET name = 'Zoë'\nWHERE id = 1;\nCOMMIT;\n",
            false,
            false,
        ),
        (
            "a.sql",
            "sql-mode",
            "CREATE TABLE t (\n    id INTEGER,\n    title TEXT\n);\n\nINSERT INTO t VALUES (1, 'hi');\n",
            false,
            false,
        ),
        (
            "a.diff",
            "diff-mode",
            "diff --git a/lib.rs b/lib.rs\n--- a/lib.rs\n+++ b/lib.rs\n@@ -1,2 +1,2 @@\n fn run() {\n-    old();\n+    new();\n",
            false,
            false,
        ),
        (
            "a.diff",
            "diff-mode",
            "--- a/notes\n+++ b/notes\n@@ -1 +1 @@\n-Cafe\n+Café\n@@ -8,2 +8 @@ done\n-last\n line\n",
            false,
            false,
        ),
        (
            "a.diff",
            "diff-mode",
            "diff --git a/new b/new\nnew file mode 100644\n--- /dev/null\n+++ b/new\n@@ -0,0 +1,2 @@\n+alpha\n+beta\n",
            false,
            false,
        ),
        (
            "a.go",
            "go-ts-mode",
            "package demo\n\n// Name returns the display name.\nfunc (u *User) Name() string {\n\treturn u.First + \" \" + u.Last\n}\n",
            false,
            false,
        ),
        (
            "a.go",
            "go-ts-mode",
            "package demo\n\nfunc size(n int) string {\n\tswitch n {\n\tcase 1:\n\t\treturn \"one\"\n\tdefault:\n\t\treturn \"many\"\n\t}\n}\n",
            false,
            false,
        ),
        (
            "a.go",
            "go-ts-mode",
            "package demo\n\nvar labels = []string{\n\t\"café\",\n\t`a[b]`,\n}\n\nfunc first() string { return labels[0] }\n",
            false,
            false,
        ),
        (
            "a.cc",
            "c++-ts-mode",
            "template <typename T>\nT twice(T x)\n{\n  return x + x;\n}\n",
            false,
            false,
        ),
        (
            "a.cc",
            "c++-ts-mode",
            "// Select positive values.\nauto keep = [](int x) {\n  return x > 0;\n};\n",
            false,
            false,
        ),
        (
            "a.cc",
            "c++-ts-mode",
            "struct Point\n{\n  int x, y;\n  /* Move to the right. */\n  void step() { ++x; }\n};\n",
            false,
            false,
        ),
        (
            "a.cs",
            "csharp-ts-mode",
            "class User\n{\n    public string Name { get; set; }\n    public string Label() => $\"Hi, {Name}!\";\n}\n",
            false,
            false,
        ),
        (
            "a.cs",
            "csharp-ts-mode",
            "namespace Demo\n{\n    // A counter.\n    class Counter\n    {\n        int value;\n        void Add(int n) { value += n; }\n    }\n}\n",
            false,
            false,
        ),
        (
            "a.cs",
            "csharp-ts-mode",
            "class Box<T>\n{\n    /* The first item. */\n    T First(T[] items)\n    {\n        return items[0];\n    }\n}\n",
            false,
            false,
        ),
        (
            "a.js",
            "js-ts-mode",
            "// Format a greeting.\nconst greet = name => `Hello, ${name}!`;\nconsole.log(greet(\"café\"));\n",
            false,
            false,
        ),
        (
            "a.js",
            "js-ts-mode",
            "export function total({ items }) {\n    return items.reduce((n, x) => n + x, 0);\n}\n",
            false,
            false,
        ),
        (
            "a.js",
            "js-ts-mode",
            "class Counter {\n    /* Advance the count. */\n    step(n) {\n        this.count += n;\n    }\n}\n",
            false,
            false,
        ),
        (
            "a.c",
            "c-ts-mode",
            "struct point {\n    int x, y;\n};\n\nvoid step(struct point *p)\n{\n    ++p->x;\n}\n",
            false,
            false,
        ),
        (
            "a.c",
            "c-ts-mode",
            "#include <stdio.h>\n\n// Write a label.\nvoid label(const char *s)\n{\n    printf(\"[%s]\\n\", s);\n}\n",
            false,
            false,
        ),
        (
            "a.c",
            "c-ts-mode",
            "#ifdef DEBUG\nint debug = 1;\n#else\nint debug = 0;\n#endif\n\nint enabled(void) { return debug; }\n",
            false,
            false,
        ),
        (
            "a.lua",
            "lua-ts-mode",
            "-- The default greeting.\nlocal greet = function(name)\n    return \"Hello, \" .. name\nend\nprint(greet(\"café\"))\n",
            false,
            false,
        ),
        (
            "a.lua",
            "lua-ts-mode",
            "local values = { 2, 4, 6 }\nfor i, value in ipairs(values) do\n    print(i, value)\nend\n",
            false,
            false,
        ),
        (
            "a.lua",
            "lua-ts-mode",
            "local function label(key)\n    local names = { a = \"apple\", b = \"berry\" }\n    return names[key]\nend\n",
            false,
            false,
        ),
        (
            "a.css",
            "css-ts-mode",
            ".link:hover,\n.link:focus {\n    color: rgb(10, 20, 30);\n    padding: 0.5em 1em;\n}\n",
            false,
            false,
        ),
        (
            "a.css",
            "css-ts-mode",
            "/* Size the main panel. */\n#panel {\n    width: calc(100% - 2rem);\n    background: #fff;\n}\n",
            false,
            false,
        ),
        (
            "a.css",
            "css-ts-mode",
            ".label[data-state=\"ok\"]::before {\n    content: \"Café (open)\";\n    display: inline-block;\n}\n",
            false,
            false,
        ),
        (
            "a.html",
            "html-ts-mode",
            "<article>\n  <h2>Chapter one</h2>\n  <p>See <a href=\"next.html\">next</a>.</p>\n</article>\n",
            false,
            false,
        ),
        (
            "a.html",
            "html-ts-mode",
            "<!-- A list of names. -->\n<ul>\n  <li>Tom &amp; Lee</li>\n  <li>Zoë</li>\n</ul>\n",
            false,
            false,
        ),
        (
            "a.html",
            "html-ts-mode",
            "<form method=\"post\">\n  <label for=\"q\">Search</label>\n  <input id=\"q\" name=\"q\">\n</form>\n",
            false,
            false,
        ),
        (
            "a.py",
            "python-ts-mode",
            "# Display the first result.\ndef first(items):\n    \"\"\"Return the first item.\"\"\"\n    if items:\n        return items[0]\n    return None\n",
            false,
            false,
        ),
        (
            "a.py",
            "python-ts-mode",
            "class Greeter:\n    def greet(self, name):\n        words = [\"Hello\", name]\n        return \", \".join(words)\n",
            false,
            false,
        ),
        (
            "a.py",
            "python-ts-mode",
            "def label(key):\n    names = {\n        \"a\": \"café\",\n        \"b\": \"bakery\",\n    }\n    return f\"{key}: {names[key]}\"\n",
            false,
            false,
        ),
        (
            "a.rs",
            "rust-ts-mode",
            "/// A point in the plane.\nstruct Point {\n    x: i32,\n    y: i32,\n}\n\nimpl Point {\n    fn sum(&self) -> i32 {\n        self.x + self.y\n    }\n}\n",
            false,
            false,
        ),
        (
            "a.rs",
            "rust-ts-mode",
            "fn label(id: Option<u32>) -> String {\n    match id {\n        Some(n) => format!(\"item {n}\"),\n        None => \"café\".into(),\n    }\n}\n",
            false,
            false,
        ),
        (
            "a.rs",
            "rust-ts-mode",
            "fn even(xs: &[u32]) -> Vec<u32> {\n    xs.iter()\n        .copied()\n        .filter(|n| n % 2 == 0)\n        .collect()\n}\n",
            false,
            false,
        ),
        (
            "app.html",
            "mhtml-ts-mode",
            "<main>\n  <!-- Greeting. -->\n  <p id=\"hello\">Hello, Zoë.</p>\n  <script>\n    const el = document.getElementById(\"hello\");\n    el.hidden = false;\n  </script>\n</main>\n",
            false,
            false,
        ),
        (
            "app.html",
            "mhtml-ts-mode",
            "<style>\n  /* Main menu. */\n  nav a {\n    color: navy;\n    padding: 2px;\n  }\n</style>\n<nav><a href=\"home.html\">Home</a></nav>\n",
            false,
            false,
        ),
        (
            "app.html",
            "mhtml-ts-mode",
            "<div class=\"card\">\n  <style>.card { margin: 0; }</style>\n  <script>\n    function show(x) {\n      return x + 1;\n    }\n  </script>\n</div>\n",
            false,
            false,
        ),
        (
            "a.hcl",
            "hcl-mode",
            "# Public endpoint\nservice \"web\" {\n  port = 8080\n  tags = [\"http\", \"café\"]\n}\n",
            false,
            false,
        ),
        (
            "a.hcl",
            "hcl-mode",
            "variable \"name\" {\n  default = \"world\"\n}\n\noutput \"hello\" {\n  value = \"Hello, ${var.name}!\"\n}\n",
            false,
            false,
        ),
        (
            "a.hcl",
            "hcl-mode",
            "job \"worker\" {\n  group \"jobs\" {\n    task \"run\" {\n      driver = \"exec\"\n    }\n  }\n}\n",
            false,
            false,
        ),
        (
            "CMakeLists.txt",
            "cmake-ts-mode",
            "# Add a test program.\nfunction(add_test_app name)\n  add_executable(${name} test.c)\nendfunction()\n",
            false,
            false,
        ),
        (
            "CMakeLists.txt",
            "cmake-ts-mode",
            "set(SOURCES\n  main.cpp\n  util.cpp)\nforeach(src IN LISTS SOURCES)\n  message(STATUS \"Source: ${src}\")\nendforeach()\n",
            false,
            false,
        ),
        (
            "CMakeLists.txt",
            "cmake-ts-mode",
            "if(WIN32)\n  set(label \"café\")\nelse()\n  set(label [=[Hello, world!]=])\nendif()\n",
            false,
            false,
        ),
        (
            "A.java",
            "java-ts-mode",
            "class A {\n    /** Show a label. */\n    @Override\n    public String toString() {\n        return \"café\";\n    }\n}\n",
            false,
            false,
        ),
        (
            "A.java",
            "java-ts-mode",
            "class A {\n    int sum(int[] values) {\n        int total = 0;\n        for (int value : values) {\n            total += value;\n        }\n        return total;\n    }\n}\n",
            false,
            false,
        ),
        (
            "A.java",
            "java-ts-mode",
            "class A {\n    void show(List<String> names) {\n        names.stream()\n            .filter(s -> !s.isEmpty())\n            .forEach(System.out::println);\n    }\n}\n",
            false,
            false,
        ),
        (
            "a.ts",
            "typescript-ts-mode",
            "interface Item<T> {\n  name: string;\n  value?: T;\n}\n\nconst item: Item<number> = { name: \"x\", value: 1 };\n",
            false,
            false,
        ),
        (
            "a.ts",
            "typescript-ts-mode",
            "export const labels = (names: string[]) =>\n  names.map(name => `Hello, ${name}!`);\n",
            false,
            false,
        ),
        (
            "a.ts",
            "typescript-ts-mode",
            "class View {\n  // Render a heading.\n  render(title?: string) {\n    return title?.trim() ?? \"café\";\n  }\n}\n",
            false,
            false,
        ),
        (
            "a.json",
            "json-ts-mode",
            "[\n  {\"id\": 1, \"name\": \"café\"},\n  {\"id\": 2, \"name\": null}\n]\n",
            false,
            false,
        ),
        (
            "a.json",
            "json-ts-mode",
            "{\n  \"message\": \"say \\\"hello\\\"\",\n  \"path\": \"a/b\",\n  \"enabled\": false\n}\n",
            false,
            false,
        ),
        (
            "a.json",
            "json-ts-mode",
            "{\n  \"matrix\": [\n    [1, 2],\n    [3, 4]\n  ],\n  \"options\": {}\n}\n",
            false,
            false,
        ),
        (
            "BUILD",
            "bazel-mode",
            "load(\"//tools:rules.bzl\", \"client\")\n\n# Café assets\nclient(\n    name = \"web\",\n    srcs = glob([\"*.js\"]),\n)\n",
            false,
            false,
        ),
        (
            "BUILD",
            "bazel-mode",
            "cc_binary(\n    name = \"app\",\n    deps = select({\n        \":debug\": [\":log\"],\n        \"//conditions:default\": [],\n    }),\n)\n",
            false,
            false,
        ),
        (
            "rules.bzl",
            "bazel-mode",
            "def sources(names):\n    \"\"\"Return the source labels.\"\"\"\n    return [\":\" + name for name in names]\n",
            false,
            false,
        ),
        (
            "contact.proto",
            "protobuf-ts-mode",
            "syntax = \"proto3\";\npackage address;\n\n// A café guest.\nmessage Guest {\n  string name = 1;\n  repeated string tags = 2;\n}\n",
            false,
            false,
        ),
        (
            "service.proto",
            "protobuf-ts-mode",
            "syntax = \"proto3\";\n\nservice Greeter {\n  // Look up a greeting.\n  rpc Hello (Request) returns (Reply);\n}\n",
            false,
            false,
        ),
        (
            "state.proto",
            "protobuf-ts-mode",
            "syntax = \"proto3\";\n\nmessage Task {\n  enum State {\n    UNKNOWN = 0;\n    DONE = 1;\n  }\n  State state = 1;\n}\n",
            false,
            false,
        ),
        (
            "notes.md",
            "markdown-ts-mode",
            "## Roadmap\n\n- [ ] Draft the **first** section.\n  - Review [notes](notes.md).\n- [x] Ship it.\n",
            false,
            false,
        ),
        (
            "sample.md",
            "markdown-ts-mode",
            "# Example\n\nA small `code` sample.\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n",
            false,
            false,
        ),
        (
            "guide.md",
            "markdown-ts-mode",
            "# Café\n\n> Here is a *quote*.  Read on.\n\n| Name | Count |\n| ---- | ----- |\n| Tea  | 2     |\n",
            false,
            false,
        ),
    ];

    // Each group is a complete step so reduction never splits a
    // binding or a prompt and its answer. Save both files to compare
    // edits to the background buffer as well as the selected buffer.
    const VISIT: &[&str] = &[
        "C-x C-f b.txt RET",
        "C-x 4 f b.txt RET",
        "C-x 2 C-x o C-x C-f b.txt RET",
        "C-x 3 C-x o C-x C-f b.txt RET",
    ];
    const EXTRACT: &[&str] = &[
        "M-@ M-w",
        "C-a C-SPC C-e M-w",
        "M-< C-SPC C-n M-w",
        "M-< C-SPC M-f C-w",
        "M-< C-k",
        "M-< M-k",
        "M-> C-x DEL",
        "C-x h M-w",
        "M-< C-SPC M-f C-x r s a",
        "M-< C-SPC C-n C-f C-x r r a",
    ];
    const TASKS: &[&str] = &[
        "C-s beta RET C-SPC M-f C-w C-y",
        "M-% a RET A RET !",
        "M-% beta RET two RET y",
        "M-% alpha RET first RET C-r x C-M-c !",
        "C-x ( C-a > SPC C-n C-x ) C-x e",
        "C-x ( C-a x C-e C-x ) C-n C-x e",
        "C-SPC C-n M-f C-x r k C-e C-x r y",
        "C-SPC C-n C-f C-x r t > RET",
        "C-SPC C-n C-f C-x r o",
        "C-SPC C-n C-x n n SPC M-> x C-x n w",
        "C-x r SPC a M-> ! C-x r j a",
        "C-x r n b C-x r + b C-x r i b",
        "C-k C-n C-y C-/ C-/",
        "C-x h C-M-\\",
        "M-f M-t C-/ C-?",
        "C-x f 1 8 RET M-q",
        "C-n C-e RET café SPC 漢字",
        "M-> C-x C-SPC",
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
        profile: Profile,
        filename: &'static str,
        mode: Option<&'static str>,
        text: &'static str,
        second_file: Option<(&'static str, &'static str)>,
        point: usize,
        keys: Vec<&'static str>,
    }

    impl Random {
        /// Prepare a handoff from a task list. Keep choices at command
        /// boundaries so a prompt always gets its answer and a later step
        /// can revisit an earlier edit in another buffer.
        fn session(rng: &mut Rng) -> Self {
            let text = rng.pick(&[
                "Queue\nTODO sync the calendar\nTODO update the guide\n",
                "Équipe\nTODO review the café menu\nTODO sync the 東京 index\n",
                "Week 3\nTODO fix the timer\nTODO sync the cache\nTODO call Jo\n",
            ]);
            let (copy, insert) = match rng.below(3) {
                0 => ("M-w", "C-y"),
                1 => ("C-x r s t", "C-x r i t"),
                _ => ("C-w C-y", "C-y"),
            };
            let keys = vec![
                rng.pick(&["C-s sync RET", "M-> C-r sync RET"]),
                "C-a C-x r SPC p C-SPC C-n",
                copy,
                rng.pick(&[
                    "C-x 4 f notes.txt RET",
                    "C-x 3 C-x o C-x C-f notes.txt RET",
                    "C-x 2 C-x o C-x C-f notes.txt RET",
                ]),
                rng.pick(&["M->", "C-n", "C-s Pending RET C-a"]),
                insert,
                "C-x r w w M-<",
                rng.pick(&[
                    "M-% TODO RET DONE RET !",
                    "C-s TODO RET M-b M-l",
                    "C-s sync RET C-e !",
                ]),
                "C-x C-s",
                rng.pick(&["C-/", "C-/ C-?", "C-/ C-a - SPC", "M-< C-e SPC today"]),
                rng.pick(&["C-x C-f draft C-g", "C-s typo C-g C-g", "M-% TODO RET C-g"]),
                rng.pick(&["C-x o", "C-x r j p", "C-x b queue.txt RET"]),
                "M-< C-s sync RET C-a",
                rng.pick(&[
                    "M-% TODO RET DONE RET .",
                    "C-SPC C-n C-w",
                    "C-e SPC ok",
                    "- SPC",
                ]),
                "C-x C-s",
                rng.pick(&["C-/ C-?", "C-/ C-e SPC later", "C-/", "M-<"]),
                "C-x 1 C-x C-f log.txt RET",
                rng.pick(&["C-x x i notes.txt RET", "C-x x i queue.txt RET"]),
                "M-< Sent RET C-x C-s",
                rng.pick(&[
                    "C-x r j w M-< C-s sync RET",
                    "C-x r j p",
                    "C-x b queue.txt RET M-< C-s TODO RET",
                ]),
                rng.pick(&["C-u C-x s", "C-x C-s", "C-/", "C-x r j w"]),
            ];
            Self {
                profile: Profile::Sessions,
                filename: "queue.txt",
                mode: None,
                text,
                second_file: Some(("notes.txt", "Handoff\nPending\n")),
                point: 0,
                keys,
            }
        }

        fn workflow(rng: &mut Rng) -> Self {
            // Start on a real character boundary, including EOF.
            let text = rng.pick(TEXTS);
            let point = rng.below(text.chars().count() + 1);
            let point = text
                .char_indices()
                .nth(point)
                .map_or(text.len(), |(p, _)| p);
            let extract = rng.pick(EXTRACT);
            let insert = if extract.contains("C-x r") {
                "C-x r i a"
            } else {
                "C-y"
            };
            let mut keys = vec![
                extract,
                rng.pick(VISIT),
                rng.pick(&["M-<", "M->", "C-n", "M-f", "C-e"]),
                insert,
                "M-<",
                rng.pick(TASKS),
                "C-x C-s",
                "C-x b t.txt RET",
                rng.pick(&["C-a", "C-e", "M-f", "M->", "M-<"]),
                rng.pick(&["x", "RET", "C-y", "C-/", "M-q", "M-u", "C-t"]),
                "C-x C-s",
            ];
            if rng.below(2) == 0 {
                keys.push("C-x b b.txt RET");
            }
            Self {
                filename: "t.txt",
                mode: None,
                text,
                second_file: Some(("b.txt", SECOND_TEXT)),
                point,
                keys,
                profile: Profile::Workflows,
            }
        }

        fn new(seed: u64, profile: Profile) -> Random {
            Self::generate(
                seed,
                profile,
                std::env::var("NOEL_FUZZ_MODE").ok().as_deref(),
            )
        }

        fn generate(seed: u64, profile: Profile, only: Option<&str>) -> Random {
            let mut rng = Rng::new(seed);
            let effective = match profile {
                Profile::Expanded => match rng.below(100) {
                    0..=34 => Profile::Languages,
                    35..=59 => Profile::Workflows,
                    60..=79 => Profile::Text,
                    80..=89 => Profile::Minibuffer,
                    _ => Profile::Windows,
                },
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
                Profile::Workflows => return Self::workflow(&mut rng),
                Profile::Sessions => return Self::session(&mut rng),
                Profile::Modes | Profile::Languages | Profile::Config | Profile::Varied => {
                    let (base, extra) = match effective {
                        Profile::Config => (CONFIG_FIXTURES, &[][..]),
                        Profile::Varied if FILTERED_FIXTURES.iter().any(|f| Some(f.1) == only) => {
                            (FILTERED_FIXTURES, &[][..])
                        }
                        Profile::Varied => (CONFIG_FIXTURES, MORE_FIXTURES),
                        Profile::Modes if only.is_none() => (MODE_FIXTURES, &[][..]),
                        _ => (MODE_FIXTURES, EXTRA_MODES),
                    };
                    let fixtures: Vec<_> = base
                        .iter()
                        .chain(extra)
                        .filter(|f| only.is_none_or(|m| m == f.1))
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
                Profile::All | Profile::Expanded => unreachable!(),
                Profile::Text | Profile::Minibuffer => {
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
                    Profile::Modes | Profile::Languages | Profile::Config | Profile::Varied
                        if rng.below(100) < 45 =>
                    {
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
                profile: effective,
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
                "# Random keys (just oracle-fuzz)\n--- file {}\n",
                self.filename
            );
            let start = out.len();
            out.push_str(before);
            out.push_str("<point>");
            out.push_str(after);
            out.push_str(eof);
            // A unified diff's old-file header would start a new
            // section in the case format. Put the inactive mark at
            // the start of that header, independent of point.
            if self.mode == Some("diff-mode")
                && let Some(offset) = self.text.find("--- ")
            {
                let shift = if self.point < offset {
                    "<point>".len()
                } else {
                    0
                };
                out.insert_str(start + offset + shift, "<mark>");
            }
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

    #[test]
    #[ignore = "requires the oracle Emacs"]
    fn worker_does_not_expand_words_from_a_previous_file() {
        let emacs = PathBuf::from(
            std::env::var("NOEL_ORACLE_EMACS").unwrap_or_else(|_| "/opt/bin/emacs".into()),
        );
        let mut worker = EmacsWorker::new(emacs.clone());
        let dir = TempDir::new("oracle-worker");
        let path = dir.path().join("trial.case");
        // Decoding the non-ASCII file can leave a copy in a hidden
        // buffer, making "users" an expansion in an unrelated case.
        std::fs::write(
            &path,
            "--- file a.txt\nUPDATE users name Zoë\n--- keys\nC-f\n",
        )
        .unwrap();
        worker.record(&path).unwrap();
        std::fs::write(&path, "--- file b.txt\nus<point>ers\n--- keys\nM-/\n").unwrap();
        let reused = worker.record(&path).unwrap();
        assert_eq!(reused, record_oneshot(&emacs, &path).unwrap());
    }

    /// One-shot `harness.el` run used to verify any finding cleanly without
    /// persistent worker state.
    fn record_oneshot(emacs: &Path, path: &Path) -> Option<Expected> {
        let out = path.with_extension("expected.json");
        let _ = std::fs::remove_file(&out);
        let harness = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle/harness.el");
        let mut log = std::fs::File::create(path.with_extension("log")).unwrap();
        let mut child = Command::new(emacs)
            .args(["-Q", "--batch", "-l"])
            .arg(harness)
            .arg(path)
            .arg(&out)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log.try_clone().unwrap())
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
                    let _ = writeln!(log, "Oracle Emacs timed out after 60 seconds");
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
        let root = cases_dir();
        for (name, _) in divergences::load(&root) {
            let path = root.join(format!("{name}.case"));
            let mut case = Case::load(&path).unwrap();
            let mut want: Expected = serde_json::from_slice(
                &std::fs::read(path.with_extension("expected.json")).unwrap(),
            )
            .unwrap();
            let mut got = run_case(&case);
            case.name = "generated".into();
            assert!(reviewed(&case, &want, &got), "{name}");
            got.point += 1;
            assert!(!reviewed(&case, &want, &got));
            got.point -= 1;
            want.modified = !want.modified;
            assert!(!reviewed(&case, &want, &got));
            want.modified = !want.modified;
            case.point = if case.point == Some(0) { None } else { Some(0) };
            assert!(!reviewed(&case, &want, &got));
        }
    }

    /// Input and both snapshots stay attached to the original seed, even
    /// if reduction later finds another way to expose the same problem.
    struct Comparison {
        outcome: &'static str,
        want: Option<Expected>,
        got: Option<Expected>,
        error: Option<String>,
    }

    impl Comparison {
        fn new(name: &str, source: &str, want: Option<Expected>) -> Self {
            let case = Case::parse(name, source).unwrap_or_else(|e| panic!("{source}: {e}"));
            if let Some(mode) = case.mode.as_deref() {
                assert!(
                    noel_core::buffer::Mode::from_command(mode).is_some(),
                    "unknown mode {mode}"
                );
            }
            // Both batch harnesses move by unwrapped lines, even when
            // a command creates one wider than the initial window.
            let result = std::panic::catch_unwind(|| run_case(&case));
            let (got, error) = match result {
                Ok(got) => (Some(got), None),
                Err(panic) => (
                    None,
                    Some(
                        panic
                            .downcast_ref::<String>()
                            .cloned()
                            .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                            .unwrap_or_else(|| "noel panicked".into()),
                    ),
                ),
            };
            let outcome = match (&want, &got) {
                (None, _) => "missing",
                (Some(want), Some(got)) if want == got => "matched",
                (Some(want), Some(got)) if reviewed(&case, want, got) => "reviewed",
                _ => "different",
            };
            Self {
                outcome,
                want,
                got,
                error,
            }
        }

        fn fields(&self) -> String {
            match (&self.want, &self.got) {
                (None, _) => "missing".into(),
                (_, None) => "panic".into(),
                (Some(want), Some(got)) => {
                    let mut fields = Vec::new();
                    changed_fields(want, got, |name, _, _| fields.push(name));
                    fields.join(",")
                }
            }
        }

        fn save(&self, out: &Path, seed: u64, random: &Random) {
            let path = out.join(format!("fuzz-{seed}.case"));
            std::fs::write(&path, random.source()).unwrap();
            for (suffix, snapshot) in [("expected.json", &self.want), ("actual.json", &self.got)] {
                let file = path.with_extension(suffix);
                if let Some(state) = snapshot {
                    let json = serde_json::to_string_pretty(state).unwrap();
                    std::fs::write(file, format!("{json}\n")).unwrap();
                } else {
                    let _ = std::fs::remove_file(file);
                }
            }
        }
    }

    fn trial(worker: &mut EmacsWorker, path: &Path, random: &Random, fresh: bool) -> Comparison {
        let source = random.source();
        std::fs::write(path, &source).unwrap();
        let want = if fresh {
            record_oneshot(&worker.emacs, path)
        } else {
            worker.record(path)
        };
        let mut result = Comparison::new("fuzz", &source, want);
        if fresh && result.want.is_none() {
            result.error = std::fs::read_to_string(path.with_extension("log"))
                .ok()
                .map(|s| s.chars().take(2048).collect());
        }
        result
    }

    /// Keep only reductions that exhibit the original changed fields.
    /// A missing recording or an unrelated error is never a reduction.
    fn reduce(
        worker: &mut EmacsWorker,
        path: &Path,
        original: &Random,
        fields: &str,
    ) -> Option<(Random, Comparison)> {
        let mut shorter = original.clone();
        for i in (0..original.keys.len()).rev() {
            if shorter.keys.len() == 1 {
                break;
            }
            let key = shorter.keys.remove(i);
            let result = trial(worker, path, &shorter, false);
            if result.outcome != "different" || result.fields() != fields {
                shorter.keys.insert(i, key);
            }
        }
        if shorter.keys == original.keys {
            return None;
        }
        let confirmed = trial(worker, path, &shorter, true);
        if confirmed.outcome == "different" && confirmed.fields() == fields {
            Some((shorter, confirmed))
        } else {
            worker.reset();
            None
        }
    }

    #[test]
    fn generators_preserve_old_inputs_and_generate_real_modes() {
        if std::env::var_os("NOEL_FUZZ_MODE").is_none() {
            let varied = Random::new(2027510000, Profile::Varied);
            assert_eq!(
                varied.source(),
                Random::new(2027510000, Profile::Varied).source()
            );
            let original = Random::new(2026128212, Profile::All);
            assert_eq!(original.mode, Some("ruby-ts-mode"));
            assert_eq!(
                original.keys.join(" "),
                "C-M-\\ C-j C-M-t C-/ C-M-SPC M-; M-j"
            );
        }
        let mut modes = std::collections::BTreeSet::new();
        for &(_, name, _, _, _) in MODE_FIXTURES.iter().chain(EXTRA_MODES) {
            assert!(modes.insert(name));
        }
        for &(filename, name, text, _, _) in MODE_FIXTURES
            .iter()
            .chain(EXTRA_MODES)
            .chain(CONFIG_FIXTURES)
            .chain(MORE_FIXTURES)
            .chain(FILTERED_FIXTURES)
        {
            assert!(modes.contains(name));
            let mode = noel_core::buffer::Mode::from_command(name).unwrap();
            assert_eq!(mode.command(), name);
            let mut input = Random {
                profile: Profile::Languages,
                filename,
                mode: Some(name),
                text,
                second_file: None,
                point: text.len(),
                keys: vec!["C-f"],
            };
            // Exercise point on both sides of every diff header,
            // including inside the case format's section delimiter.
            for point in (0..=text.len())
                .filter(|&p| p == text.len() || (name == "diff-mode" && text.is_char_boundary(p)))
            {
                input.point = point;
                let case = Case::parse("mode", &input.source()).unwrap();
                assert_eq!(case.files[0].contents, text);
                assert_eq!(case.point, Some(point));
                if name == "diff-mode" {
                    assert_eq!(case.mark, text.find("--- "));
                }
            }
        }
        for keys in TASKS.iter().chain(VISIT).chain(EXTRACT) {
            parse_keys_with_wait(keys).unwrap_or_else(|e| panic!("{keys}: {e}"));
        }
        let case = Case::parse("workflow", &Random::new(87, Profile::Workflows).source()).unwrap();
        assert_eq!(case.files.len(), 2);
    }

    // A matched session can still be meaningless if an earlier prompt
    // swallowed the remaining keys. Check the handoff without Emacs too.
    #[test]
    fn generated_sessions_write_the_log_and_return_to_an_edited_file() {
        for seed in 0..32 {
            let input = Random::new(seed, Profile::Sessions);
            let case = Case::parse("handoff", &input.source()).unwrap();
            let result = run_case(&case);
            assert!(result.minibuffer.is_none(), "seed {seed}");
            let restored_split = input.keys.iter().any(|k| k.starts_with("C-x r j w"));
            let selected = if restored_split {
                "notes.txt"
            } else {
                "queue.txt"
            };
            assert_eq!(result.buffer, selected, "seed {seed}");
            assert_eq!(result.files.len(), 3, "seed {seed}");
            assert!(result.files["notes.txt"].contains("sync"), "seed {seed}");
            let log = result.files["log.txt"].strip_prefix("Sent\n").unwrap();
            if input.keys.contains(&"C-x x i notes.txt RET") {
                assert!(
                    log.starts_with("Handoff") && log.contains("sync"),
                    "seed {seed}"
                );
            } else {
                assert_eq!(log.lines().next(), input.text.lines().next(), "seed {seed}");
            }
        }
    }

    // The author's hcl-end-of-defun can loop at point-max when it
    // never sees the nesting depth drop. Both major modes use it,
    // including via mark-defun and prog-fill-reindent-defun. These
    // headless tests exercise noel only: there is no GNU final state.
    fn run_hcl_case(name: &str, source: &str) -> Expected {
        let case = Case::parse(name, source).unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(run_case(&case));
        });
        rx.recv_timeout(Duration::from_secs(15))
            .unwrap_or_else(|e| panic!("{name}: {e}\n{source}"))
    }

    #[test]
    fn unfinished_hcl_blocks_stop_at_buffer_end() {
        for (file, mode) in [("a.hcl", "hcl-mode"), ("a.tf", "terraform-mode")] {
            for (text, indented) in [
                ("x{", "x{"),
                ("x {\nkey = 42\n", "x {\n  key = 42\n"),
                (
                    "x {\nkey = \"unterminated\n}\n",
                    "x {\n  key = \"unterminated\n}\n",
                ),
            ] {
                let eof = if text.ends_with('\n') { "" } else { "<eof>\n" };
                let end = text.chars().count() + 1;
                for keys in ["C-M-e", "C-M-h", "M-q"] {
                    let source = format!(
                        "--- file {file}\n<point>{text}{eof}--- mode {mode}\n--- keys\n{keys}\n"
                    );
                    let got = run_hcl_case(mode, &source);
                    assert_eq!(
                        got.text,
                        if keys == "M-q" { indented } else { text },
                        "{source}"
                    );
                    assert_eq!(got.point, if keys == "C-M-e" { end } else { 1 }, "{source}");
                    assert_eq!(got.mark_active, keys == "C-M-h", "{source}");
                    assert_eq!(got.mark, (keys == "C-M-h").then_some(end), "{source}");
                }
            }
        }
    }

    #[test]
    fn hcl_sessions_that_timed_out_in_emacs() {
        use sha2::{Digest, Sha256};

        // Use the original generator profile and mode filter, independent
        // of the environment. The first campaign sampled all languages.
        const EXPANDED: &[u64] = &[
            2027004922, 2027007686, 2027012954, 2027014531, 2027018304, 2027018422, 2027020089,
            2027020944, 2027021065, 2027022175, 2027022715, 2027022825, 2027025107, 2027025466,
            2027025521, 2027026684, 2027028370, 2027028528, 2027029271, 2027032422, 2027033137,
            2027036067, 2027039578, 2027041210, 2027042257, 2027045525, 2027051168, 2027051743,
            2027055765, 2027056361, 2027056530, 2027057364, 2027058491, 2027058586, 2027059290,
            2027059467, 2027059644, 2027060886, 2027061656, 2027064484, 2027065257, 2027070059,
            2027070868, 2027075336, 2027076295, 2027076372, 2027077122, 2027077431, 2027079851,
            2027080364, 2027082504, 2027086479, 2027087594, 2027090753, 2027094153, 2027094813,
            2027100303,
        ];
        const LANGUAGES: &[u64] = &[
            2028200505, 2028200526, 2028200547, 2028200606, 2028200663, 2028200781, 2028200796,
            2028200887,
        ];
        const VARIED: &[u64] = &[
            2028210508, 2028210586, 2028210611, 2028210682, 2028210698, 2028210707, 2028210783,
            2028210933,
        ];
        let mut inputs = Sha256::new();
        for (profile, mode, seeds) in [
            (Profile::Expanded, None, EXPANDED),
            (Profile::Languages, Some("hcl-mode"), LANGUAGES),
            (Profile::Varied, Some("hcl-mode"), VARIED),
        ] {
            for &seed in seeds {
                let input = Random::generate(seed, profile, mode);
                let source = input.source();
                inputs.update(&source);
                let got = run_hcl_case(&seed.to_string(), &source);
                let positions = 1..=got.text.chars().count() + 1;
                assert_eq!(got.buffer, input.filename, "{seed}");
                assert!(positions.contains(&got.point), "{seed}");
                assert!(got.mark.is_none_or(|m| positions.contains(&m)), "{seed}");
                assert!(!got.exited && got.minibuffer.is_none(), "{seed}");
            }
        }
        // Pin the 73 original input cases, in seed order. A change in
        // fixture order or key distribution must not lose this coverage.
        assert_eq!(
            format!("{:x}", inputs.finalize()),
            "20c0a5115d1d719d69a980efe1594fbd4f863748e863f1c6a19856fb5bc13af9"
        );
    }

    /// A stored campaign can be replayed against another build without
    /// waiting for GNU Emacs again or regenerating any input. Read one
    /// complete session per worker, even for very large recordings.
    #[test]
    #[ignore = "replay a sessions-*.jsonl file from NOEL_FUZZ_REPLAY"]
    fn replay_recordings() {
        #[derive(serde::Deserialize)]
        struct Recording {
            seed: u64,
            mode: String,
            case: String,
            outcome: String,
            emacs: Option<Expected>,
        }
        let path = PathBuf::from(std::env::var_os("NOEL_FUZZ_REPLAY").expect("NOEL_FUZZ_REPLAY"));
        let input = Mutex::new(BufReader::new(std::fs::File::open(&path).unwrap()).lines());
        let out = std::env::var_os("NOEL_FUZZ_OUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| path.parent().unwrap().to_owned());
        std::fs::create_dir_all(&out).unwrap();
        let stem = path.file_stem().unwrap().to_string_lossy();
        let table = out.join(format!("replay-{stem}.tsv"));
        let changed = out.join(format!("changed-{stem}.jsonl"));
        let log = Mutex::new(std::fs::File::create(changed).unwrap());
        let results = Mutex::new(BTreeMap::new());
        std::thread::scope(|scope| {
            for _ in 0..workers() {
                scope.spawn(|| {
                    loop {
                        let Some(line) = input.lock().unwrap().next() else {
                            break;
                        };
                        let original: Recording = serde_json::from_str(&line.unwrap()).unwrap();
                        let seed = original.seed;
                        let current = Comparison::new("replay", &original.case, original.emacs);
                        if original.outcome != current.outcome {
                            let mut row = serde_json::to_vec(&serde_json::json!({
                                "seed": seed, "case": original.case, "was": original.outcome,
                                "outcome": current.outcome, "emacs": current.want,
                                "noel": current.got, "error": current.error
                            }))
                            .unwrap();
                            row.push(b'\n');
                            log.lock().unwrap().write_all(&row).unwrap();
                        }
                        let record = (
                            original.mode,
                            original.outcome,
                            current.outcome,
                            current.fields(),
                        );
                        let prior = results.lock().unwrap().insert(seed, record);
                        assert!(prior.is_none(), "duplicate seed {seed}");
                    }
                });
            }
        });
        let results = results.into_inner().unwrap();
        assert!(!results.is_empty(), "empty recording {}", path.display());
        let mut counts = BTreeMap::new();
        let mut rows = String::from("seed\tmode\tbefore\toutcome\tfields\n");
        for (seed, (mode, before, status, fields)) in &results {
            *counts.entry(*status).or_insert(0_u64) += 1;
            rows.push_str(&format!("{seed}\t{mode}\t{before}\t{status}\t{fields}\n"));
        }
        std::fs::write(&table, rows).unwrap();
        eprintln!(
            "{} replayed, {counts:?} ({})",
            results.len(),
            table.display()
        );
        assert!(!counts.contains_key("different") && !counts.contains_key("missing"));
    }

    fn workers() -> u64 {
        let parallel = std::thread::available_parallelism().map_or(4, |n| n.get());
        std::env::var("NOEL_FUZZ_WORKERS")
            .map(|n| {
                n.parse::<u64>()
                    .expect("NOEL_FUZZ_WORKERS must be a number")
            })
            .unwrap_or(parallel as u64)
            .max(1)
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
        let out = std::env::var_os("NOEL_FUZZ_OUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/oracle-fuzz")
            });
        std::fs::create_dir_all(&out).unwrap();
        let id = format!("{first}-{profile:?}");
        let sessions = out.join(format!("sessions-{id}.jsonl"));
        let log = Mutex::new(std::fs::File::create(sessions).unwrap());
        let outcomes = Mutex::new(BTreeMap::new());
        let next = AtomicU64::new(0);
        let workers = workers().min(cases.max(1));
        let shorten = number("NOEL_FUZZ_REDUCE", 1) != 0;
        std::thread::scope(|scope| {
            for _ in 0..workers {
                let (log, outcomes, next, emacs, out) = (&log, &outcomes, &next, &emacs, &out);
                scope.spawn(move || {
                    let dir = TempDir::new("oracle-fuzz");
                    let path = dir.path().join("trial.case");
                    let mut worker = EmacsWorker::new(emacs.clone());
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= cases {
                            break;
                        }
                        let seed = first.wrapping_add(i);
                        let random = Random::new(seed, profile);
                        let mode = random.mode.unwrap_or("text-mode");
                        let mut original = trial(&mut worker, &path, &random, false);
                        let fresh = original.outcome != "matched";
                        if fresh {
                            // This also retries every failed worker recording.
                            // Never infer an agreement from an absent oracle.
                            original = trial(&mut worker, &path, &random, true);
                            if original.outcome != "different" {
                                worker.reset();
                            }
                        }
                        let status = original.outcome;
                        let fields = original.fields();
                        let reduction = if status == "different" && shorten {
                            reduce(&mut worker, &path, &random, &fields)
                        } else {
                            None
                        };
                        let group = if matches!(status, "different" | "missing") {
                            let (input, state) = reduction
                                .as_ref()
                                .map_or((&random, &original), |(short, confirmed)| {
                                    (short, confirmed)
                                });
                            state.save(out, seed, input);
                            Some(input.keys.join(" "))
                        } else {
                            None
                        };

                        // Write one complete line per seed. A long campaign
                        // can be inspected while other workers are running.
                        let mut row = serde_json::to_vec(&serde_json::json!({
                            "seed": seed, "mode": mode, "profile": format!("{:?}", random.profile),
                            "outcome": status, "case": random.source(), "fresh": fresh,
                            "emacs": original.want, "noel": original.got, "error": original.error,
                            "fields": fields, "group": group,
                        }))
                        .unwrap();
                        row.push(b'\n');
                        log.lock().unwrap().write_all(&row).unwrap();
                        outcomes
                            .lock()
                            .unwrap()
                            .insert(seed, (mode, status, fields, group));
                    }
                });
            }
        });

        let outcomes = outcomes.into_inner().unwrap();
        assert_eq!(outcomes.len() as u64, cases);
        let mut table = String::from("seed\tmode\toutcome\n");
        let mut counts = BTreeMap::new();
        let mut groups = BTreeMap::new();
        for (seed, (mode, status, fields, group)) in outcomes {
            table.push_str(&format!("{seed}\t{mode}\t{status}\n"));
            *counts.entry(status).or_insert(0_u64) += 1;
            if let Some(keys) = group {
                let key = format!("{mode}\t{fields}\t{keys}");
                groups.entry(key).or_insert((0_u64, seed)).0 += 1;
            }
        }
        let mut ranked: Vec<_> = groups.into_iter().collect();
        ranked.sort_by_key(|(_, (n, seed))| (std::cmp::Reverse(*n), *seed));
        let mut report = String::from("count\tseed\tmode\tfields\tkeys\n");
        for (k, (n, seed)) in &ranked {
            report.push_str(&format!("{n}\t{seed}\t{k}\n"));
        }
        let count = |status| counts.get(status).copied().unwrap_or(0);
        let results = out.join(format!("results-{id}.tsv"));
        let groups = out.join(format!("groups-{id}.tsv"));
        std::fs::write(&results, table).unwrap();
        std::fs::write(&groups, &report).unwrap();
        eprintln!(
            "{cases} cases, {} matched, {} reviewed differences, {} unexpected differences, {} missing recordings ({})",
            count("matched"),
            count("reviewed"),
            count("different"),
            count("missing"),
            results.display()
        );
        assert!(
            ranked.is_empty(),
            "{} groups in {}. First 20 groups:\n{}",
            ranked.len(),
            groups.display(),
            report.lines().take(21).collect::<Vec<_>>().join("\n")
        );
    }
}
