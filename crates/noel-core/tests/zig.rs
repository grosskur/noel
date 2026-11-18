//! Editing Zig (design §15.1).
//!
//! No oracle covers these: neither the oracle Emacs nor the author's
//! has a mode for Zig. The mode is noel's own, set up as rust-ts-mode
//! is, and it indents as `zig fmt` does, which the indentation tests in
//! noel-syntax check line by line.

use noel_core::testing::Harness;

#[test]
fn zig_and_zon_files_are_in_zig_mode() {
    for name in ["main.zig", "build.zig.zon"] {
        let mut h = Harness::new().file(name, ".{}\n");
        h.run();
        assert!(h.screen().contains("(Zig)"), "{}", h.screen());
    }
}

#[test]
fn ret_indents_a_function_and_its_closing_brace() {
    let mut h = Harness::new().file("a.zig", "");
    h.type_keys("f n SPC f ( ) SPC v o i d SPC { RET g ( ) ; RET } RET");
    assert_eq!(h.text(), "fn f() void {\n    g();\n}\n");
}

#[test]
fn ret_indents_a_list_s_items_and_tab_the_line_that_closes_it() {
    let mut h = Harness::new().file("a.zig", "fn f() void {\n    g(.{\n    });\n}\n");
    h.type_keys("C-n C-e RET . a SPC = SPC 1 , RET . b SPC = SPC 2 ,");
    assert_eq!(
        h.text(),
        "fn f() void {\n    g(.{\n        .a = 1,\n        .b = 2,\n    });\n}\n"
    );
}

#[test]
fn indent_region_indents_as_zig_fmt_does() {
    // The list is a level in from the statement, not from the line it
    // starts on, and what follows a multiline string a level out.
    let want = "fn f() void {\n    log.info(\"a\" ++\n        \"b\", .{\n        x,\n        y,\n    });\n    const s = if (x)\n        1\n    else\n        2;\n    p(\n        \\\\one\n        \\\\two\n    , .{s});\n}\n";
    let flat: String = want
        .lines()
        .map(|l| format!("{}\n", l.trim_start()))
        .collect();
    let mut h = Harness::new().file("a.zig", &flat);
    h.type_keys("C-x h C-M-\\");
    assert_eq!(h.text(), want);
}

#[test]
fn comments_start_with_two_slashes() {
    let mut h = Harness::new().file("a.zig", "fn f() void {\n    g();\n}\n");
    h.type_keys("C-n C-x C-;");
    assert_eq!(h.text(), "fn f() void {\n    // g();\n}\n");
    // `C-x C-;` moves to the next line.
    h.type_keys("C-p C-x C-;");
    assert_eq!(h.text(), "fn f() void {\n    g();\n}\n");
    // A multiline string's `//` isn't a comment.
    let mut h = Harness::new().file("a.zig", "const s =\n    \\\\a // b\n;\n");
    h.type_keys("C-n M-; x");
    assert_eq!(
        h.text(),
        "const s =\n    \\\\a // b                    // x\n;\n"
    );
}

#[test]
fn defuns_are_functions_nested_ones_too() {
    let src = "const S = struct {\n    fn f() void {\n        g();\n    }\n};\n";
    let mut h = Harness::new().file("a.zig", src);
    h.type_keys("C-n C-n C-e C-M-a");
    assert_eq!(h.point(), src.find("    fn f").unwrap());
    h.type_keys("C-M-a");
    assert_eq!(h.point(), 0);
    h.type_keys("C-n C-n C-M-e");
    assert_eq!(h.point(), src.find("};").unwrap());
}

#[test]
fn a_builtin_is_one_symbol_and_a_character_one_string() {
    let src = "const a = @intCast(b) + '(';\n";
    let mut h = Harness::new().file("a.zig", src);
    h.type_keys("C-s @ RET C-b C-M-f");
    assert_eq!(h.point(), "const a = @intCast".len());
    // Over the arguments, then past the operator and over the character.
    h.type_keys("C-M-f");
    assert_eq!(h.point(), "const a = @intCast(b)".len());
    h.type_keys("C-M-f");
    assert_eq!(h.point(), "const a = @intCast(b) + '('".len());
}

#[test]
fn imenu_lists_functions_by_name() {
    let src = "const S = struct {\n    fn f() void {}\n};\n\nfn g() void {}\n";
    let mut h = Harness::new().file("a.zig", src);
    h.type_keys("M-g i F n RET g RET");
    assert_eq!(h.point(), src.find("fn g").unwrap());
}

/// What typing gives, line by line, is what `zig fmt` would leave: each
/// text here is `zig fmt`-clean.
#[test]
fn typing_indents_as_zig_fmt_does() {
    let cases = [
        (
            "c o n s t SPC x SPC = SPC a SPC + RET b ;",
            "    const x = a +\n        b;\n",
        ),
        (
            "c o n s t SPC x SPC = RET a ;",
            "    const x =\n        a;\n",
        ),
        (
            "i f SPC ( a ) SPC { RET g ( ) ; RET } SPC e l s e SPC { RET h ( ) ; RET }",
            "    if (a) {\n        g();\n    } else {\n        h();\n    }\n",
        ),
        (
            "s w i t c h SPC ( x ) SPC { RET . a , RET . b , RET = > SPC 1 , RET \
             e l s e SPC = > SPC { RET g ( ) ; RET } , RET }",
            "    switch (x) {\n        .a,\n        .b,\n        => 1,\n        else => {\n            g();\n        },\n    }\n",
        ),
        (
            "g ( RET a , RET b , RET ) ;",
            "    g(\n        a,\n        b,\n    );\n",
        ),
        (
            "c o n s t SPC s SPC = RET \\ \\ a RET \\ \\ b RET ;",
            "    const s =\n        \\\\a\n        \\\\b\n    ;\n",
        ),
        (
            "t r y SPC a RET . b ( ) RET . c ( ) ;",
            "    try a\n        .b()\n        .c();\n",
        ),
        (
            "i f SPC ( a SPC o r RET b ) RET { RET g ( ) ; RET }",
            "    if (a or\n        b)\n    {\n        g();\n    }\n",
        ),
        (
            "c o n s t SPC y SPC = SPC i f SPC ( c ) RET 1 RET e l s e RET 2 ;",
            "    const y = if (c)\n        1\n    else\n        2;\n",
        ),
        (
            "i f SPC ( a ) RET r e t u r n ; RET g ( ) ;",
            "    if (a)\n        return;\n    g();\n",
        ),
    ];
    for (keys, want) in cases {
        let mut h = Harness::new().file("a.zig", "fn f() void {\n}\n");
        h.type_keys("C-e RET");
        h.type_keys(keys);
        assert_eq!(h.text(), format!("fn f() void {{\n{want}}}\n"), "{keys}");
    }
    // A container's fields and a function with its parameters on lines
    // of their own, in a new file.
    let mut h = Harness::new().file("b.zig", "");
    h.type_keys(
        "c o n s t SPC S SPC = SPC s t r u c t SPC { RET a : SPC u 3 2 , RET RET \
         p u b SPC f n SPC g ( RET x : SPC u 8 , RET ) SPC v o i d SPC { RET \
         _ SPC = SPC x ; RET } RET } ;",
    );
    assert_eq!(
        h.text(),
        "const S = struct {\n    a: u32,\n\n    pub fn g(\n        x: u8,\n    ) void {\n        _ = x;\n    }\n};"
    );
}

/// Found by the key fuzzer: looking for the line a statement ends on
/// cut a character wider than a byte in half.
#[test]
fn text_that_is_not_zig_indents_without_cutting_characters() {
    for src in [
        "fn f() void {\n    é\n    b();\n}\n",
        "é\nline1\nline2\n^\n",
        "fn f() void {\n    if (a) |é\n        b();\n    c();\n}\n",
        "const s = .{\n    'é\n    1,\n};\n",
    ] {
        let mut h = Harness::new().file("a.zig", src);
        h.type_keys("C-x h C-M-\\");
        assert_eq!(h.text().matches('é').count(), 1, "{src}");
    }
}
