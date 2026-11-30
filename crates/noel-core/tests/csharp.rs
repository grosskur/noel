//! Editing C# where the oracle Emacs can't show what noel does (design
//! §15.1). What csharp-ts-mode does is in the batch oracle's `*csharp*`
//! cases, in the recordings of positions, structure, faces and imenu,
//! and in the indentation tests of noel-syntax. These are the rest:
//!
//! - A case names its file's mode, so none shows the mode a file's name
//!   gives it.
//! - While a class or a method is being typed, with its braces open,
//!   the grammar gives an error where csharp-ts-mode's rules reach
//!   nothing; noel indents the line by the brackets open around it
//!   (design §15.5).
//! - csharp-ts-mode's syntax table is CC Mode's, to which a backslash
//!   escapes a quote and three quotes are a string and the start of
//!   another. The character scan its sexp commands fall back on reads
//!   a verbatim string, a raw string and a string inside an
//!   interpolation that way; noel reads them as the grammar does
//!   (design §15.6).

use noel_core::testing::Harness;

#[test]
fn a_cs_file_is_in_csharp_mode() {
    let mut h = Harness::new().file("Program.cs", "class A { }\n");
    h.run();
    assert!(h.screen().contains("(C#)"), "{}", h.screen());
    let mut h = Harness::new().file("notes", "// -*- mode: csharp -*-\n");
    h.run();
    assert!(h.screen().contains("(C#)"), "{}", h.screen());
    // Emacs's `auto-mode-alist` has no script files (`*.csx`).
    let mut h = Harness::new().file("a.csx", "var x = 1;\n");
    h.run();
    assert!(!h.screen().contains("(C#)"), "{}", h.screen());
}

#[test]
fn ret_indents_a_class_before_its_braces_are_closed() {
    let mut h = Harness::new()
        .set("indent-tabs-mode", "nil")
        .file("a.cs", "");
    h.type_keys(
        "c l a s s SPC A RET { RET i n t SPC x ; RET \
         i n t SPC F ( i n t SPC a ) RET { RET \
         i f SPC ( a SPC > SPC 0 ) RET { RET \
         r e t u r n SPC G ( RET a , RET 1 ) ; RET } RET \
         r e t u r n SPC 2 ; RET } RET }",
    );
    assert_eq!(
        h.text(),
        "class A\n{\n    int x;\n    int F(int a)\n    {\n        if (a > 0)\n        {\n            \
         return G(\n                a,\n                1);\n        }\n        return 2;\n    }\n}"
    );
}

/// Point after typing `keys` in a C# file holding `text`, with point
/// at its `|`.
fn point_after(text: &str, keys: &str) -> usize {
    let at = text.find('|').unwrap();
    let mut h = Harness::new().file("a.cs", &text.replace('|', ""));
    h.ed.set_point(at);
    h.type_keys(keys);
    h.ed.point()
}

#[test]
fn a_verbatim_string_ends_at_its_quote_after_a_backslash() {
    // To Emacs's scan the backslash escapes the quote, and the string
    // goes on to the next one.
    let text = "class A { string s = @|\"c:\\d\\\" + t; }\n";
    let end = text.replace('|', "").find(" + t").unwrap();
    assert_eq!(point_after(text, "C-M-f"), end);
    let text = "class A { string s = @\"c:\\d\\\"|; }\n";
    let start = text.find('"').unwrap();
    assert_eq!(point_after(text, "C-M-b"), start);
}

#[test]
fn a_verbatim_string_with_doubled_quotes_is_one_string() {
    // To Emacs's scan it is three, side by side.
    let text = "class A { string s = @\"a \"\"b\"\" c\"|; }\n";
    let start = text.find('"').unwrap();
    assert_eq!(point_after(text, "C-M-b"), start);
    let text = "class A { string s = @\"a \"\"b|\"\" c\"; }\n";
    assert_eq!(point_after(text, "C-M-u"), start);
}

#[test]
fn a_raw_string_is_one_string() {
    // To Emacs's scan its first two quotes are an empty string.
    let text = "class A { string s = |\"\"\"a \"b\" c\"\"\"; }\n";
    let end = text.replace('|', "").find(';').unwrap();
    assert_eq!(point_after(text, "C-M-f"), end);
    let text = "class A { string s = \"\"\"a \"b|\" c\"\"\"; }\n";
    let start = text.find('"').unwrap();
    assert_eq!(point_after(text, "C-M-u"), start);
}

#[test]
fn a_string_in_an_interpolation_does_not_end_the_string_around_it() {
    // To Emacs's scan the inner string's first quote ends the outer
    // one, and its second starts another.
    let text = "class A { string s = $\"a {x + \"b\"} c|\"; }\n";
    let quote = text.find('"').unwrap();
    assert_eq!(point_after(text, "C-M-u"), quote);
    let text = "class A { string s = $\"a {x + \"b|\"} c\"; }\n";
    let inner = text.find("\"b").unwrap();
    assert_eq!(point_after(text, "C-M-u"), inner);
    let brace = text.find("{x").unwrap();
    assert_eq!(point_after(text, "C-M-u C-M-u"), brace);
}
