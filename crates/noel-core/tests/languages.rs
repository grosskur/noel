//! Nix, Dart and Scala have no built-in modes in the oracle Emacs.
//! Exercise the commands in an editor with normal file detection.

use noel_core::testing::Harness;

#[test]
fn comments_and_definitions() {
    for (file, mode, src, definition, comment) in [
        (
            "flake.nix",
            "Nix",
            "{\n  say-hello = who: \"Hi ${who}\";\n}\n",
            "say-hello",
            "# ",
        ),
        (
            "home.dart",
            "Dart",
            "class Home {\n  String title() => 'Hi';\n}\n",
            "String",
            "// ",
        ),
        (
            "Hello.scala",
            "Scala",
            "object Hello {\n  def title = \"Hi\"\n}\n",
            "def",
            "// ",
        ),
    ] {
        let mut h = Harness::new().file(file, src);
        h.run();
        assert!(h.screen().contains(&format!("({mode})")), "{}", h.screen());
        assert_eq!(
            h.ed.cur().mode.command(),
            format!("{}-ts-mode", mode.to_lowercase())
        );
        h.ed.set_point(src.find("Hi").unwrap());
        h.type_keys("C-M-a");
        assert_eq!(
            h.point(),
            h.ed.cur().text.bol(src.find(definition).unwrap()),
            "{file}"
        );
        h.type_keys("M-; x");
        assert!(
            h.text().contains(&format!("{comment}x")),
            "{file}: {}",
            h.text()
        );
        h.ed.set_point(src.find('{').unwrap());
        h.type_keys("C-M-n");
        assert_eq!(h.point(), h.text().rfind('}').unwrap() + 1, "{file}");
    }
}

#[test]
fn indent_open_blocks_as_they_are_typed() {
    for (file, line) in [
        ("a.nix", "let"),
        ("a.nix", "{"),
        ("a.dart", "void main() {"),
        ("a.scala", "object App:"),
        ("a.scala", "object App {"),
        ("a.scala", "def greet ="),
        ("a.scala", "value match"),
    ] {
        let mut h = Harness::new().file(file, line);
        h.type_keys("M-> RET");
        assert_eq!(h.text(), format!("{line}\n  "), "{file}");
    }
}

#[test]
fn indent_regions_from_their_opening_delimiters() {
    for (file, src) in [
        (
            "a.nix",
            "let\n  x = 1;\nin\n{\n  values = [\n    x\n  ];\n}\n",
        ),
        (
            "a.dart",
            "class Home {\n  void show() {\n    print('Hi');\n  }\n}\n",
        ),
        (
            "a.scala",
            "object Home {\n  def show = {\n    println(\"Hi\")\n  }\n}\n",
        ),
    ] {
        let flat = src
            .lines()
            .map(str::trim_start)
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let mut h = Harness::new().file(file, &flat);
        h.type_keys("C-x h C-M-\\");
        assert_eq!(h.text(), src, "{file}");
    }
}

#[test]
fn comment_line_and_fill_comments() {
    for (file, src, expected_prefix) in [
        (
            "config.nix",
            "# one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen\n{}\n",
            "# ",
        ),
        (
            "app.dart",
            "/// one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen\nvoid main() {}\n",
            "/// ",
        ),
        (
            "App.scala",
            "/**\n * one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen\n */\nobject App {}\n",
            " * ",
        ),
    ] {
        let mut h = Harness::new().file(file, src).set("fill-column", "40");
        h.ed.set_point(src.find("one").unwrap());
        h.type_keys("M-q");
        let text = h.text();
        let comment_lines: Vec<&str> = text
            .lines()
            .filter(|l| l.starts_with(expected_prefix))
            .collect();
        assert!(
            comment_lines.len() >= 2,
            "{file} did not wrap comment with {expected_prefix:?}: {text:?}"
        );
    }

    // `M-j` (`default-indent-new-line`) continues comments in Dart and Scala.
    for (file, src, want) in [
        ("app.dart", "// first second\n", "// first\n// second\n"),
        ("App.scala", "// first second\n", "// first\n// second\n"),
    ] {
        let mut h = Harness::new().file(file, src);
        h.ed.set_point(src.find(" second").unwrap());
        h.type_keys("M-j");
        assert_eq!(h.text(), want, "{file}");
    }
}

#[test]
fn compile_next_error_for_nix_dart_and_scala() {
    // Emacs's built-in compilation-error-regexp-alist has no rules for Nix,
    // `dart analyze`, Scala 3 banners, or sbt prefixes; verify `next-error`
    // navigates each format directly to the file, line, and column.
    let mut h = Harness::new()
        .set("compilation-read-command", "nil")
        .set("compilation-ask-about-save", "nil")
        .file("flake.nix", "{\n  bad = 1;\n}\n")
        .file("main.dart", "void main() {\n  print(foo);\n}\n")
        .file("Main.scala", "object Main {\n  val x = nope\n}\n");
    let nix_path = h.dir.path().join("flake.nix");
    let cmd = format!(
        "printf 'error: syntax error\\n       at {}:2:3:\\n  error • Undefined • main.dart:2:9 • undefined_identifier\\n-- [E006] Not Found Error: Main.scala:2:11 --------\\n[error] Main.scala:2:11: not found\\n'",
        nix_path.display()
    );
    h.ed.settings.user.insert(
        noel_core::settings::SettingId::CompileCommand,
        noel_core::settings::Value::Str(cmd),
    );
    h.type_keys("M-x compile RET");
    h = h.wait_for_processes();

    for (want_buf, want_line, want_col) in [
        ("flake.nix", 1, 2),
        ("main.dart", 1, 8),
        ("Main.scala", 1, 10),
        ("Main.scala", 1, 10),
    ] {
        h.type_keys("M-g n");
        assert_eq!(h.ed.cur().name, want_buf);
        let pt = h.point();
        let line = h.ed.cur().text.line_of(pt);
        let col = pt - h.ed.cur().text.line_start(line);
        assert_eq!((line, col), (want_line, want_col), "{want_buf}");
    }
}
