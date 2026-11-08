//! `project-find-file` (`C-x p f`) in real Git repositories. The batch
//! oracle (tests/oracle/cases/file-project-*) covers it in repositories
//! made of a case's text files, which can only have untracked files: an
//! index is binary, and a submodule needs a second repository's metadata.
//! These tests cover tracked files and submodules, with the results
//! the oracle Emacs's `project-files` gives for the same repositories, and the
//! one deliberate difference: an empty answer names the directory, which
//! Emacs opens in Dired and noel can't visit (design §17.1).

use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;

use noel_core::completion::Table;
use noel_core::editor::Editor;
use noel_core::testing::Harness;

/// Types `keys` and returns what `f` finds when they run out, before an
/// open prompt unwinds.
fn at_end<T: 'static>(h: &mut Harness, keys: &str, f: impl Fn(&Editor) -> T + 'static) -> T {
    let got = Rc::new(RefCell::new(None));
    let g = got.clone();
    h.ed.on_input_closed = Some(Box::new(move |ed: &mut Editor| {
        *g.borrow_mut() = Some(f(ed));
    }));
    h.type_keys(keys);
    got.borrow_mut().take().expect("keys ran out")
}

/// The open prompt and its candidates.
fn prompt_and_candidates(ed: &Editor) -> (String, Vec<String>) {
    let m = ed.mini.as_ref().expect("a prompt");
    let cands = match m.completion.as_ref().map(|c| &c.table) {
        Some(Table::ProjectFiles(v)) => v.clone(),
        t => panic!("not project files: {t:?}"),
    };
    (m.prompt.clone(), cands)
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A harness visiting `repo/a.txt` in a fresh repository.
fn repo() -> Harness {
    let h = Harness::new();
    fs::create_dir_all(h.dir.path().join("repo")).unwrap();
    git(&h.dir.path().join("repo"), &["init", "-q"]);
    h.file("repo/a.txt", "a\n")
}

#[test]
fn untracked_then_tracked_then_submodules() {
    let mut h = repo()
        .file("repo/.gitignore", "*.log\n")
        .file("repo/z.txt", "z\n")
        .file("repo/m.txt", "m\n")
        .file("repo/b/c.txt", "c\n")
        .file("repo/t.log", "tracked though ignored\n")
        .file("repo/u.log", "ignored\n")
        .file("repo/sub/x.txt", "x\n")
        .file(
            "repo/.gitmodules",
            "[submodule \"sub\"]\n\tpath = sub\n\turl = ./sub\n",
        );
    let root = h.dir.path().join("repo");
    git(&root, &["add", "z.txt", "b/c.txt"]);
    git(&root, &["add", "-f", "t.log"]);
    git(&root.join("sub"), &["init", "-q"]);
    git(
        &root,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            "160000,0123456789012345678901234567890123456789,sub",
        ],
    );
    let (prompt, cands) = at_end(&mut h, "C-x p f", prompt_and_candidates);
    // The harness's directory is the home directory.
    assert_eq!(prompt, "Find file in ~/repo/: ");
    // The submodule's own entry gives way to its files.
    assert_eq!(
        cands,
        [
            ".gitignore",
            ".gitmodules",
            "a.txt",
            "m.txt",
            "b/c.txt",
            "t.log",
            "z.txt",
            "sub/x.txt"
        ]
    );
}

#[test]
fn a_submodule_is_part_of_its_parent() {
    let h = Harness::new();
    let root = h.dir.path().join("repo");
    fs::create_dir_all(root.join(".git/modules")).unwrap();
    git(&root, &["init", "-q"]);
    let modules = root.join(".git/modules/sub");
    let modules = modules.to_str().unwrap();
    git(&root, &["init", "-q", "--separate-git-dir", modules, "sub"]);
    let mut h = h.file("repo/sub/x.txt", "x\n").file("repo/a.txt", "a\n");
    let (prompt, cands) = at_end(&mut h, "C-x p f", prompt_and_candidates);
    assert_eq!(prompt, "Find file in ~/repo/: ");
    // Without `.gitmodules`, git lists the submodule as a directory, which
    // project.el leaves out, as it does a sparse index's directories.
    assert_eq!(cands, ["a.txt"]);
}

#[test]
fn an_empty_answer_names_the_directory() {
    let h = repo().file("repo/b.txt", "b\n").keys("C-x p f RET");
    assert_eq!(h.message().as_deref(), Some("~/repo/ is a directory"));
    assert_eq!(h.ed.cur().name, "a.txt");
}
