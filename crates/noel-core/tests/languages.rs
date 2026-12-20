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

// No built-in tree-sitter oracle modes in the pinned Emacs for XML, GraphQL,
// SCSS, Astro, Prisma, LaTeX, or Typst. Exercise detection, mode commands,
// commenting, defun motion, indentation, color cycling, and compile navigation.
#[test]
fn web_data_docs_modes_comments_and_definitions() {
    for (file, mode, cmd, src, needle, def_needle, comment_check) in [
        (
            "pom.xml",
            "XML",
            "xml-ts-mode",
            "<project>\n  <name>Hi</name>\n</project>\n",
            "Hi",
            "<name>",
            "<!-- x -->",
        ),
        (
            "schema.graphql",
            "GraphQL",
            "graphql-ts-mode",
            "type User {\n  id: ID!\n}\n",
            "ID",
            "type User",
            "# x",
        ),
        (
            "theme.scss",
            "SCSS",
            "scss-ts-mode",
            "@mixin pill {\n  color: red;\n}\n",
            "red",
            "@mixin",
            "// x",
        ),
        (
            "Card.astro",
            "Astro",
            "astro-ts-mode",
            "---\nconst title = \"Hi\";\n---\n<section>\n  <h1>{title}</h1>\n</section>\n",
            "{title}",
            "<h1>",
            "<!-- x -->",
        ),
        (
            "schema.prisma",
            "Prisma",
            "prisma-ts-mode",
            "model User {\n  id Int @id\n}\n",
            "@id",
            "model User",
            "// x",
        ),
        (
            "paper.tex",
            "LaTeX",
            "latex-ts-mode",
            "\\begin{document}\n\\begin{itemize}\n  \\item Hi\n\\end{itemize}\n\\end{document}\n",
            "Hi",
            "\\begin{itemize}",
            "% x",
        ),
        (
            "report.typ",
            "Typst",
            "typst-ts-mode",
            "#let greet(x) = {\n  [Hi #x]\n}\n",
            "Hi",
            "let greet",
            "// x",
        ),
    ] {
        let mut h = Harness::new().file(file, src);
        h.run();
        assert!(
            h.screen().contains(&format!("({mode})")),
            "{file}: {}",
            h.screen()
        );
        assert_eq!(h.ed.cur().mode.command(), cmd, "{file}");

        h.ed.set_point(src.find(needle).unwrap());
        h.type_keys("C-M-a");
        assert_eq!(
            h.point(),
            h.ed.cur().text.bol(src.find(def_needle).unwrap()),
            "{file} C-M-a"
        );

        h.type_keys("M-; x");
        assert!(h.text().contains(comment_check), "{file} M-;: {}", h.text());
    }
}

#[test]
fn web_data_docs_indent_regions_and_color_cycling() {
    for (file, src) in [
        (
            "pom.xml",
            "<root>\n  <child>\n    <leaf/>\n  </child>\n</root>\n",
        ),
        ("schema.graphql", "type User {\n  id: ID!\n}\n"),
        (
            "theme.scss",
            ".card {\n  &:hover {\n    color: red;\n  }\n}\n",
        ),
        (
            "Card.astro",
            "---\nconst x = {\n  a: 1,\n};\n---\n<section>\n  <h1>{x.a}</h1>\n</section>\n",
        ),
        ("schema.prisma", "model User {\n  id Int @id\n}\n"),
        (
            "paper.tex",
            "\\begin{document}\n\\begin{itemize}\n  \\item One\n\\end{itemize}\n\\end{document}\n",
        ),
        (
            "report.typ",
            "#let f(x) = {\n  if x {\n    1\n  } else {\n    2\n  }\n}\n",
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

    // `C-c C-f` (`css-cycle-color-format`) works in SCSS and Astro `<style>`.
    let mut h = Harness::new().file("theme.scss", ".a { color: red; }\n");
    h.ed.set_point(".a { color: ".len());
    h.type_keys("C-c C-f");
    assert_eq!(h.text(), ".a { color: #f00; }\n");
    h.type_keys("C-c C-f");
    assert_eq!(h.text(), ".a { color: rgb(255, 0, 0); }\n");

    let astro = "<p>Hi</p>\n<style lang=\"scss\">\n  .a { color: blue; }\n</style>\n";
    let mut h = Harness::new().file("Card.astro", astro);
    h.ed.set_point(astro.find("blue").unwrap());
    h.type_keys("C-c C-f");
    assert!(h.text().contains("color: #00f;"), "{}", h.text());

    // `M-j` (`default-indent-new-line`) continues `//` comments in SCSS, Prisma, and Typst.
    for (file, src, want) in [
        ("theme.scss", "// first second\n", "// first\n// second\n"),
        (
            "schema.prisma",
            "// first second\n",
            "// first\n// second\n",
        ),
        ("report.typ", "// first second\n", "// first\n// second\n"),
    ] {
        let mut h = Harness::new().file(file, src);
        h.ed.set_point(src.find(" second").unwrap());
        h.type_keys("M-j");
        assert_eq!(h.text(), want, "{file}");
    }
}

#[test]
fn compile_next_error_for_web_data_docs() {
    // Verify `next-error` jumps cleanly for Typst, Prisma, Dart Sass, and LaTeX.
    let mut h = Harness::new()
        .set("compilation-read-command", "nil")
        .set("compilation-ask-about-save", "nil")
        .file("report.typ", "= Title\n#foo\n")
        .file("schema.prisma", "model User {\n  bad Unknown\n}\n")
        .file("theme.scss", ".a {\n  color: $missing;\n}\n")
        .file("paper.tex", "\\documentclass{article}\n\\badcmd\n");
    let cmd = "printf 'error: unknown variable: foo\\n  ┌─ report.typ:2:2\\n  -->  schema.prisma:2\\n  theme.scss 2:10  root stylesheet\\n./paper.tex:2: Undefined control sequence.\\n'".to_string();
    h.ed.settings.user.insert(
        noel_core::settings::SettingId::CompileCommand,
        noel_core::settings::Value::Str(cmd),
    );
    h.type_keys("M-x compile RET");
    h = h.wait_for_processes();

    for (want_buf, want_line, want_col) in [
        ("report.typ", 1, 1),
        ("schema.prisma", 1, 2),
        ("theme.scss", 1, 9),
        ("paper.tex", 1, 0),
    ] {
        h.type_keys("M-g n");
        assert_eq!(h.ed.cur().name, want_buf);
        let pt = h.point();
        let line = h.ed.cur().text.line_of(pt);
        let col = pt - h.ed.cur().text.line_start(line);
        assert_eq!((line, col), (want_line, want_col), "{want_buf}");
    }
}
