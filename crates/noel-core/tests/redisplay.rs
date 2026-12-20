//! Differential redisplay. The terminal oracle checks one final frame.
//! Here every step of an editing session is also drawn with empty caches.
use noel_core::{display, editor::Editor, testing::Harness};

fn check_layout(ed: &mut Editor, step: usize) {
    let metrics = |ed: &Editor| {
        ed.tree
            .leaves()
            .into_iter()
            .map(|w| {
                (
                    w,
                    ed.window_start(w),
                    ed.window_point(w),
                    ed.win(w).hscroll,
                    ed.win(w).rows.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    let cached = display::render(ed);
    let rows = metrics(ed);
    for w in ed.tree.leaves() {
        let b = ed.win(w).buffer;
        ed.buf_mut(b).markup_cache.get_mut().take();
        ed.win_mut(w).highlight_cache = None;
    }
    let fresh = display::render(ed);
    assert_eq!(rows, metrics(ed), "window layout at step {step}");
    assert_eq!(cached.cursor, fresh.cursor, "cursor at step {step}");
    assert!(cached == fresh, "cells or faces changed at step {step}");
}

fn exercise(mut h: Harness, mut seed: u64, markdown: bool) {
    let mut next = |n| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize % n
    };
    let keys = [
        "M-<",
        "M->",
        "C-a",
        "C-e",
        "M-f",
        "C-b",
        "C-n",
        "C-p",
        "C-v",
        "M-v",
        "C-x 2",
        "C-x 3",
        "C-x o",
        "C-x 1",
        "C-l",
        "C-k C-y",
        "DEL",
        "x",
        "C-o",
        "C-x n w",
        "M-< C-SPC C-n C-e C-x n n",
        "M-x toggle-truncate-lines RET",
    ];
    for i in 0..160 {
        match next(12) {
            0 | 1 => h = h.resize(16 + next(79) as u16, 6 + next(25) as u16),
            2 => h = h.paste("e\u{301}界🦀\t"),
            3 if markdown => h.type_keys("M-< S-TAB"),
            4 if markdown => h.type_keys("C-c C-x C-m"),
            3 | 4 => {
                let b = h.ed.cur_mut();
                let d = &mut b.lsp.as_mut().unwrap().decorations;
                d.hints_tick = b.text.tick();
                d.hints = vec![noel_core::lsp::decorations::Hint {
                    pos: b.text.point(),
                    text: "α: ".repeat(1 + next(4)),
                    face: "eglot-inlay-hint-face",
                    before: next(2) == 0,
                }];
            }
            _ => h.type_keys(keys[next(keys.len())]),
        }
        check_layout(&mut h.ed, i);
    }
}

fn harness() -> Harness {
    Harness::with_size(48, 16)
        .set("disabled-command-function", "nil")
        .set("show-paren-mode", "nil")
}

#[test]
fn hidden_markup_and_folds() {
    let text = "# Heading\n**bold** and [link](https://example.com)\n\n## Section\n\n- *word*\n\n"
        .repeat(10);
    let mut h = harness().file("text.md", &text).keys("C-c C-x C-m S-TAB");
    assert!(!h.ed.cur().folds.is_empty());
    assert!(h.ed.cur().markup_cache.borrow().is_some());
    check_layout(&mut h.ed, 0);
    exercise(h, 10831, true);
}

#[test]
fn highlighting_and_inlay_hints() {
    let mut h = harness();
    let path = h.dir.path().join("script.json");
    std::fs::write(&path, "{}").unwrap();
    let program = format!(
        "(\"{}\" \"{}\")",
        env!("CARGO_BIN_EXE_noel-fake-lsp"),
        path.display()
    );
    h = h
        .set("eglot-server-program", &program)
        .file(
            "main.go",
            &"package main\n\nfunc main() {\n\tfoo(\"é🦀\")\n}\n".repeat(10),
        )
        .keys("M-x eglot RET <wait>");
    assert!(h.ed.cur().lsp.is_some());
    assert!(
        h.ed.win(h.ed.selected)
            .highlight_cache
            .as_ref()
            .is_some_and(|c| !c.spans.is_empty())
    );
    exercise(h, 2933, false);
}

#[test]
fn replacing_a_face_override() {
    let mut h = harness()
        .file("main.go", "package main\nfunc main() {}\n")
        .keys("C-a");
    for color in ["red", "blue"] {
        let config = format!("[faces]\nfont-lock-keyword-face = {{ fg = \"{color}\" }}\n");
        noel_core::config::apply_config(&mut h.ed, &config, std::path::Path::new("config.toml"));
        check_layout(&mut h.ed, 0);
    }
}
