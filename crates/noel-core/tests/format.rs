//! Formatting on save and `M-x format-buffer` (design §19, §24.8), with
//! fake formatters: shell scripts in the test's directory. The batch
//! oracle can't cover these: the author's Emacs formats with goimports,
//! dprint, pg_format, terraform and buildifier through packages that
//! `emacs -Q --batch` doesn't load, and the results depend on those
//! programs' versions. The messages follow go-mode's `gofmt`, read from
//! `~/.emacs.d/lisp/go-mode.el`.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use noel_core::format::FormatOnSave;
use noel_core::settings::{SettingId, Value};
use noel_core::testing::Harness;

/// A fake formatter called `name` that runs `script` with `sh`. The
/// program is a link to `/bin/sh` rather than the script itself, so no
/// test executes a file it has just written, which fails with ETXTBSY
/// when another test forks at the wrong moment.
fn fake(h: &Harness, name: &str, script: &str) -> Vec<String> {
    let bin = h.dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let prog = bin.join(name);
    std::os::unix::fs::symlink("/bin/sh", &prog).unwrap();
    let file = bin.join(format!("{name}.sh"));
    fs::write(&file, script).unwrap();
    vec![path_str(prog), path_str(file)]
}

fn path_str(p: PathBuf) -> String {
    p.to_string_lossy().into_owned()
}

/// Makes `argv` the Go formatter, as `[language.go.format-on-save]` does.
fn use_formatter(h: &mut Harness, argv: Vec<String>) {
    h.ed.settings
        .user_format_on_save
        .insert("go".into(), FormatOnSave::Command { argv, quiet: false });
}

/// A formatter of sorts: indents with tabs and puts one blank line
/// before `func`.
const REINDENT: &str = "sed -e 's/^    /\\t/' -e '/^$/d' -e 's/^func/\\nfunc/'\n";

const MAIN: &str = "package main\nfunc main() {\n    x := 1\n    y := 2\n}\n";

fn file_text(h: &Harness, name: &str) -> String {
    fs::read_to_string(h.dir.path().join(name)).unwrap()
}

fn messages(h: &Harness) -> String {
    h.ed.buf(h.ed.messages).contents()
}

fn char_at(h: &Harness, pos: usize) -> char {
    h.ed.cur().text.char_at(pos).unwrap()
}

#[test]
fn saving_formats_and_one_undo_reverts_it() {
    let mut h = Harness::new().file("main.go", MAIN);
    let f = fake(&h, "gofake", REINDENT);
    use_formatter(&mut h, f);
    // Edit the line with x, leaving point on the x.
    h.type_keys("C-n C-n M-m z");
    assert_eq!(char_at(&h, h.point()), 'x');
    let y = h.text().find('y').unwrap();
    h.ed.cur_mut().set_mark_pos(y);
    h.type_keys("C-x C-s");
    let formatted = "package main\n\nfunc main() {\n\tzx := 1\n\ty := 2\n}\n";
    assert_eq!(h.text(), formatted);
    assert_eq!(file_text(&h, "main.go"), formatted);
    // Point and the mark stay on their characters.
    assert_eq!(char_at(&h, h.point()), 'x');
    assert_eq!(char_at(&h, h.ed.mark().unwrap()), 'y');
    let path = h.dir.path().join("main.go");
    assert_eq!(h.message(), Some(format!("Wrote {}", path.display())));
    assert!(messages(&h).contains("Applied gofake\nWrote "));
    assert!(!h.ed.cur().is_modified());
    // One undo takes the formatting back, and only the formatting.
    h.type_keys("C-/");
    assert_eq!(
        h.text(),
        "package main\nfunc main() {\n    zx := 1\n    y := 2\n}\n"
    );
    assert!(h.ed.cur().is_modified());
}

#[test]
fn window_start_stays_on_its_line() {
    let mut body = String::from("package main\nfunc main() {\n");
    for i in 0..200 {
        body.push_str(&format!("    v{i} := {i}\n"));
    }
    body.push_str("}\n");
    let mut h = Harness::new().file("main.go", &body);
    let f = fake(&h, "gofake", REINDENT);
    use_formatter(&mut h, f);
    let w = h.ed.selected;
    let start = h.text().find("    v100 ").unwrap();
    h.ed.set_window_start(w, start);
    let pt = h.text().find("v105 :=").unwrap() + 2;
    h.ed.set_point(pt);
    h.type_keys("x DEL C-x C-s");
    assert!(
        h.text()
            .starts_with("package main\n\nfunc main() {\n\tv0 := 0\n")
    );
    let start = h.ed.window_start(w);
    assert!(h.text()[start..].starts_with("\tv100 := 100\n"));
    assert!(h.text()[h.point()..].starts_with("05 := 105\n"));
}

#[test]
fn huge_diffs_apply_and_undo() {
    let mut body = String::from("package main\nfunc main() {\n");
    for i in 0..20_000 {
        body.push_str(&format!("    v{i} := {i}\n"));
    }
    body.push_str("}\n");
    let mut h = Harness::new().file("main.go", &body);
    let f = fake(&h, "gofake", REINDENT);
    use_formatter(&mut h, f);
    let pt = h.text().find("v12345 ").unwrap();
    h.ed.set_point(pt);
    let start = Instant::now();
    h.type_keys("x DEL C-x C-s");
    assert!(start.elapsed() < Duration::from_secs(10));
    let want = format!(
        "package main\n\n{}",
        body["package main\n".len()..].replace("    v", "\tv")
    );
    assert_eq!(h.text(), want);
    assert!(h.text()[h.point()..].starts_with("v12345 := 12345\n"));
    h.type_keys("C-/");
    assert_eq!(h.text(), body);
}

#[test]
fn a_formatter_that_changes_nothing_says_so() {
    let mut h = Harness::new().file("main.go", MAIN);
    let f = fake(&h, "gofake", "cat\n");
    use_formatter(&mut h, f);
    h.type_keys("x DEL");
    let tick = h.ed.cur().text.tick();
    h.type_keys("C-x C-s");
    assert_eq!(h.ed.cur().text.tick(), tick);
    assert!(messages(&h).contains("Buffer is already formatted\nWrote "));
    // An unmodified buffer runs no formatter.
    let f = fake(&h, "noisy", "touch ran; cat\n");
    use_formatter(&mut h, f);
    h.type_keys("C-x C-s");
    assert_eq!(
        h.message().as_deref(),
        Some("(No changes need to be saved)")
    );
    assert!(!h.dir.path().join("ran").exists());
}

#[test]
fn a_failure_shows_the_errors_and_saves_unformatted() {
    let mut h = Harness::new().file("main.go", MAIN);
    let f = fake(
        &h,
        "gofake",
        "cat >/dev/null; echo '<standard input>:3:5: expected operand' >&2; exit 2\n",
    );
    let script = PathBuf::from(&f[1]);
    use_formatter(&mut h, f);
    h.type_keys("x C-x C-s");
    // Saved as it was.
    assert_eq!(file_text(&h, "main.go"), format!("x{MAIN}"));
    assert!(!h.ed.cur().is_modified());
    assert!(messages(&h).contains("Could not apply gofake\nWrote "));
    let eb = h.ed.find_buffer("*gofake Errors*").expect("error buffer");
    assert_eq!(
        h.ed.buf(eb).contents(),
        "gofake errors:\nmain.go:3:5: expected operand\n"
    );
    assert_eq!(h.ed.buf(eb).mode, noel_core::Mode::Compilation);
    assert_eq!(h.ed.buf(eb).default_directory, h.dir.path());
    // Shown, not selected.
    assert_eq!(h.ed.windows_showing(eb).len(), 1);
    assert_eq!(h.ed.buf(h.ed.current).name, "main.go");
    assert!(h.screen().contains("main.go:3:5: expected operand"));
    // next-error goes to it.
    h.type_keys("M-g n");
    let pt = h.point();
    let t = &h.ed.cur().text;
    assert_eq!((t.line_of(pt) + 1, pt - t.bol(pt)), (3, 4));
    assert_eq!(
        h.message().as_deref(),
        Some("Next locus from *gofake Errors*")
    );
    // Once the formatter succeeds, the errors and their window go away.
    fs::write(&script, "cat\n").unwrap();
    h.type_keys("y C-x C-s");
    assert!(h.ed.find_buffer("*gofake Errors*").is_none());
    assert!(h.ed.tree.is_single());
}

#[test]
fn the_errors_go_away_while_c_x_s_asks() {
    // The error buffer is killed while C-x s keeps the windows, with
    // markers in it.
    let mut h = Harness::new().file("main.go", MAIN);
    let f = fake(
        &h,
        "gofake",
        "cat >/dev/null; echo '<standard input>:3:5: expected operand' >&2; exit 2\n",
    );
    let script = PathBuf::from(&f[1]);
    use_formatter(&mut h, f);
    h.type_keys("x C-x C-s");
    fs::write(&script, "cat\n").unwrap();
    h.type_keys("y C-x s y");
    assert!(h.ed.find_buffer("*gofake Errors*").is_none());
    assert_eq!(file_text(&h, "main.go"), format!("xy{MAIN}"));
    let b = h.ed.current;
    h.ed.check_markers(b);
    for w in h.ed.tree.leaves() {
        assert!(
            h.ed.win(w)
                .prev_buffers
                .iter()
                .all(|p| h.ed.buffers.contains_key(p.buffer))
        );
    }
}

#[test]
fn a_failure_without_errors_gives_the_exit_code() {
    let mut h = Harness::new().file("main.go", MAIN);
    let f = fake(&h, "gofake", "cat >/dev/null; exit 3\n");
    use_formatter(&mut h, f);
    h.type_keys("x C-x C-s");
    let eb = h.ed.find_buffer("*gofake Errors*").unwrap();
    assert_eq!(
        h.ed.buf(eb).contents(),
        "gofake errors:\ngofake exited abnormally with code 3\n"
    );
    // Printing nothing for real text is a failure too: taking that
    // output would empty the buffer.
    let f = fake(&h, "quiet", "cat >/dev/null\n");
    use_formatter(&mut h, f);
    h.type_keys("x C-x C-s");
    assert_eq!(h.text(), format!("xx{MAIN}"));
    let eb = h.ed.find_buffer("*quiet Errors*").unwrap();
    assert_eq!(
        h.ed.buf(eb).contents(),
        "quiet errors:\nquiet printed nothing\n"
    );
}

#[test]
fn a_change_on_disk_during_formatting_needs_confirmation() {
    let mut h = Harness::new().file("main.go", MAIN);
    let f = fake(&h, "gofake", "echo outside >main.go; cat\n");
    use_formatter(&mut h, f);
    h.type_keys("x C-x C-s no RET");
    assert_eq!(file_text(&h, "main.go"), "outside\n");
    assert_eq!(h.text(), format!("x{MAIN}"));
    assert!(h.ed.cur().is_modified());
}

#[test]
fn the_timeout_cancels_the_formatter_and_the_save() {
    let mut h = Harness::new().file("main.go", MAIN);
    let f = fake(&h, "gofake", "sleep 30\n");
    use_formatter(&mut h, f);
    h.ed.settings
        .user
        .insert(SettingId::FormatTimeout, Value::Int(1));
    let start = Instant::now();
    h.type_keys("x C-x C-s");
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(
        h.message().as_deref(),
        Some("gofake timed out after 1 second")
    );
    assert_eq!(file_text(&h, "main.go"), MAIN);
    assert!(h.ed.cur().is_modified());
    assert_eq!(h.text(), format!("x{MAIN}"));
}

#[test]
fn quitting_cancels_the_formatter_and_the_save() {
    let mut h = Harness::new().file("main.go", MAIN);
    let f = fake(&h, "gofake", "sleep 30\n");
    use_formatter(&mut h, f);
    h.type_keys("x");
    // C-g, as typed while the formatter runs.
    h.frontend.state.borrow_mut().quit = true;
    let start = Instant::now();
    h.type_keys("C-x C-s");
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(h.message().as_deref(), Some("Quit"));
    assert_eq!(file_text(&h, "main.go"), MAIN);
    assert!(h.ed.cur().is_modified());
}

#[test]
fn a_missing_formatter_doesnt_stop_the_save() {
    let mut h = Harness::new().file("main.go", MAIN);
    use_formatter(&mut h, vec!["noel-no-such-formatter".into()]);
    h.type_keys("x C-x C-s");
    assert_eq!(file_text(&h, "main.go"), format!("x{MAIN}"));
    assert!(!h.ed.cur().is_modified());
    let why = "Searching for program: No such file or directory, noel-no-such-formatter";
    // Said after "Wrote", which would otherwise hide it.
    assert_eq!(h.message().as_deref(), Some(why));
    assert!(messages(&h).contains(&format!(
        "Wrote {}\n{why}\n",
        h.dir.path().join("main.go").display()
    )));
    // format-buffer, which saves nothing, reports it as an error.
    h.type_keys("x M-x format-buffer RET");
    assert_eq!(h.message().as_deref(), Some(why));
}

#[test]
fn format_buffer_formats_without_saving() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "format_buffer_formats_without_saving");
    let mut h = Harness::new().file("main.go", MAIN);
    let f = fake(&h, "gofake", REINDENT);
    use_formatter(&mut h, f);
    h.type_keys("M-x format-buffer RET");
    assert_eq!(
        h.text(),
        "package main\n\nfunc main() {\n\tx := 1\n\ty := 2\n}\n"
    );
    assert!(h.ed.cur().is_modified());
    assert_eq!(file_text(&h, "main.go"), MAIN);
    assert_eq!(h.message().as_deref(), Some("Applied gofake"));
    h.type_keys("M-x format-buffer RET");
    assert_eq!(h.message().as_deref(), Some("Buffer is already formatted"));
    h.type_keys("C-/");
    assert_eq!(h.text(), MAIN);
    // A language without a formatter.
    let mut h = Harness::new().file("main.rs", "fn main() {}\n");
    h.type_keys("M-x format-buffer RET");
    assert_eq!(
        h.message().as_deref(),
        Some("No formatter for Rust buffers")
    );
}

#[test]
fn the_formatter_runs_in_the_files_directory_with_its_name() {
    let mut h = Harness::new().file("pkg/main.go", MAIN);
    let mut f = fake(
        &h,
        "gofake",
        "printf '%s\\n' \"$1\" \"$PWD\" > \"$(dirname \"$0\")/seen\"; cat\n",
    );
    f.push("--stdin={file}".into());
    use_formatter(&mut h, f);
    h.type_keys("x C-x C-s");
    let dir = h.dir.path().join("pkg");
    assert_eq!(
        fs::read_to_string(h.dir.path().join("bin/seen")).unwrap(),
        format!(
            "--stdin={}\n{}\n",
            dir.join("main.go").display(),
            dir.display()
        )
    );
}

#[test]
fn config_sets_and_turns_off_formatters() {
    let mut h = Harness::new().file("main.go", MAIN);
    let f = fake(&h, "gofake", REINDENT);
    let toml = format!(
        "[language.go.format-on-save]\ncommand = [{:?}, {:?}]\n\n[language.sql]\nformat-on-save = false\n",
        f[0], f[1]
    );
    let w = noel_core::config::apply_config(&mut h.ed, &toml, std::path::Path::new("config.toml"));
    assert!(w.is_empty(), "{w:?}");
    h.type_keys("x DEL C-x C-s");
    assert!(h.text().starts_with("package main\n\n"));
    // Turned off, SQL's pg_format doesn't run.
    let sql = h.dir.path().join("q.sql");
    fs::write(&sql, "select 1;\n").unwrap();
    h.ed.visit_startup_file(&sql, None).unwrap();
    h.type_keys("x C-x C-s");
    assert_eq!(fs::read_to_string(&sql).unwrap(), "xselect 1;\n");
    assert!(!messages(&h).contains("pg_format"));
}

#[test]
fn the_built_in_goimports_is_skipped_quietly_when_missing() {
    // The author's go-ts-mode-hook runs goimports only if it's installed,
    // and says nothing then. Where it's installed, there's nothing to see.
    if std::process::Command::new("goimports")
        .arg("-h")
        .output()
        .is_ok()
    {
        return;
    }
    let mut h = Harness::new().file("main.go", MAIN);
    h.type_keys("x C-x C-s");
    assert_eq!(file_text(&h, "main.go"), format!("x{MAIN}"));
    assert_eq!(
        h.message(),
        Some(format!("Wrote {}", h.dir.path().join("main.go").display()))
    );
}

#[test]
fn template_formatters_receive_the_whole_file() {
    for lang in ["erb", "vue", "svelte", "heex"] {
        let name = format!("test.{lang}");
        let mut h = Harness::new().file(&name, "<p>old</p>\n");
        let argv = fake(&h, "pretty", "sed s/old/new/\n");
        h.ed.settings
            .user_format_on_save
            .insert(lang.into(), FormatOnSave::Command { argv, quiet: false });
        h.type_keys("M-> SPC C-x C-s");
        assert!(file_text(&h, &name).contains("<p>new</p>"), "{lang}");
    }
}

#[test]
#[ignore = "needs herb-format, prettier and NOEL_PRETTIER_SVELTE_PLUGIN"]
fn smoke_template_formatters() {
    let plugin = std::env::var("NOEL_PRETTIER_SVELTE_PLUGIN").unwrap();
    for (lang, src, command, expected) in [
        (
            "erb",
            "<div>\n<p><%= user %></p>\n</div>\n",
            vec!["herb-format", "--force", "--quiet", "-"],
            "  <p><%= user %></p>",
        ),
        (
            "vue",
            "<template><div>{{user}}</div></template>\n",
            vec!["prettier", "--stdin-filepath", "{file}"],
            "{{ user }}",
        ),
        (
            "svelte",
            "<script>let user=1</script><p>{user}</p>\n",
            vec![
                "prettier",
                "--plugin",
                &plugin,
                "--stdin-filepath",
                "{file}",
            ],
            "let user = 1;",
        ),
    ] {
        let name = format!("test.{lang}");
        let mut h = Harness::new().file(&name, src);
        let argv = command.into_iter().map(String::from).collect();
        h.ed.settings
            .user_format_on_save
            .insert(lang.into(), FormatOnSave::Command { argv, quiet: false });
        h.type_keys("M-x format-buffer RET");
        let formatted = h.text();
        assert!(
            formatted.contains(expected),
            "{lang}: {formatted:?} {:?}",
            h.message()
        );
        assert_eq!(file_text(&h, &name), src);
        h.type_keys("C-/");
        assert_eq!(h.text(), src);
        h.type_keys("M-< SPC C-x C-s");
        assert_eq!(file_text(&h, &name), formatted);
    }
}

#[test]
fn nix_dart_and_scala_format_on_save_and_undo() {
    for (lang, file, src, formatted) in [
        ("nix", "flake.nix", "{\nfoo = 1;\n}\n", "{\n  foo = 1;\n}\n"),
        (
            "dart",
            "main.dart",
            "void main() {\nprint('hi');\n}\n",
            "void main() {\n  print('hi');\n}\n",
        ),
        (
            "scala",
            "Main.scala",
            "object Main {\nval x = 1\n}\n",
            "object Main {\n  val x = 1\n}\n",
        ),
    ] {
        let mut h = Harness::new().file(file, src);
        let body = format!("printf '%s' '{}'\n", formatted.replace('\'', "'\\''"));
        let argv = fake(&h, &format!("fmt-{lang}"), &body);
        h.ed.settings
            .user_format_on_save
            .insert(lang.into(), FormatOnSave::Command { argv, quiet: false });
        h.type_keys("M-x format-buffer RET");
        assert_eq!(h.text(), formatted, "{lang} format-buffer");
        // Single undo reverts formatting cleanly.
        h.type_keys("C-/");
        assert_eq!(h.text(), src, "{lang} undo");
        // Saving runs format-on-save and writes formatted contents to disk.
        h.type_keys("M-> SPC C-x C-s");
        assert_eq!(file_text(&h, file), formatted, "{lang} save");
    }
}

#[test]
#[ignore = "needs nixfmt, dart, and/or scalafmt on PATH"]
fn smoke_nix_dart_scala_formatters() {
    for (lang, file, src, command, expected) in [
        (
            "nix",
            "flake.nix",
            "{a=1;b=2;}\n",
            vec!["nixfmt"],
            "  a = 1;",
        ),
        (
            "dart",
            "main.dart",
            "void main(){print('hi');}\n",
            vec!["dart", "format"],
            "  print('hi');",
        ),
        (
            "scala",
            "Main.scala",
            "object Main{val x=1}\n",
            vec!["scalafmt", "--stdin", "--stdout"],
            "object Main {",
        ),
    ] {
        if noel_core::lsp::programs::executable_find(command[0]).is_none() {
            eprintln!("{} unavailable, skipping {lang}", command[0]);
            continue;
        }
        let mut h = Harness::new().file(file, src);
        let argv = command.into_iter().map(String::from).collect();
        h.ed.settings
            .user_format_on_save
            .insert(lang.into(), FormatOnSave::Command { argv, quiet: false });
        h.type_keys("M-x format-buffer RET");
        let formatted = h.text();
        assert!(
            formatted.contains(expected),
            "{lang}: {formatted:?} {:?}",
            h.message()
        );
        assert_eq!(file_text(&h, file), src);
        h.type_keys("C-/");
        assert_eq!(h.text(), src);
        h.type_keys("M-< SPC C-x C-s");
        assert_eq!(file_text(&h, file), formatted);
    }
}

#[test]
fn web_data_docs_format_on_save_and_undo() {
    for (lang, file, src, formatted) in [
        (
            "xml",
            "pom.xml",
            "<root>\n<child/>\n</root>\n",
            "<root>\n  <child/>\n</root>\n",
        ),
        (
            "graphql",
            "schema.graphql",
            "type User {\nid: ID!\n}\n",
            "type User {\n  id: ID!\n}\n",
        ),
        (
            "scss",
            "theme.scss",
            ".a {\ncolor: red;\n}\n",
            ".a {\n  color: red;\n}\n",
        ),
        (
            "astro",
            "Card.astro",
            "---\nconst x = 1;\n---\n<section>\n<h1>{x}</h1>\n</section>\n",
            "---\nconst x = 1;\n---\n<section>\n  <h1>{x}</h1>\n</section>\n",
        ),
        (
            "prisma",
            "schema.prisma",
            "model User {\nid Int @id\n}\n",
            "model User {\n  id Int @id\n}\n",
        ),
        (
            "latex",
            "paper.tex",
            "\\begin{itemize}\n\\item One\n\\end{itemize}\n",
            "\\begin{itemize}\n  \\item One\n\\end{itemize}\n",
        ),
        (
            "typst",
            "report.typ",
            "#let f(x) = {\nx + 1\n}\n",
            "#let f(x) = {\n  x + 1\n}\n",
        ),
    ] {
        let mut h = Harness::new().file(file, src);
        let body = format!("printf '%s' '{}'\n", formatted.replace('\'', "'\\''"));
        let argv = fake(&h, &format!("fmt-{lang}"), &body);
        h.ed.settings
            .user_format_on_save
            .insert(lang.into(), FormatOnSave::Command { argv, quiet: false });
        h.type_keys("M-x format-buffer RET");
        assert_eq!(h.text(), formatted, "{lang} format-buffer");
        h.type_keys("C-/");
        assert_eq!(h.text(), src, "{lang} undo");
        h.type_keys("M-> SPC C-x C-s");
        assert_eq!(file_text(&h, file), formatted, "{lang} save");
    }
}

#[test]
fn functional_beam_format_on_save_and_undo() {
    for (lang, file, src, formatted) in [
        (
            "haskell",
            "Main.hs",
            "main = do\nputStrLn \"hi\"\n",
            "main = do\n  putStrLn \"hi\"\n",
        ),
        (
            "ocaml",
            "parser.ml",
            "let f x =\nx + 1\n",
            "let f x =\n  x + 1\n",
        ),
        (
            "ocaml-interface",
            "parser.mli",
            "val f :\nint -> int\n",
            "val f :\n  int -> int\n",
        ),
        (
            "clojure",
            "core.clj",
            "(defn f [x]\n(inc x))\n",
            "(defn f [x]\n  (inc x))\n",
        ),
        (
            "erlang",
            "server.erl",
            "f(X) ->\nX + 1.\n",
            "f(X) ->\n    X + 1.\n",
        ),
        (
            "gleam",
            "main.gleam",
            "pub fn f(x) {\nx + 1\n}\n",
            "pub fn f(x) {\n  x + 1\n}\n",
        ),
    ] {
        let mut h = Harness::new().file(file, src);
        let body = format!("printf '%s' '{}'\n", formatted.replace('\'', "'\\''"));
        let argv = fake(&h, &format!("fmt-{lang}"), &body);
        h.ed.settings
            .user_format_on_save
            .insert(lang.into(), FormatOnSave::Command { argv, quiet: false });
        h.type_keys("M-x format-buffer RET");
        assert_eq!(h.text(), formatted, "{lang} format-buffer");
        h.type_keys("C-/");
        assert_eq!(h.text(), src, "{lang} undo");
        h.type_keys("M-> SPC C-x C-s");
        assert_eq!(file_text(&h, file), formatted, "{lang} save");
    }
}

#[test]
fn shell_systems_config_format_on_save_and_undo() {
    for (lang, file, src, formatted) in [
        (
            "fish",
            "config.fish",
            "function f\necho hi\nend\n",
            "function f\n    echo hi\nend\n",
        ),
        (
            "nu",
            "env.nu",
            "def f [] {\nprint hi\n}\n",
            "def f [] {\n    print hi\n}\n",
        ),
        (
            "odin",
            "main.odin",
            "package main\nmain :: proc() {\nx := 1\n}\n",
            "package main\nmain :: proc() {\n\tx := 1\n}\n",
        ),
        (
            "glsl",
            "shader.frag",
            "void main() {\nvec4 c = vec4(1.0);\n}\n",
            "void main() {\n    vec4 c = vec4(1.0);\n}\n",
        ),
        (
            "wgsl",
            "shader.wgsl",
            "fn main() {\nlet x = 1;\n}\n",
            "fn main() {\n    let x = 1;\n}\n",
        ),
        (
            "cue",
            "schema.cue",
            "#S: {\nport: 80\n}\n",
            "#S: {\n\tport: 80\n}\n",
        ),
        (
            "rego",
            "policy.rego",
            "package p\nallow if {\ninput.ok\n}\n",
            "package p\nallow if {\n\tinput.ok\n}\n",
        ),
    ] {
        let mut h = Harness::new().file(file, src);
        let body = format!("printf '%s' '{}'\n", formatted.replace('\'', "'\\''"));
        let argv = fake(&h, &format!("fmt-{lang}"), &body);
        h.ed.settings
            .user_format_on_save
            .insert(lang.into(), FormatOnSave::Command { argv, quiet: false });
        h.type_keys("M-x format-buffer RET");
        assert_eq!(h.text(), formatted, "{lang} format-buffer");
        h.type_keys("C-/");
        assert_eq!(h.text(), src, "{lang} undo");
        h.type_keys("M-> SPC C-x C-s");
        assert_eq!(file_text(&h, file), formatted, "{lang} save");
    }
}

// The batch oracle has no user formatter. Save hooks operate on the
// whole file, and restore narrowed bounds even when a hook fails.
#[test]
fn narrowed_save_tracks_the_restriction_through_formatter_edits() {
    let mut h = Harness::new().file("main.go", MAIN.trim_end());
    let f = fake(&h, "gofake", REINDENT);
    use_formatter(&mut h, f);
    h.type_keys("C-n C-n M-m C-SPC C-e C-x n n SPC ! C-x C-s");
    let full = "package main\n\nfunc main() {\n\tx := 1!\n\ty := 2\n}\n";
    assert_eq!(file_text(&h, "main.go"), full);
    let t = &h.ed.cur().text;
    assert_eq!(t.slice_string(t.point_min()..t.point_max()), "x := 1!");
}

#[test]
fn narrowed_save_restores_the_restriction_on_formatter_failure() {
    let mut h = Harness::new().file("main.go", MAIN.trim_end());
    let f = fake(&h, "gofake", "cat >/dev/null; exit 3\n");
    use_formatter(&mut h, f);
    let b = h.ed.current;
    h.type_keys("C-n C-n M-m C-SPC C-e C-x n n SPC ! C-x C-s");
    assert_eq!(file_text(&h, "main.go"), MAIN.replace("1", "1!"));
    let t = &h.ed.buf(b).text;
    assert_eq!(t.slice_string(t.point_min()..t.point_max()), "x := 1!");
    assert!(h.ed.find_buffer("*gofake Errors*").is_some());
}

#[test]
fn depth_read_only_format() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "read_only_format");
    let mut h = Harness::new().file("main.go", MAIN);
    let f = fake(&h, "gofake", REINDENT);
    use_formatter(&mut h, f);
    h.type_keys("C-x C-q M-x format-buffer RET");
    assert_eq!(
        h.message().as_deref(),
        Some("Buffer is read-only: #<buffer main.go>")
    );
    assert_eq!(h.text(), MAIN);
    assert_eq!(file_text(&h, "main.go"), MAIN);
    assert!(!h.ed.cur().is_modified());
    h.type_keys("C-x C-q M-x format-buffer RET");
    assert_eq!(h.message().as_deref(), Some("Applied gofake"));
    assert!(h.ed.cur().is_modified());
    h.type_keys("C-/");
    assert_eq!(h.text(), MAIN);
    assert!(!h.ed.cur().is_modified());
}
