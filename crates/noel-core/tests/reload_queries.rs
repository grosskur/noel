//! `M-x noel-reload-queries` with an override directory (design §15.2).
//!
//! No oracle covers this: the queries and their directory are noel's
//! own. The test is alone in its file, and so in its process, because
//! the directory is the process's: while it holds a query that doesn't
//! compile, any editor in the process that first uses that query is
//! told so in `*Warnings*`. Among noel-core's unit tests this one made
//! others fail now and then, whichever drew next.

use noel_core::testing::Harness;

#[test]
fn reload_queries_reports_problems() {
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
