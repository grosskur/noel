//! Project config and its trust question (design §20). Emacs has no
//! `.noel.toml`, so the batch oracle can't run these; the closest Emacs
//! behavior, `.dir-locals.el` and its safe-local-variable question,
//! works differently (it asks when visiting, about each value).

use std::fs;
use std::path::PathBuf;

use noel_core::format::FormatOnSave;
use noel_core::settings::{SettingId, Source, s};
use noel_core::testing::Harness;
use noel_core::{Event, project};

/// A harness whose directory has a `.noel.toml` holding `toml`, visiting
/// `file` (relative to the directory) with `contents`.
fn with_project(toml: &str, file: &str, contents: &str) -> Harness {
    let h = Harness::new();
    fs::write(h.dir.path().join(".noel.toml"), toml).unwrap();
    h.file(file, contents)
}

fn project_file(h: &Harness) -> PathBuf {
    h.dir.path().join(".noel.toml")
}

/// Visits `name` in the harness's directory, creating it.
fn visit(h: &mut Harness, name: &str, contents: &str) {
    let p = h.dir.path().join(name);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, contents).unwrap();
    h.ed.visit_startup_file(&p, None).unwrap();
}

/// Queues keys that a question asked outside the command loop reads.
fn queue_keys(h: &Harness, keys: &str) {
    let mut st = h.frontend.state.borrow_mut();
    for k in noel_core::parse_keys(keys).unwrap() {
        st.queue.push_back(Event::Key(k));
    }
}

fn compile_command(h: &mut Harness) -> Result<String, noel_core::CmdError> {
    let b = h.ed.current;
    project::compile_command(&mut h.ed, b)
}

fn messages(h: &Harness) -> String {
    h.ed.buf(h.ed.messages).contents()
}

const CC: &str = "[settings]\ncompile-command = \"go build ./...\"\n";

#[test]
fn settings_come_from_the_nearest_file_above() {
    let mut h = with_project(
        "[settings]\nfill-column = 60\n\n[language.go]\ntab-width = 2\n",
        "a/b/main.go",
        "package main\n",
    );
    assert_eq!(h.ed.get::<s::FillColumn>(), 60);
    assert_eq!(h.ed.get::<s::TabWidth>(), 2);
    let (_, source) =
        h.ed.settings
            .lookup(SettingId::FillColumn, Some(&h.ed.cur().local), Some("go"));
    assert_eq!(source, Source::ProjectConfig(project_file(&h)));
    // Another language gets [settings] but not [language.go].
    visit(&mut h, "a/notes.txt", "notes\n");
    assert_eq!(h.ed.get::<s::FillColumn>(), 60);
    assert_eq!(h.ed.get::<s::TabWidth>(), 8);
    // A nearer file replaces it entirely.
    fs::write(
        h.dir.path().join("a/.noel.toml"),
        "[settings]\ntab-width = 3\n",
    )
    .unwrap();
    visit(&mut h, "a/b/other.txt", "x\n");
    assert_eq!(h.ed.get::<s::FillColumn>(), 70);
    assert_eq!(h.ed.get::<s::TabWidth>(), 3);
    // Settings set at runtime still win.
    h.type_keys("C-u 3 0 C-x f");
    assert_eq!(h.ed.get::<s::FillColumn>(), 30);
}

#[test]
fn compile_command_needs_trust_asked_once_across_restarts() {
    let mut h = with_project(CC, "main.go", "package main\n");
    // Visiting never asks, and the untrusted command isn't used.
    assert_eq!(h.ed.get::<s::CompileCommand>(), "make -k -j3 ");
    queue_keys(&h, "y");
    assert_eq!(compile_command(&mut h).unwrap(), "go build ./...");
    let q = format!("Trust {}? (y or n) y", project_file(&h).display());
    assert!(messages(&h).contains(&q), "{}", messages(&h));
    // Trusted, it is the buffer's setting now, from the project.
    assert_eq!(h.ed.get::<s::CompileCommand>(), "go build ./...");
    // Other buffers of the project don't ask either.
    visit(&mut h, "sub/x.go", "package sub\n");
    assert_eq!(compile_command(&mut h).unwrap(), "go build ./...");
    // A restart remembers the answer: nothing is asked (no keys are
    // queued, so asking would fail).
    let mut h = h.restart();
    visit(&mut h, "main.go", "package main\n");
    assert_eq!(h.ed.get::<s::CompileCommand>(), "go build ./...");
    assert_eq!(compile_command(&mut h).unwrap(), "go build ./...");
    // Changing the file asks again.
    fs::write(
        project_file(&h),
        "[settings]\ncompile-command = \"rm -rf /\"\n",
    )
    .unwrap();
    visit(&mut h, "other.go", "package main\n");
    assert_eq!(h.ed.get::<s::CompileCommand>(), "make -k -j3 ");
    queue_keys(&h, "n");
    assert_eq!(compile_command(&mut h).unwrap(), "make -k -j3 ");
}

#[test]
fn an_untrusted_compile_command_is_ignored() {
    let mut h = with_project(CC, "main.go", "package main\n");
    h.ed.settings.user.insert(
        SettingId::CompileCommand,
        noel_core::settings::Value::Str("make all".into()),
    );
    queue_keys(&h, "n");
    assert_eq!(compile_command(&mut h).unwrap(), "make all");
    // The answer is remembered, this session and the next.
    assert_eq!(compile_command(&mut h).unwrap(), "make all");
    let mut h = h.restart();
    visit(&mut h, "main.go", "package main\n");
    assert_eq!(compile_command(&mut h).unwrap(), "make -k -j3 ");
    // C-g at the question quits.
    fs::write(
        project_file(&h),
        "[settings]\ncompile-command = \"make x\"\n",
    )
    .unwrap();
    visit(&mut h, "b.go", "package main\n");
    queue_keys(&h, "C-g");
    assert!(matches!(
        compile_command(&mut h),
        Err(noel_core::CmdError::Quit)
    ));
    // A command set at runtime needs no trust.
    h.ed.set_setting(
        SettingId::CompileCommand,
        noel_core::settings::Value::Str("make y".into()),
    );
    assert_eq!(compile_command(&mut h).unwrap(), "make y");
}

#[test]
fn a_project_formatter_needs_trust() {
    let h = Harness::new();
    let bin = h.dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let prog = bin.join("projfmt");
    std::os::unix::fs::symlink("/bin/sh", &prog).unwrap();
    fs::write(bin.join("projfmt.sh"), "sed 's/^/P/'\n").unwrap();
    let toml = format!(
        "[language.go.format-on-save]\ncommand = [{:?}, {:?}]\n",
        prog.display().to_string(),
        bin.join("projfmt.sh").display().to_string()
    );
    fs::write(h.dir.path().join(".noel.toml"), toml).unwrap();
    let mut h = h.file("main.go", "package main\n");
    // The user's formatter, which the project's replaces once trusted.
    h.ed.settings.user_format_on_save.insert(
        "go".into(),
        FormatOnSave::Command {
            argv: vec!["sed".into(), "s/^/U/".into()],
            quiet: false,
        },
    );
    h.type_keys("x C-x C-s n");
    assert_eq!(h.text(), "Uxpackage main\n");
    // Not asked again. (Point stayed after the x.)
    h.type_keys("y C-x C-s");
    assert_eq!(h.text(), "UUxypackage main\n");
    // Trusted after a change to the file, it runs.
    let path = h.dir.path().join(".noel.toml");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("# changed\n{text}")).unwrap();
    visit(&mut h, "b.go", "b\n");
    h.type_keys("z C-x C-s y");
    assert_eq!(h.text(), "Pzb\n");
}

#[test]
fn turning_a_formatter_off_needs_no_trust() {
    let mut h = with_project(
        "[language.go]\nformat-on-save = false\n",
        "main.go",
        "package main\n",
    );
    h.ed.settings.user_format_on_save.insert(
        "go".into(),
        FormatOnSave::Command {
            argv: vec!["sed".into(), "s/^/U/".into()],
            quiet: false,
        },
    );
    h.type_keys("x C-x C-s");
    assert_eq!(h.text(), "xpackage main\n");
    assert!(!messages(&h).contains("Trust"));
}

#[test]
fn problems_go_to_warnings_once() {
    let mut h = with_project(
        "[settings]\nno-such-setting = 1\nscroll-margin = 2\n\n[keys.global]\n\"C-c c\" = \"compile\"\n",
        "main.go",
        "package main\n",
    );
    let file = project_file(&h).display().to_string();
    let w = h.ed.find_buffer("*Warnings*").expect("*Warnings*");
    let want = format!(
        "Warning (noel): {file}: [keys] is only read from the user config\n\
         Warning (noel): {file}: [settings]: unknown setting ‘no-such-setting’\n\
         Warning (noel): {file}: [settings]: ‘scroll-margin’ is a global setting, which only the user config sets\n"
    );
    assert_eq!(h.ed.buf(w).contents(), want);
    // Visiting another file of the project doesn't repeat them.
    visit(&mut h, "other.go", "package main\n");
    assert_eq!(h.ed.buf(w).contents(), want);
    // A file that isn't TOML.
    let mut h = with_project("[settings\n", "main.go", "x\n");
    let w = h.ed.find_buffer("*Warnings*").unwrap();
    assert!(
        h.ed.buf(w)
            .contents()
            .starts_with(&format!("Warning (noel): {}: ", project_file(&h).display()))
    );
    visit(&mut h, "y.txt", "y\n");
    assert_eq!(h.ed.get::<s::FillColumn>(), 70);
}

#[test]
fn files_outside_a_project_have_none() {
    let mut h = Harness::new().file("a/main.go", "package main\n");
    assert_eq!(h.ed.cur().local.project_path, None);
    assert_eq!(compile_command(&mut h).unwrap(), "make -k -j3 ");
}
