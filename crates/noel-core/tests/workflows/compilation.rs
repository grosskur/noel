//! Batch Emacs cannot wait for the compiler's output or sentinel, and
//! its snapshots do not show point in the unselected source window.
use super::*;

fn build() -> Harness {
    use noel_core::settings::{SettingId, Value};

    let mut h = Harness::new()
        .set("compilation-read-command", "nil")
        .file("a.c", "int x;\nint y;\n")
        .file("b.c", "float z;\n")
        .file(
            "diagnostics.log",
            "a.c:1:5: error: unknown\na.c:2:5: error: unexpected\nb.c:1:7: error: undeclared\n",
        );
    h.ed.settings.user.insert(
        SettingId::CompileCommand,
        Value::Str("cat diagnostics.log".into()),
    );
    h.keys("M-x compile RET").wait_for_processes()
}

#[test]
fn compilation_visit_and_display() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "compilation_visit_and_display");
    let mut h = build().keys("C-x o M-< M-n");
    let log = h.ed.current;
    let window = h.ed.selected;
    assert_eq!(h.ed.cur().name, "*compilation*");
    assert!(h.text()[h.point()..].starts_with("a.c:1:5:"));
    h.type_keys("M-}");
    assert!(h.text()[h.point()..].starts_with("b.c:1:7:"));
    assert!(h.ed.find_buffer("b.c").is_none());
    h.type_keys("M-{");
    assert!(h.text()[h.point()..].starts_with("a.c:2:5:"));
    h.type_keys("M-p");
    assert!(h.text()[h.point()..].starts_with("a.c:1:5:"));

    h.type_keys("M-} C-o");
    assert_eq!(h.ed.selected, window);
    assert_eq!(h.ed.current, log);
    let b = h.ed.find_buffer("b.c").unwrap();
    assert_eq!(
        h.ed.window_point(h.ed.windows_showing(b)[0]),
        "float ".len()
    );
    assert_eq!(h.ed.buffer_list[0], b);
    assert_eq!(
        h.message().as_deref(),
        Some("Current locus from *compilation*")
    );
    h.type_keys("RET");
    assert_eq!(h.ed.current, b);
    assert_eq!(h.point(), "float ".len());
    assert_eq!(h.ed.win(window).buffer, log);

    h.type_keys("M-2 M-x first-error RET");
    assert_eq!(h.ed.cur().name, "a.c");
    assert_eq!(h.point(), "int x;\nint ".len());
    h.type_keys("M-0 M-x first-error RET");
    assert_eq!(h.message().as_deref(), Some("No error here"));
    h.type_keys("M-g n");
    assert_eq!(h.ed.cur().name, "a.c");
    assert_eq!(h.point(), "int ".len());
}

#[test]
fn compilation_recompile() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "compilation_recompile");
    let h = build().keys("M-g n C-x o");
    let log = h.ed.current;
    assert!(h.text().contains("a.c:1:5:"));
    let mut h = h
        .file("diagnostics.log", "b.c:1:7: error: changed\n")
        .keys("g")
        .wait_for_processes();
    assert_eq!(h.ed.current, log);
    assert!(!h.text().contains("a.c:"));
    assert!(h.text().contains("b.c:1:7: error: changed"));
    h.type_keys("M-g n");
    assert_eq!(h.ed.cur().name, "b.c");
    assert_eq!(h.point(), "float ".len());
}
