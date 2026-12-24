//! `*Apropos*`'s listing and its keys. The batch oracle covers the prompt,
//! the messages and `q` (`help-apropos-command-*`), but not the listing:
//! Emacs lists its own commands with their own documentation, which noel
//! doesn't copy (design D12), so the two buffers never agree.

use noel_core::testing::Harness;

fn apropos_text(h: &Harness) -> String {
    let b = h.ed.find_buffer("*Apropos*").expect("*Apropos* exists");
    h.ed.buf(b).contents()
}

const PREAMBLE: &str = "Type RET on an entry to view its full documentation.\n\n";

#[test]
fn lists_commands_with_keys_and_first_doc_line() {
    let h = Harness::new()
        .set("help-window-select", "t")
        .keys("C-h a ^transpose-[cl] RET");
    let want = format!(
        "{PREAMBLE}\
         transpose-chars\t\t      C-t\n  {}\n\
         transpose-lines\t\t      C-x C-t\n  {}\n",
        "Swap the characters before and after point, and move forward.",
        "Swap the current line with the previous one, leaving point after both."
    );
    assert_eq!(apropos_text(&h), want);
    assert_eq!(
        h.message().as_deref(),
        Some("Type C-x 1 to remove help window.  ")
    );
}

#[test]
fn a_word_list_needs_two_words_and_knows_synonyms() {
    // `cut` stands for `kill` too, as one of its alternative terms.
    let h = Harness::new()
        .set("help-window-select", "t")
        .keys("C-h a cut SPC whole RET");
    let text = apropos_text(&h);
    assert!(text.contains("\nkill-whole-line\t"), "{text}");
    assert!(!text.contains("\nkill-line\t"), "{text}");
}

#[test]
fn a_word_list_needs_two_words_in_different_places() {
    // `kill` and `cut`'s `kill\|cut` both match the `kill` in `kill-line`,
    // but Emacs wants one word and then another after it.
    let h = Harness::new()
        .set("help-window-select", "t")
        .keys("C-h a kill SPC cut RET");
    assert_eq!(
        h.message().as_deref(),
        Some("No apropos matches for ‘kill cut’")
    );
}

#[test]
fn keys_are_listed_last_first() {
    // `apropos-print` reverses what `where-is-internal` gives.
    let h = Harness::new()
        .set("help-window-select", "t")
        .keys("C-h a ^undo$ RET");
    let text = apropos_text(&h);
    let line = text.lines().nth(2).unwrap();
    // Lined up at column 30 with tabs, as `indent-tabs-mode` has it.
    assert_eq!(line, "undo\t\t\t      C-x u, C-_, C-/");
}

#[test]
fn documentation_has_its_keys_substituted() {
    let h = Harness::new()
        .set("help-window-select", "t")
        .keys("C-h a ^scroll-other-window$ RET");
    let text = apropos_text(&h);
    let doc = text.lines().nth(3).unwrap();
    assert!(doc.starts_with("  Scroll the next window up, as "), "{doc}");
    assert!(!doc.contains("\\[scroll-up-command]"), "{doc}");
}

#[test]
fn a_prefix_argument_labels_the_documentation() {
    let h = Harness::new()
        .set("help-window-select", "t")
        .keys("C-u C-h a ^transpose-chars$ RET");
    let want = format!(
        "Type RET on a type label to view its full documentation.\n\n\
         transpose-chars\t\t      C-t\n  Command: {}\n",
        "Swap the characters before and after point, and move forward."
    );
    assert_eq!(apropos_text(&h), want);
}

#[test]
fn ret_on_a_second_documentation_line_describes_the_next_entry() {
    // The lines: the preamble, a blank line, then backward-char and its
    // documentation's two lines, and forward-char and its two.
    let h = Harness::new()
        .set("help-window-select", "t")
        .keys("C-h a ^[bf][a-z]*ward-char$ RET C-n C-n C-n C-n RET");
    let b = h.ed.find_buffer("*Help*").expect("*Help* exists");
    let help = h.ed.buf(b).contents();
    assert!(help.starts_with("forward-char is"), "{}", apropos_text(&h));
    let h = Harness::new()
        .set("help-window-select", "t")
        .keys("C-h a ^[bf][a-z]*ward-char$ RET M-> C-p RET");
    assert_eq!(
        h.message().as_deref(),
        Some("There is nothing to follow here")
    );
}

#[test]
fn unbound_commands_show_m_x() {
    let h = Harness::new()
        .set("help-window-select", "t")
        .keys("C-h a ^sort-lines$ RET");
    let text = apropos_text(&h);
    let line = text.lines().nth(2).unwrap();
    assert_eq!(line, "sort-lines\t\t      M-x ... RET");
}

#[test]
fn ret_describes_the_entry_on_either_of_its_lines() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "apropos_follow_on_either_line");
    for down in ["C-n C-n", "C-n C-n C-n C-n C-n"] {
        let h = Harness::new()
            .set("help-window-select", "t")
            .keys(&format!("C-h a ^transpose-[cl] RET {down} RET"));
        let b = h.ed.find_buffer("*Help*").expect("*Help* exists");
        let help = h.ed.buf(b).contents();
        let want = if down.len() > 7 {
            "transpose-lines is"
        } else {
            "transpose-chars is"
        };
        assert!(help.starts_with(want), "{down}: {help}");
    }
}

#[test]
fn n_and_p_move_between_entries() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "apropos_move_between_entries");
    let mut h = Harness::new()
        .set("help-window-select", "t")
        .keys("C-h a ^transpose-[cl] RET");
    let text = h.text();
    let second = text.find("\ntranspose-lines").unwrap() + 1;
    h.type_keys("n n");
    assert_eq!(h.point(), second);
    h.type_keys("n");
    assert_eq!(h.point(), text.len());
    h.type_keys("p p");
    assert_eq!(h.point(), text.find("\ntranspose-chars").unwrap() + 1);
    assert_eq!(h.ed.cur().mode.name(), "Apropos");
}

#[test]
fn g_lists_again_with_the_same_pattern_and_layout() {
    // help-apropos-command-revert-* see the question; the listing's text
    // is noel's.
    let h = Harness::new()
        .set("help-window-select", "t")
        .keys("C-u C-h a ^transpose-[cl] RET");
    let before = apropos_text(&h);
    let mut h = h.keys("M-> g yes RET");
    assert_eq!(apropos_text(&h), before);
    assert_eq!(h.point(), 0);
    // C-x x g asks too.
    h.type_keys("C-x x g no RET");
    assert_eq!(apropos_text(&h), before);
    assert_eq!(h.message(), None);
}

// The entries and their help pages depend on noel's command inventory.
#[test]
fn depth_apropos_follow_boundaries() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "apropos_follow_boundaries");
    let mut h = Harness::new()
        .set("help-window-select", "t")
        .keys("C-h a ^transpose-[cl] RET p");
    assert_eq!(h.point(), 0);
    h.type_keys("n n n RET");
    assert_eq!(
        h.message().as_deref(),
        Some("There is nothing to follow here")
    );
    assert_eq!(h.ed.cur().name, "*Apropos*");
    h.type_keys("p RET");
    let help = h.ed.find_buffer("*Help*").unwrap();
    assert!(h.ed.buf(help).contents().starts_with("transpose-lines is"));
}
