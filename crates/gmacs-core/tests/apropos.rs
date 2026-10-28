//! `*Apropos*`'s listing and its keys. The batch oracle covers the prompt,
//! the messages and `q` (`help-apropos-command-*`), but not the listing:
//! Emacs lists its own commands with their own documentation, which gmacs
//! doesn't copy (design D12), so the two buffers never agree.

use gmacs_core::testing::Harness;

fn apropos_text(h: &Harness) -> String {
    let b = h.ed.find_buffer("*Apropos*").expect("*Apropos* exists");
    h.ed.buf(b).contents()
}

const PREAMBLE: &str = "Type RET on an entry to view its full documentation.\n\n";

#[test]
fn lists_commands_with_keys_and_first_doc_line() {
    let h = Harness::new().keys("C-h a ^transpose-[cl] RET");
    let want = format!(
        "{PREAMBLE}\
         transpose-chars               C-t\n  {}\n\
         transpose-lines               C-x C-t\n  {}\n",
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
    let h = Harness::new().keys("C-h a cut SPC whole RET");
    let text = apropos_text(&h);
    assert!(text.contains("\nkill-whole-line "), "{text}");
    assert!(!text.contains("\nkill-line "), "{text}");
}

#[test]
fn a_word_list_needs_two_words_in_different_places() {
    // `kill` and `cut`'s `kill\|cut` both match the `kill` in `kill-line`,
    // but Emacs wants one word and then another after it.
    let h = Harness::new().keys("C-h a kill SPC cut RET");
    assert_eq!(
        h.message().as_deref(),
        Some("No apropos matches for ‘kill cut’")
    );
}

#[test]
fn keys_are_listed_last_first() {
    // `apropos-print` reverses what `where-is-internal` gives.
    let h = Harness::new().keys("C-h a ^undo$ RET");
    let text = apropos_text(&h);
    let line = text.lines().nth(2).unwrap();
    assert_eq!(line, format!("undo{}C-x u, C-_, C-/", " ".repeat(26)));
}

#[test]
fn documentation_has_its_keys_substituted() {
    let h = Harness::new().keys("C-h a ^scroll-other-window$ RET");
    let text = apropos_text(&h);
    let doc = text.lines().nth(3).unwrap();
    assert!(doc.starts_with("  Scroll the next window up, as "), "{doc}");
    assert!(!doc.contains("\\[scroll-up-command]"), "{doc}");
}

#[test]
fn a_prefix_argument_labels_the_documentation() {
    let h = Harness::new().keys("C-u C-h a ^transpose-chars$ RET");
    let want = format!(
        "Type RET on a type label to view its full documentation.\n\n\
         transpose-chars               C-t\n  Command: {}\n",
        "Swap the characters before and after point, and move forward."
    );
    assert_eq!(apropos_text(&h), want);
}

#[test]
fn ret_on_a_second_documentation_line_describes_the_next_entry() {
    // The lines: the preamble, a blank line, then backward-char and its
    // documentation's two lines, and forward-char and its two.
    let h = Harness::new().keys("C-h a ^[bf][a-z]*ward-char$ RET C-x o C-n C-n C-n C-n RET");
    let b = h.ed.find_buffer("*Help*").expect("*Help* exists");
    let help = h.ed.buf(b).contents();
    assert!(help.starts_with("forward-char is"), "{}", apropos_text(&h));
    let h = Harness::new().keys("C-h a ^[bf][a-z]*ward-char$ RET C-x o M-> C-p RET");
    assert_eq!(
        h.message().as_deref(),
        Some("There is nothing to follow here")
    );
}

#[test]
fn unbound_commands_show_m_x() {
    let h = Harness::new().keys("C-h a ^sort-lines$ RET");
    let text = apropos_text(&h);
    let line = text.lines().nth(2).unwrap();
    assert_eq!(line, format!("sort-lines{}M-x ... RET", " ".repeat(20)));
}

#[test]
fn ret_describes_the_entry_on_either_of_its_lines() {
    for down in ["C-n C-n", "C-n C-n C-n C-n C-n"] {
        let h = Harness::new().keys(&format!("C-h a ^transpose-[cl] RET C-x o {down} RET"));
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
    let mut h = Harness::new().keys("C-h a ^transpose-[cl] RET C-x o");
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
    // is gmacs's.
    let h = Harness::new().keys("C-u C-h a ^transpose-[cl] RET");
    let before = apropos_text(&h);
    let mut h = h.keys("C-x o M-> g y");
    assert_eq!(apropos_text(&h), before);
    assert_eq!(h.point(), 0);
    // C-x x g asks too.
    h.type_keys("C-x x g n");
    assert_eq!(
        h.message().as_deref(),
        Some("Revert apropos buffer? (y or n) n")
    );
}
