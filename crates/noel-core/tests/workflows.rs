//! Intermediate editor state that a single final batch or terminal
//! recording cannot see. The workflow-* recordings check the end states.
use noel_core::minibuffer::HistKind;
use noel_core::testing::Harness;

#[path = "workflows/buffer_menu.rs"]
mod buffer_menu;
#[path = "workflows/compilation.rs"]
mod compilation;

#[test]
fn macro_undo_across_windows() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "macro_undo_across_windows");
    let mut h = Harness::new()
        .file("todo.txt", "wash dishes\n")
        .file("work.txt", "review patch\nwrite tests\npost results\n");
    let todo = h.ed.current;
    h.type_keys("C-x ( - SPC C-n C-a C-x )");
    assert_eq!(h.text(), "- wash dishes\n");
    assert!(h.ed.kmacro.recording.is_none());
    assert!(h.ed.kmacro.last.is_some());

    h.type_keys("C-x 4 f work.txt RET M-2 C-x e");
    let work = h.ed.current;
    assert_ne!(work, todo);
    assert_eq!(h.ed.tree.leaves().len(), 2);
    assert_eq!(h.text(), "- review patch\n- write tests\npost results\n");
    assert_eq!(h.ed.kmacro.depth, 0);
    assert!(h.ed.kmacro.executing.is_empty());
    h.type_keys("C-/");
    assert_eq!(h.text(), "- review patch\nwrite tests\npost results\n");
    assert!(h.ed.buf(work).is_modified());
    assert_eq!(h.ed.buf(todo).contents(), "- wash dishes\n");

    h.type_keys("C-x C-s C-x o C-/");
    assert_eq!(h.ed.current, todo);
    assert_eq!(h.text(), "wash dishes\n");
    assert_eq!(
        h.ed.buf(work).contents(),
        "- review patch\nwrite tests\npost results\n"
    );
    assert!(!h.ed.buf(work).is_modified());
    assert_eq!(
        std::fs::read_to_string(h.dir.path().join("work.txt")).unwrap(),
        "- review patch\nwrite tests\npost results\n"
    );
    assert_eq!(
        std::fs::read_to_string(h.dir.path().join("todo.txt")).unwrap(),
        "wash dishes\n"
    );
}

#[test]
fn recursive_prompt_lifetime() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "recursive_prompt_lifetime");
    let mut h = Harness::new()
        .set("enable-recursive-minibuffers", "t")
        .file("plan.txt", "Anne Alan Anne\n")
        .file("dates.txt", "Anne\n");
    h.type_keys("C-x 4 f dates.txt RET");
    let current = h.ed.current;
    let selected = h.ed.selected;
    let mb = h.ed.minibuffer;
    let mw = h.ed.mini_window;
    let counts = (h.ed.buffers.len(), h.ed.windows.len());
    // Cancel one nested command. In another, move point and undo
    // an edit made before entry. No input should escape to the file.
    h.type_keys("M-% An M-x forw C-g ne C-b x M-x forward-char RET C-/ RET Ann RET !");
    assert_eq!(h.text(), "Ann\n");
    assert!(h.ed.mini.is_none());
    assert_eq!(h.ed.current, current);
    assert_eq!(h.ed.selected, selected);
    assert_eq!(h.ed.minibuffer, mb);
    assert_eq!(h.ed.mini_window, mw);
    assert_eq!(counts, (h.ed.buffers.len(), h.ed.windows.len()));
    assert_eq!(h.ed.leaked_markers(mb), 0);
    assert_eq!(h.ed.histories.get(HistKind::Command), ["forward-char"]);
    h.type_keys("C-x o");
    assert_eq!(h.text(), "Anne Alan Anne\n");
    assert!(!h.ed.cur().is_modified());
}

#[test]
fn narrowed_save_preserves_restriction() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "narrowed_save_preserves_restriction");
    let mut h = Harness::new()
        .file("versions.txt", "old\nold old\nold\n")
        .file("history.txt", "old old\n");
    let versions = h.ed.current;
    h.type_keys("C-n C-SPC C-e C-x n n SPC M-< M-% old RET récent RET !");
    h.type_keys("C-x C-f history.txt RET");
    assert_eq!(h.text(), "old old\n");
    assert_eq!(h.ed.cur().text.point_min(), 0);
    assert!(h.ed.buf(versions).is_modified());
    h.type_keys("C-x b RET C-x C-s");
    assert_eq!(h.ed.current, versions);
    assert_eq!(h.ed.cur().text.point_min(), 4);
    assert_eq!(h.ed.cur().text.point_max(), "old\nrécent récent".len());
    assert!(!h.ed.cur().is_modified());
    assert_eq!(
        std::fs::read_to_string(h.dir.path().join("versions.txt")).unwrap(),
        "old\nrécent récent\nold\n"
    );
    h.type_keys("C-x n w");
    assert_eq!(h.ed.cur().text.point_min(), 0);
    assert_eq!(h.ed.cur().text.point_max(), h.ed.cur().len());
    assert_eq!(h.ed.leaked_markers(versions), 0);
}

// Batch Emacs cannot wait for the async compiler's sentinel or expose
// the compilation buffer's working directory in a final file snapshot.
#[test]
fn project_error_navigation() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "project_error_navigation");
    use noel_core::settings::{SettingId, Value};

    let mut h = Harness::new()
        .set("compilation-read-command", "nil")
        .file("src/a.c", "int a;\nint x;\n")
        .file("src/b.c", "int b;\n");
    std::fs::create_dir(h.dir.path().join(".git")).unwrap();
    let a = h.ed.current;
    h.ed.settings.user.insert(
        SettingId::CompileCommand,
        Value::Str("printf 'src/a.c:2:5: error: first\\nsrc/b.c:1:5: error: second\\n'".into()),
    );
    h = h.keys("C-x p c").wait_for_processes();
    let compilation = h.ed.find_buffer("*compilation*").unwrap();
    assert_eq!(h.ed.buf(compilation).default_directory, h.dir.path());
    assert_eq!(h.ed.buf(a).default_directory, h.dir.path().join("src"));
    h.type_keys("M-g n M-g n");
    assert_eq!(h.ed.cur().name, "b.c");
    assert_eq!(h.point(), 4);
    h.type_keys("M-g p");
    assert_eq!(h.ed.current, a);
    assert_eq!(h.point(), "int a;\nint ".len());
}

// The help page describes noel's own commands. Suspending Emacs itself
// stops the oracle, so check suspension and subsequent input headlessly.
#[test]
fn help_suspend_resume() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "help_suspend_resume");
    let mut h = Harness::new()
        .set("help-window-select", "t")
        .file("draft.txt", "draft\n");
    let current = h.ed.current;
    h.type_keys("C-e C-h ?");
    assert_eq!(h.ed.cur().name, "*Help*");
    assert!(h.text().contains("describe-bindings"));
    h.type_keys("q C-z ! C-x C-s");
    assert_eq!(h.frontend.state.borrow().suspends, 1);
    assert_eq!(h.ed.current, current);
    assert_eq!(
        std::fs::read_to_string(h.dir.path().join("draft.txt")).unwrap(),
        "draft!\n"
    );
}

// Noel's build string, tree-sitter node paths and character details
// are specific to its build, parsers and help formatter.
#[test]
fn version_message_and_insertion() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "version_message_and_insertion");
    let mut h = Harness::new()
        .file("v.txt", "version: \n")
        .keys("C-e M-x emacs-version RET");
    let version = h.message().unwrap();
    assert!(version.starts_with(concat!("noel ", env!("CARGO_PKG_VERSION"), " (")));
    assert_eq!(h.text(), "version: \n");
    h.type_keys("C-u M-x version RET");
    assert_eq!(h.text(), format!("version: {version}\n"));
    h.type_keys("C-/");
    assert_eq!(h.text(), "version: \n");
}

#[test]
fn inspect_syntax_and_describe_char() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "inspect_syntax_and_describe_char");
    let mut h = Harness::new()
        .set("help-window-select", "t")
        .file("main.go", "package main\n\nfunc main() {\n\tf(x)\n}\n")
        .keys("M-g g 4 RET C-f C-f C-f M-x noel-inspect-syntax RET");
    assert_eq!(
        h.message().as_deref(),
        Some(
            "source_file > function_declaration > body: block > statement_list > expression_statement > call_expression > arguments: argument_list > identifier [32, 33)"
        )
    );
    let source = h.ed.current;
    let point = h.point();
    h.type_keys("M-x describe-char RET");
    assert_eq!(h.ed.cur().name, "*Help*");
    assert!(
        h.text()
            .contains("character: x (displayed as x) (codepoint 120, #o170, #x78)")
    );
    assert!(h.text().contains("LATIN SMALL LETTER X"));
    h.type_keys("q");
    assert_eq!(h.ed.current, source);
    assert_eq!(h.point(), point);
}

// The key-case format cannot deliver a bracketed paste event.
#[test]
fn paste_undo_and_yank() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "paste_undo_and_yank");
    let mut h = Harness::new()
        .file("t.txt", "ab\n")
        .keys("C-f")
        .paste("é\n\t漢");
    assert_eq!(h.text(), "aé\n\t漢b\n");
    h.type_keys("C-/");
    assert_eq!(h.text(), "ab\n");
    h.type_keys("C-y");
    assert_eq!(h.text(), "aé\n\t漢b\n");
}

// The batch oracle records exit, but not its numeric status.
#[test]
fn exit_status_without_saving() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "exit_status_without_saving");
    let h = Harness::new()
        .file("draft.txt", "old\n")
        .keys("x C-u 7 M-x kill-emacs RET");
    assert_eq!(h.ed.exiting, Some(7));
    assert_eq!(
        std::fs::read_to_string(h.dir.path().join("draft.txt")).unwrap(),
        "old\n"
    );
}

// The version string identifies the noel build.
#[test]
fn depth_read_only_version() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "read_only_version");
    let mut h = Harness::new()
        .file("v.txt", "v\n")
        .keys("C-e C-x C-q M-x version RET");
    assert!(
        h.message()
            .unwrap()
            .starts_with(concat!("noel ", env!("CARGO_PKG_VERSION"), " ("))
    );
    h.type_keys("C-u M-x emacs-version RET");
    assert_eq!(
        h.message().as_deref(),
        Some("Buffer is read-only: #<buffer v.txt>")
    );
    assert_eq!(h.text(), "v\n");
    assert_eq!(h.point(), 1);
    assert!(!h.ed.cur().is_modified());
    h.type_keys("C-x C-q C-u M-x emacs-version RET");
    assert!(
        h.text()
            .starts_with(concat!("vnoel ", env!("CARGO_PKG_VERSION")))
    );
    h.type_keys("C-/");
    assert_eq!(h.text(), "v\n");
}

// Suspending the oracle would stop it in the middle of the case.
#[test]
fn depth_suspend_in_help() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "suspend_in_help");
    let mut h = Harness::new()
        .set("help-window-select", "t")
        .file("draft.txt", "draft\n")
        .keys("C-e C-h C-h C-n");
    assert_eq!(h.ed.cur().name, "*Help*");
    let point = h.point();
    assert!(point > 0);
    h.type_keys("C-z");
    assert_eq!(h.frontend.state.borrow().suspends, 1);
    assert_eq!(h.ed.cur().name, "*Help*");
    assert_eq!(h.point(), point);
    h.type_keys("q");
    assert_eq!(h.text(), "draft\n");
    assert_eq!(h.point(), 5);
}

// The key-case format cannot deliver a bracketed paste event.
#[test]
fn depth_paste_after_kill() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "paste_after_kill");
    let mut h = Harness::new()
        .file("t.txt", "old\n")
        .keys("C-k")
        .paste("é\nword");
    assert_eq!(h.text(), "é\nword\n");
    h.type_keys("M-y");
    assert_eq!(h.text(), "old\n");
    assert_eq!(h.point(), 3);
}

// The pinned Emacs also copies the adjacent cell after a wide name.
// Keep every row the same length and point at a character boundary.
#[test]
fn clone_wide_markdown_column() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "clone_wide_markdown_column");
    let before =
        "| ABC | B | C | D | E | F |\n|----|---|---|---|---|---|\n| 烏龍 | b | c | d | e | f |\n";
    let mut h = Harness::new()
        .file("notes.md", before)
        .keys("C-n C-n C-f C-f C-u M-x markdown-ts-table-insert-column-right RET");
    let text = h.text();
    assert_eq!(
        text,
        "| ABC | B | C | D | E | ABC | F |\n|----|---|---|---|---|----|---|\n| 烏龍 | b | c | d | e | 烏龍 | f |\n"
    );
    assert_eq!(text[..h.point()].chars().count(), 74);
    h.type_keys("C-/");
    assert_eq!(h.text(), before);
}
