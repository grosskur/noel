//! Editing Swift (design §15.1).
//!
//! No oracle covers these: neither the oracle Emacs nor the author's
//! has a mode for Swift. The mode is noel's own (`swift-ts-mode`),
//! using 4-space Xcode / Swift.org indentation (switch-aligned
//! `case`/`default`, unindented `#if` bodies), `c-ts-common` comment
//! and fill behavior, and `sourcekit-lsp` for eglot.

use std::time::Duration;

use noel_core::compile::patterns::{Parser as CompileParser, Severity};
use noel_core::testing::Harness;
use noel_lsp::{Value, json};

const FAKE_LSP: &str = env!("CARGO_BIN_EXE_noel-fake-lsp");

#[test]
fn swift_files_shebang_and_cookies_are_in_swift_mode() {
    for (name, content) in [
        ("Main.swift", "let x = 1\n"),
        ("Core.swiftinterface", "public struct S {}\n"),
        ("script", "#!/usr/bin/env swift\nprint(1)\n"),
        ("notes", "// -*- mode: swift -*-\nlet x = 1\n"),
        ("notes2", "// -*- mode: swift-ts -*-\nlet x = 1\n"),
    ] {
        let mut h = Harness::new().file(name, content);
        h.run();
        assert!(h.screen().contains("(Swift)"), "{name}: {}", h.screen());
        assert_eq!(h.ed.cur().mode.command(), "swift-ts-mode");
    }
}

#[test]
fn ret_and_electric_chars_indent_functions_switch_and_directives() {
    let mut h = Harness::new().file("a.swift", "");
    h.type_keys(
        "f u n c SPC f ( _ SPC x : SPC I n t ) SPC { RET \
         s w i t c h SPC x SPC { RET \
         c a s e SPC 0 : RET \
         p r i n t ( 0 ) RET \
         d e f a u l t : RET \
         p r i n t ( 1 ) RET \
         } RET \
         # i f SPC D E B U G RET \
         p r i n t ( x ) RET \
         # e n d i f RET \
         } RET",
    );
    assert_eq!(
        h.text(),
        "\
func f(_ x: Int) {
    switch x {
    case 0:
        print(0)
    default:
        print(1)
    }
    #if DEBUG
    print(x)
    #endif
}
"
    );
}

#[test]
fn indent_region_round_trips_swift_code() {
    let want = "\
@MainActor
public final class Store<T: Sendable>
    where T: Equatable
{
    var items: [T] = []

    func run(_ x: Int?) -> Int {
        guard
            let x = x
        else {
            return 0
        }
        switch x {
        case 0:
            return 1
        default:
            #if DEBUG
            return x
            #else
            return x + 1
            #endif
        }
    }
}
";
    let flat: String = want
        .lines()
        .map(|l| format!("{}\n", l.trim_start()))
        .collect();
    let mut h = Harness::new().file("a.swift", &flat);
    h.type_keys("C-x h C-M-\\");
    assert_eq!(h.text(), want);
}

#[test]
fn comments_and_default_indent_new_line() {
    // `C-x C-;` comments and uncomments lines with `// `.
    let mut h = Harness::new().file("a.swift", "func f() {\n    work()\n}\n");
    h.type_keys("C-n C-x C-;");
    assert_eq!(h.text(), "func f() {\n    // work()\n}\n");
    h.type_keys("C-p C-x C-;");
    assert_eq!(h.text(), "func f() {\n    work()\n}\n");

    // `'` is not a string delimiter in Swift, and `//` inside a multiline
    // string is not a comment.
    let mut h = Harness::new().file("a.swift", "let s = \"\"\"\n    a // b\n    \"\"\"\n");
    h.type_keys("C-n M-; x");
    assert_eq!(
        h.text(),
        "let s = \"\"\"\n    a // b                      // x\n    \"\"\"\n"
    );

    // `M-j` continues `/// `, `// `, `/** `, and ` * ` lines.
    let mut h = Harness::new().file("a.swift", "/// First line\n");
    h.type_keys("C-e M-j second");
    assert_eq!(h.text(), "/// First line\n/// second\n");

    let mut h = Harness::new().file("a.swift", "/** Doc start\n */\n");
    h.type_keys("C-e M-j more");
    assert_eq!(h.text(), "/** Doc start\n *  more\n */\n");
}

#[test]
fn fill_paragraph_fills_comments_and_reindents_defun() {
    // `M-q` fills a `///` doc comment to fill-column.
    let mut h = Harness::new().set("fill-column", "30").file(
        "a.swift",
        "/// This is a fairly long Swift doc comment line that should wrap cleanly.\nfunc f() {}\n",
    );
    h.type_keys("C-f M-q");
    assert_eq!(
        h.text(),
        "/// This is a fairly long\n/// Swift doc comment line\n/// that should wrap cleanly.\nfunc f() {}\n"
    );

    // `M-q` in code reindents the enclosing defun.
    let mut h = Harness::new().file("a.swift", "func f() {\nlet x = 1\n}\n");
    h.type_keys("C-n M-q");
    assert_eq!(h.text(), "func f() {\n    let x = 1\n}\n");
}

#[test]
fn paragraph_motion_splits_on_blank_comment_lines() {
    let src = "/// First paragraph.\n///\n/// Second paragraph.\nfunc f() {}\n";
    let mut h = Harness::new().file("a.swift", src);
    h.type_keys("M-}");
    assert_eq!(h.point(), src.find("///\n").unwrap());
}

#[test]
fn defuns_lists_generics_nested_comments_and_symbols() {
    let src = "\
/* outer /* inner ( */ ) */
@MainActor
actor Store<K, V> {
    init?() {
        let s = #\"raw ( \\#(1) )\"#
        _ = s
    }

    func get(_ key: K) -> V? {
        nil
    }
}
";
    let mut h = Harness::new().file("a.swift", src);
    // `@MainActor` is a single symbol.
    h.type_keys("C-s @ M a i n RET C-a C-M-f");
    assert_eq!(
        h.point(),
        src.find("@MainActor").unwrap() + "@MainActor".len()
    );
    // Generic `<K, V>` is one list.
    h.type_keys("C-s < RET C-b C-M-f");
    assert_eq!(h.point(), src.find("<K, V>").unwrap() + "<K, V>".len());
    // Defun navigation steps out from `func get` -> `init?` -> `actor Store`.
    h.type_keys("C-s n i l RET C-M-a");
    assert_eq!(h.point(), src.find("    func get").unwrap());
    h.type_keys("C-M-a");
    assert_eq!(h.point(), src.find("    init?").unwrap());
    h.type_keys("C-M-a");
    assert_eq!(h.point(), src.find("@MainActor").unwrap());
    // `M-e` inside `init?` moves across statements.
    h.type_keys("C-s l e t SPC s RET C-a M-e");
    assert_eq!(
        h.point(),
        src.find("#\"raw ( \\#(1) )\"#").unwrap() + "#\"raw ( \\#(1) )\"#".len()
    );
}

#[test]
fn imenu_navigates_to_types_and_functions() {
    let src = "\
actor Router {
    init?() {}
    func dispatch() {}
}

extension Router {
    func scan() {}
}
";
    let mut h = Harness::new().file("a.swift", src);
    h.type_keys("M-g i F u n c RET s c a n RET");
    assert_eq!(h.point(), src.find("func scan").unwrap());
    h.type_keys("M-g i A c t o r RET R o u t e r RET");
    assert_eq!(h.point(), src.find("actor Router").unwrap());
}

#[test]
fn eglot_opens_swift_document_with_swift_language_id() {
    let src = "func greet() -> String {\n    \"hi\"\n}\n";
    let h = Harness::new();
    let script = h.dir.path().join("script.json");
    std::fs::write(&script, json!({}).to_string()).unwrap();
    let program = format!("(\"{FAKE_LSP}\" \"{}\")", script.display());
    let mut h = h
        .set("eglot-server-program", &program)
        .file("Main.swift", src);
    h.type_keys("M-x eglot RET");
    noel_core::lsp::sync_all(&mut h.ed, Duration::from_secs(10));
    let sid = *h.ed.lsp.servers.keys().next().expect("a server");
    let docs = noel_core::lsp::request(&mut h.ed, sid, "noel/documents", Value::Null).unwrap();
    let uri = noel_lsp::path_to_uri(&h.dir.path().join("Main.swift"));
    assert_eq!(docs[&uri]["languageId"], "swift");
    assert_eq!(docs[&uri]["text"], src);
    h.type_keys("M-x eglot-shutdown RET");
}

#[test]
fn compilation_parser_recognizes_swiftc_diagnostics() {
    let mut parser = CompileParser::new();
    for (line, want_sev, want_line, want_col) in [
        (
            "Sources/App/Main.swift:12:5: error: cannot find 'foo' in scope",
            Severity::Error,
            12,
            Some(5),
        ),
        (
            "Sources/App/Main.swift:18:9: warning: immutable value 'x' was never used",
            Severity::Warning,
            18,
            Some(9),
        ),
        (
            "Sources/App/Main.swift:10:1: note: did you mean 'bar'?",
            Severity::Info,
            10,
            Some(1),
        ),
    ] {
        let parsed = parser.line(line);
        let msg = parsed
            .messages
            .first()
            .unwrap_or_else(|| panic!("no diagnostic parsed from {line:?}"));
        assert_eq!(msg.file.as_deref(), Some("Sources/App/Main.swift"));
        assert_eq!(msg.line, Some(want_line));
        assert_eq!(msg.column, want_col);
        assert_eq!(msg.severity, want_sev);
    }
}

#[test]
fn malformed_and_multibyte_swift_indents_safely() {
    for src in [
        "func f() {\n    let é = 1\n    g()\n}\n",
        "é\nlet a = 1\nswitch x {\ncase\n",
        "func f() {\n    let s = \"\"\"\n        é\n    \"\"\"\n}\n",
        "/* outer /* é\n    still comment\n",
    ] {
        let mut h = Harness::new().file("a.swift", src);
        h.type_keys("C-x h C-M-\\");
        assert_eq!(h.text().matches('é').count(), 1, "{src}");
    }
}
