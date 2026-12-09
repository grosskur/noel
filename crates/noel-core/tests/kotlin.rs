//! Editing Kotlin (design §15.1).
//!
//! No oracle covers the mode itself: GNU Emacs master has no built-in
//! Kotlin mode. The mode is noel's own (`kotlin-ts-mode`, the name
//! eglot's table uses), indented by the official Kotlin coding
//! conventions (4 spaces). Compilation error patterns (`gradle-kotlin`
//! and `gradle-kotlin-legacy`) are checked against the oracle Emacs in
//! `compile_oracle.rs`.

use noel_core::settings::{SettingId, Value};
use noel_core::testing::Harness;

#[test]
fn kt_kts_shebang_and_cookie_open_in_kotlin_mode() {
    for (name, content) in [
        ("Main.kt", "fun main() {}\n"),
        ("build.gradle.kts", "plugins {}\n"),
        ("run", "#!/usr/bin/env kotlin\nprintln(1)\n"),
        ("notes", "// -*- mode: kotlin -*-\nval x = 1\n"),
    ] {
        let mut h = Harness::new().file(name, content);
        h.run();
        assert!(h.screen().contains("(Kotlin)"), "{name}:\n{}", h.screen());
    }
}

#[test]
fn typing_indents_functions_when_chains_and_dsl_blocks() {
    let mut h = Harness::new().file("Main.kt", "");
    h.type_keys("f u n SPC m a i n ( ) SPC { RET p r i n t l n ( \" h i \" ) RET } RET");
    assert_eq!(h.text(), "fun main() {\n    println(\"hi\")\n}\n");

    let mut h = Harness::new().file("build.gradle.kts", "");
    h.type_keys(
        "d e p e n d e n c i e s SPC { RET i m p l e m e n t a t i o n ( RET \
         \" o r g . e x a m p l e : l i b : 1 . 0 \" RET ) RET } RET",
    );
    assert_eq!(
        h.text(),
        "dependencies {\n    implementation(\n        \"org.example:lib:1.0\"\n    )\n}\n"
    );

    let mut h = Harness::new().file("Main.kt", "fun f(x: Int) {\n}\n");
    h.type_keys(
        "C-e RET w h e n SPC ( x ) SPC { RET 0 SPC - > SPC { RET g ( ) RET } RET \
         e l s e SPC - > SPC h ( ) RET }",
    );
    assert_eq!(
        h.text(),
        "fun f(x: Int) {\n    when (x) {\n        0 -> {\n            g()\n        }\n        else -> h()\n    }\n}\n"
    );
}

#[test]
fn indent_region_indents_kotlin_by_coding_conventions() {
    let want = "\
@Suppress(\"unused\")
class Box(
    val xs: List<Int>,
) : Iterable<Int> {
    val size: Int
        get() = xs.size

    fun positive(): List<Int> =
        xs
            .filter {
                it > 0
            }
            .sorted()

    override fun iterator(): Iterator<Int> = xs.iterator()
}
";
    let flat: String = want
        .lines()
        .map(|l| {
            if l.is_empty() {
                "\n".to_string()
            } else {
                format!("{}\n", l.trim_start())
            }
        })
        .collect();
    let mut h = Harness::new().file("Box.kt", &flat);
    h.type_keys("C-x h C-M-\\");
    assert_eq!(h.text(), want);
}

#[test]
fn comments_kdoc_newline_and_filling() {
    // `C-x C-;` comments and uncomments lines with `// `.
    let mut h = Harness::new().file("Main.kt", "fun f() {\n    g()\n}\n");
    h.type_keys("C-n C-x C-;");
    assert_eq!(h.text(), "fun f() {\n    // g()\n}\n");
    h.type_keys("C-p C-x C-;");
    assert_eq!(h.text(), "fun f() {\n    g()\n}\n");

    // `M-j` continues `//` and KDoc `/** ... */` comments.
    let mut h = Harness::new().file("Main.kt", "/**\n * First line.\n */\nclass A\n");
    h.type_keys("C-n C-e M-j S e c o n d .");
    assert_eq!(h.text(), "/**\n * First line.\n * Second.\n */\nclass A\n");

    // `M-q` fills a KDoc comment paragraph to fill-column, and reindents a
    // defun in code.
    let mut h = Harness::new().file(
        "Main.kt",
        "/**\n * Alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi.\n */\nclass A {\nfun f() {\ng()\n}\n}\n",
    );
    h.type_keys("C-n C-f C-f C-f M-q");
    assert!(h.text().lines().nth(1).unwrap().len() <= 70, "{}", h.text());
    assert!(h.text().contains("\n * "), "{}", h.text());

    h.type_keys("M-> C-p C-p M-q");
    assert!(
        h.text()
            .ends_with("class A {\n    fun f() {\n        g()\n    }\n}\n"),
        "{}",
        h.text()
    );
}

#[test]
fn defuns_sexps_words_and_imenu() {
    let src = "class Box {\n    fun `keep sum`(name: String): String = \"hi $name\"\n}\n\nfun helper() = 1\n";
    let mut h = Harness::new().file("Box.kt", src);

    // Defun motion visits nested functions and outer classes.
    h.type_keys("C-n C-e C-M-a");
    assert_eq!(h.point(), src.find("    fun ").unwrap());
    h.type_keys("C-M-a");
    assert_eq!(h.point(), 0);

    // Word motion treats `$` in `$name` as punctuation, not part of `name`.
    h.type_keys("C-s $ RET M-f");
    assert_eq!(h.point(), src.find("$name").unwrap() + "$name".len());

    // `M-g i` navigates to Kotlin functions and classes.
    h.type_keys("M-< M-g i F u n c t i o n RET h e l p e r RET");
    assert_eq!(h.point(), src.find("fun helper").unwrap());
}

#[test]
fn gradle_kotlin_compile_error_navigation() {
    let mut h = Harness::new()
        .set("compilation-read-command", "nil")
        .set("compilation-ask-about-save", "nil")
        .file("Main.kt", "fun main() {\n    val x = foo()\n}\n");
    let main_path = h.ed.cur().file.as_ref().unwrap().path.clone();
    let cmd = format!(
        "printf 'e: file://{}:2:13 Unresolved reference\\n'",
        main_path.display()
    );
    h.ed.settings
        .user
        .insert(SettingId::CompileCommand, Value::Str(cmd));
    let h = h.keys("M-x compile RET").wait_for_processes().keys("M-g n");
    assert_eq!(h.ed.cur().name, "Main.kt");
    assert_eq!(h.point(), "fun main() {\n    val x = ".len());
}

#[test]
fn markdown_fences_highlight_kotlin() {
    let src = "```kotlin\nfun main() = println(1)\n```\n";
    let text = noel_text::Text::from_str(src);
    let mut state = noel_syntax::SyntaxState::new(noel_syntax::Lang::Markdown);
    state.update(&text, std::time::Duration::from_secs(5));
    let spans = noel_syntax::highlight(&state, &text, 0..text.len());
    let fun_start = src.find("fun").unwrap();
    let main_start = src.find("main").unwrap();
    assert!(
        spans
            .iter()
            .any(|s| s.range == (fun_start..fun_start + 3) && s.face == "font-lock-keyword-face"),
        "{spans:?}"
    );
    assert!(
        spans.iter().any(|s| {
            s.range == (main_start..main_start + 4) && s.face == "font-lock-function-name-face"
        }),
        "{spans:?}"
    );
}

#[test]
fn malformed_and_multibyte_kotlin_indents_safely() {
    for src in [
        "fun f() {\n    val s = \"é\"\n    g()\n}\n",
        "é\nclass A {\n    fun f(\n",
        "fun f() {\n    val s = \"\"\"\n        é\n    \"\"\"\n}\n",
    ] {
        let mut h = Harness::new().file("A.kt", src);
        h.type_keys("C-x h C-M-\\");
        assert_eq!(h.text().matches('é').count(), 1, "{src}");
    }
}
