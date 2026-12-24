//! `M-x noel-reload-queries` with an override directory (design §15.2).
//!
//! No oracle covers this: the queries and their directory are noel's
//! own. Keep these tests in a separate process and serialize them
//! because the override directory is global. An invalid query causes
//! a warning in whichever editor happens to load it first.

use noel_core::testing::Harness;

static QUERY_DIR: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn reload_queries_reports_problems() {
    let _guard = QUERY_DIR.lock().unwrap();
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "reload_queries_reports_problems");
    let mut h = Harness::new();
    let dir = h.dir.path().join("queries");
    std::fs::create_dir_all(dir.join("diff")).unwrap();
    std::fs::write(dir.join("diff/highlights.scm"), "(no_such_node) @keyword\n").unwrap();
    noel_syntax::set_query_dir(Some(dir.clone()));
    h.type_keys("M-x n o e l - r e l o a d - q u e r i e s RET");
    assert_eq!(
        h.message().as_deref(),
        Some("Reloaded the highlight queries, with 1 problem")
    );
    assert!(h.ed.buffers.values().any(|b| b.name == "*Warnings*"));
    std::fs::write(dir.join("diff/highlights.scm"), "(comment) @comment\n").unwrap();
    h.type_keys("M-x n o e l - r e l o a d - q u e r i e s RET");
    assert_eq!(
        h.message().as_deref(),
        Some("Reloaded the highlight queries")
    );
    noel_syntax::set_query_dir(None);
    noel_syntax::reload_queries();
}

#[test]
fn depth_reload_plain_text() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "reload_plain_text");
    let _guard = QUERY_DIR.lock().unwrap();
    let mut h = Harness::new()
        .file("notes.txt", "abc\n")
        .keys("x C-x C-q M-x noel-reload-queries RET");
    assert_eq!(
        h.message().as_deref(),
        Some("Reloaded the highlight queries")
    );
    h.type_keys("M-x noel-inspect-syntax RET");
    assert_eq!(
        h.message().as_deref(),
        Some("This buffer has no syntax tree")
    );
    assert!(h.ed.cur().is_read_only());
    assert!(h.ed.cur().is_modified());
    assert_eq!(h.point(), 1);
    h.type_keys("C-x C-q C-/");
    assert_eq!(h.text(), "abc\n");
    let h = h
        .file("main.rs", "fn main() {}\n")
        .keys("C-x C-f main.rs RET C-f C-f C-f M-x noel-inspect-syntax RET");
    assert!(h.message().unwrap().contains("identifier"));
}
