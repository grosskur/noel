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
        "Swap the current line with the previous one, leaving point after\n  both."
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
