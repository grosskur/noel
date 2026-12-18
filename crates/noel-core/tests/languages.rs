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
