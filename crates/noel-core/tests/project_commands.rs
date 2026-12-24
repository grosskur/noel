//! The project commands besides `C-x p f`. The batch oracle covers `C-x p
//! !`, `&`, `b` and `k` (`file-project-*`); these tests cover what it
//! can't: where `C-x p c`'s compilation runs, since compilation output
//! has an oracle of its own, and which modes `C-x p k` kills, since the
//! oracle's buffers all visit files and its `M-&` is still running when
//! `C-x p k` asks about it.

use noel_core::testing::Harness;

/// A harness visiting `src/a.txt` in a Git repository: a `.git` directory
/// is all project.el needs to find the root.
fn in_repo() -> Harness {
    let h = Harness::new().file("src/a.txt", "alpha\n");
    std::fs::create_dir_all(h.dir.path().join(".git")).unwrap();
    h
}

#[test]
fn compile_runs_in_the_root() {
    let h = in_repo().keys("C-x p c RET");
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
        "M-x diff-buffer-with-file RET RET C-h a ^kill-line$ RET C-h f kill-line RET C-x p k yes RET",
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
fn kill_buffers_kills_async_shell_output() {
    // `M-&`'s buffer is in shell-command-mode, a comint mode; `M-!`'s is
    // in fundamental mode, as in the author's Emacs.
    let mut h = in_repo()
        .keys("C-x p & printf SPC a RET C-x p ! printf SPC 'a\nb\n' RET")
        .wait_for_processes();
    h.type_keys("C-x p k yes RET");
    let names: Vec<String> =
        h.ed.buffer_list
            .iter()
            .map(|&b| h.ed.buf(b).name.clone())
            .collect();
    // *Messages* is the fourth.
    for gone in [
        "a.txt",
        "*Async Shell Command*",
        "*Shell Command Output*",
        "*Messages*",
    ] {
        assert!(!names.contains(&gone.to_string()), "{gone} in {names:?}");
    }
}

/// The echo area when the keys run out, with timed messages gone.
fn echo_at_end(mut h: Harness, keys: &str) -> (Option<String>, Harness) {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(None));
    let s = seen.clone();
    h.ed.on_input_closed = Some(Box::new(move |ed: &mut noel_core::editor::Editor| {
        *s.borrow_mut() = ed.echo.message.clone();
    }));
    h.type_keys(keys);
    let m = seen.borrow_mut().take();
    h.ed.on_input_closed = None;
    (m, h)
}

#[test]
fn switch_project_offers_its_menu() {
    // The batch oracle can't stop at a key prompt; Emacs's menu also has
    // the commands noel doesn't.
    let (menu, _) = echo_at_end(in_repo(), "C-x p f C-g C-x p p ~/ RET");
    assert_eq!(
        menu.as_deref(),
        Some("Choose: f Find file  g Find regexp  d Find directory  o Other")
    );
    // Another key asks again, saying so.
    let (menu, _) = echo_at_end(in_repo(), "C-x p f C-g C-x p p ~/ RET c");
    assert_eq!(
        menu.as_deref(),
        Some("Choose: f Find file  g Find regexp  d Find directory  o Other Unrecognized input: c")
    );
    // Directory completion needs a repository git can actually enumerate.
    let h = in_repo();
    let git = h.dir.path().join(".git");
    std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::create_dir(git.join("objects")).unwrap();
    std::fs::create_dir(git.join("refs")).unwrap();
    let (_, h) = echo_at_end(h, "C-x p f C-g C-x p p ~/ RET d src/ RET");
    assert_eq!(h.ed.cur().mode, noel_core::buffer::Mode::Dired);
    assert_eq!(h.ed.cur().default_directory, h.dir.path().join("src"));
    // C-g quits.
    let (_, h) = echo_at_end(in_repo(), "C-x p f C-g C-x p p ~/ RET C-g");
    assert_eq!(h.message().as_deref(), Some("Quit"));
    assert!(h.ed.mini.is_none());
    let (prompt, _) = echo_at_end(in_repo(), "C-x p o");
    assert_eq!(prompt.as_deref(), Some("[execute in ~/]:"));
}

#[test]
fn fileloop_continue_with_nothing_to_continue() {
    // Emacs has fileloop-continue only once fileloop.el is loaded, which
    // the batch oracle would need `M-x load-library` for; then it says so.
    let h = in_repo().keys("M-x fileloop-continue RET");
    assert_eq!(h.message().as_deref(), Some("No operation in progress"));
}

#[test]
fn xref_replacement_checks_live_dired_matches() {
    // Dired A reads stdin in batch Emacs. Check the unselected file as
    // well as the listing, especially when the old byte offset is now
    // inside a multibyte character or outside a restriction.
    let search = || {
        Harness::new()
            .file("docs/a.txt", "x red red\n")
            .keys("C-x C-j m A red RET")
    };
    let mut h = search();
    h.type_keys("n r blue RET .");
    assert_eq!(h.text(), "x red blue\n");

    let mut h = search();
    h.type_keys("n RET C-a 界 C-x o M-< r blue RET");
    assert!(h.message().unwrap().contains("Search results changed"));
    let b = h.ed.find_buffer("a.txt").unwrap();
    assert_eq!(h.ed.buf(b).contents(), "界x red red\n");

    let mut h = search();
    let b = h.ed.find_buffer("a.txt").unwrap();
    h.ed.buf_mut(b).text.narrow(5..9);
    h.type_keys("r blue RET");
    assert!(h.message().unwrap().contains("Search results changed"));
    assert_eq!(h.ed.buf(b).contents(), "x red red\n");
}
