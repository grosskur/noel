//! The project commands besides `C-x p f`. The batch oracle covers `C-x p
//! !`, `&`, `b` and `k` (`file-project-*`); these tests cover what it
//! can't: where `C-x p c`'s compilation runs, since compilation output
//! has an oracle of its own, and which modes `C-x p k` kills, since the
//! oracle's buffers all visit files.

use gmacs_core::testing::Harness;

/// A harness visiting `src/a.txt` in a Git repository: a `.git` directory
/// is all project.el needs to find the root.
fn in_repo() -> Harness {
    let h = Harness::new().file("src/a.txt", "alpha\n");
    std::fs::create_dir_all(h.dir.path().join(".git")).unwrap();
    h
}

#[test]
fn compile_runs_in_the_root() {
    let h = in_repo().keys("C-x p c");
    let b = h.ed.find_buffer("*compilation*").expect("*compilation*");
    assert_eq!(h.ed.buf(b).default_directory, h.dir.path());
    // The visited buffer's directory is its own again.
    assert_eq!(h.ed.cur().default_directory, h.dir.path().join("src"));
}

#[test]
fn kill_buffers_kills_by_mode() {
    // *Diff* and *Apropos* are killed; *Help* isn't. *Messages* is too,
    // being in the project's directory here, and comes back with the
    // next message.
    let h = in_repo().keys(
        "M-x diff-buffer-with-file RET RET C-h a ^kill-line$ RET C-h f kill-line RET C-x p k y",
    );
    let names: Vec<String> =
        h.ed.buffer_list
            .iter()
            .map(|&b| h.ed.buf(b).name.clone())
            .collect();
    assert!(names.contains(&"*Help*".to_string()), "{names:?}");
    for gone in ["a.txt", "*Diff*", "*Apropos*", "*Messages*"] {
        assert!(!names.contains(&gone.to_string()), "{gone} in {names:?}");
    }
    let mut h = h;
    h.type_keys("M-x not-modified RET");
    let log = h.ed.buf(h.ed.messages).contents();
    assert!(log.contains("Modification-flag cleared"), "{log}");
}

#[test]
fn kill_buffers_asks_about_a_modified_buffer() {
    // As in an interactive Emacs; the batch oracle's Emacs doesn't ask.
    let mut h = in_repo();
    let prompt = std::rc::Rc::new(std::cell::RefCell::new(None));
    let p = prompt.clone();
    h.ed.on_input_closed = Some(Box::new(move |ed: &mut gmacs_core::editor::Editor| {
        *p.borrow_mut() = ed.mini.as_ref().map(|m| m.prompt.clone());
    }));
    h.type_keys("x C-x p k y");
    assert_eq!(
        prompt.borrow().as_deref(),
        Some("Buffer a.txt modified; kill anyway? (yes/no/save and then kill) ")
    );
}
