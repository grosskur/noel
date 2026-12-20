//! The CLI diagnostics must work with no terminal and no tool execution.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use noel_core::testing::TempDir;

fn noel(root: &Path, args: &[&str], success: bool) -> (String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_noel"))
        .args(args)
        .env("HOME", root)
        .env("PATH", root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_STATE_HOME", root.join("state"))
        .current_dir(root)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.success(), success, "{stdout}\n{stderr}");
    assert!(!root.join("ran").exists());
    (stdout, stderr)
}

#[test]
fn health_applies_stored_trust_without_launching_tools_or_prompting() {
    let dir = TempDir::new("health");
    let root = dir.path();
    for cmd in [
        "user-server",
        "user-format",
        "project-server",
        "project-format",
    ] {
        let path = root.join(cmd);
        fs::write(&path, "#!/bin/sh\necho 1 > \"$HOME/ran\"\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let config = root.join("config/noel");
    fs::create_dir_all(config.join("queries/rust")).unwrap();
    let query = config.join("queries/rust/highlights.scm");
    fs::write(&query, "(identifier) @variable").unwrap();
    let settings = r#"
[language.rust]
eglot-ensure = true
eglot-server-program = ["user-server"]
format-on-save = { command = ["user-format"] }
"#;
    fs::write(config.join("config.toml"), settings).unwrap();
    let project_path = root.join(".noel.toml");
    let project = settings.replace("user-", "project-");
    fs::write(&project_path, &project).unwrap();
    let (out, _) = noel(root, &["--health", "new.rs"], true);
    for needle in [
        "Mode: rust-ts-mode",
        "Grammar: rust",
        "queries/rust/highlights.scm",
        "trust: undecided",
        "/user-server (user language",
        "/user-format (user language",
    ] {
        assert!(out.contains(needle), "{needle} missing in {out}");
    }
    assert!(!out.contains("project-server"));
    let trust = root.join("state/noel/trust");
    assert!(!trust.exists());
    fs::create_dir_all(&trust).unwrap();
    let answer = trust.join(noel_core::files::mangle_path(&project_path));
    fs::write(&answer, format!("yes\n{project}")).unwrap();
    let (out, _) = noel(root, &["--health", "new.rs"], true);
    assert!(out.contains("trust: trusted"), "{out}");
    assert!(out.contains("/project-server (project"), "{out}");
    assert!(out.contains("/project-format (project"), "{out}");
    fs::write(&answer, format!("no\n{project}")).unwrap();
    fs::write(&query, "(nonexistent) @variable").unwrap();
    let (out, err) = noel(root, &["--health", "new.rs"], false);
    assert!(out.contains("trust: denied"), "{out}");
    assert!(out.contains("Query overrides: none (built-in)"), "{out}");
    assert!(err.contains("invalid node type"), "{err}");
    let (out, _) = noel(root, &["-Q", "--health", "new.rs"], true);
    assert!(out.contains("rust-analyzer (unavailable)"), "{out}");
    assert!(!out.contains("user-format"));
}

#[test]
fn health_detects_file_contents_and_reports_all_languages_without_a_file() {
    let dir = TempDir::new("health");
    let root = dir.path();
    fs::write(root.join("header.h"), "namespace x {\n}\n").unwrap();
    let (out, _) = noel(root, &["--health", "header.h"], true);
    assert!(out.contains("Mode: c++-ts-mode"), "{out}");
    let (out, _) = noel(root, &["--health", "notes.txt"], true);
    assert!(out.contains("Mode: text-mode"), "{out}");
    let (out, _) = noel(root, &["--health"], true);
    assert_eq!(out.matches("Mode: ").count(), noel_syntax::LANGUAGES.len());
    noel(root, &["--health", "a", "b"], false);
    noel(root, &["--health", "--print-settings"], false);
    noel(root, &["--health", "."], false);
}

#[test]
fn check_config_diagnoses_prefix_conflicts() {
    let dir = TempDir::new("health");
    let root = dir.path();
    fs::create_dir_all(root.join("config/noel")).unwrap();
    fs::write(
        root.join("config/noel/config.toml"),
        r#"
[keys.rust]
"C-c l" = "compile"
"C-c l q" = "backward-char"
"#,
    )
    .unwrap();
    let (out, _) = noel(root, &["--check-config"], false);
    assert!(out.contains("not a prefix key"), "{out}");
}
