//! Noel's TOML maps and the source of a custom binding have no oracle in Emacs.

use std::path::Path;

use noel_core::{config::apply_config, testing::Harness};

fn configured(file: &str) -> Harness {
    let mut h = Harness::new().file(file, "hello\n");
    let warnings = apply_config(
        &mut h.ed,
        r#"
[keys.global]
"C-c a" = "end-of-buffer"
[keys.prog-mode-map]
"C-c q" = "forward-char"
[keys.rust]
"C-c a" = "my-end"
"C-f" = false
"x" = false
"S-<right>" = false
[keys.c-ts-mode-map]
"C-c z" = "forward-char"
[aliases]
my-end = "move-end-of-line"
"#,
        Path::new("config.toml"),
    );
    assert_eq!(warnings, Vec::<String>::new());
    h
}

#[test]
fn mode_local_overrides_are_sparse() {
    assert_eq!(configured("hello.rs").keys("C-c a").point(), 5);
    assert_eq!(configured("hello.py").keys("C-c a").point(), 6);
    assert_eq!(configured("hello.rs").keys("C-c q").point(), 1);
    assert_eq!(configured("hello.c").keys("C-c z").point(), 1);
    let h = configured("hello.c").keys("C-h c C-c C-c");
    assert!(h.message().unwrap().contains("comment-region"));
}

#[test]
fn unbinding_shadows_global_default_and_shift_fallback() {
    let h = configured("hello.rs").keys("x C-f S-<right>");
    assert_eq!(h.point(), 0);
    assert_eq!(h.text(), "hello\n");
    let h = configured("hello.py").keys("x C-f");
    assert_eq!(h.point(), 2);
    assert_eq!(h.text(), "xhello\n");
}

#[test]
fn help_identifies_current_bindings() {
    let mut h = configured("hello.rs").keys("C-h c C-f");
    assert_eq!(
        h.message().unwrap(),
        "C-f is undefined ([keys.rust] in config.toml)"
    );
    h.type_keys("C-h w forward-char RET");
    let message = h.message().unwrap();
    assert!(!message.contains("C-f"), "{message}");
    assert!(message.contains("C-c q"), "{message}");
    h.type_keys("C-h k C-c a");
    let help = h.ed.buf(h.ed.find_buffer("*Help*").unwrap()).contents();
    assert!(
        help.replace('\n', " ")
            .contains("move-end-of-line (found in [keys.rust] in config.toml)"),
        "{help}"
    );
}

#[test]
fn conflicting_bindings_are_reported_and_do_not_erase_a_prefix() {
    let mut h = Harness::new().file("hello.rs", "hello\n");
    let warnings = apply_config(
        &mut h.ed,
        r#"
[keys.no-such-map]
[keys.global]
"C-x" = "forward-char"
"C-f a" = "forward-char"
"ESC x" = "execute-extended-command"
"M-x" = "forward-char"
"C-a" = true
[keys.rust]
"C-q" = "nonexistent-command"
"#,
        Path::new("config.toml"),
    )
    .join("\n");
    for needle in [
        "unknown keymap",
        "already a prefix key",
        "not a prefix key",
        "also configured",
        "must name a command",
        "unknown command",
    ] {
        assert!(warnings.contains(needle), "{needle} missing in {warnings}");
    }
    h.type_keys("C-f");
    assert_eq!(h.point(), 1);
}
