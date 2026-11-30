//! Editing Lua where the oracle Emacs can't show what noel does (design
//! §15.1). What lua-ts-mode does is in the batch oracle's `*lua*` cases,
//! in the recordings of positions, structure, faces and imenu, and in
//! the indentation tests of noel-syntax. These are the rest:
//!
//! - A case names its file's mode, so none shows the mode a file's name
//!   or its `#!` line gives it.
//! - While a block is being typed, with no `end` yet, the grammar gives
//!   an error where lua-ts-mode indents nothing; noel indents the line
//!   by the keyword or bracket open around it (design §15.5).
//! - The oracle Emacs never comes back from a forward `up-list` at the
//!   end of a `--[[ ]]` comment on one line, so nothing can record it.

use noel_core::testing::Harness;

#[test]
fn a_lua_file_and_a_lua_script_are_in_lua_mode() {
    let mut h = Harness::new().file("init.lua", "x = 1\n");
    h.run();
    assert!(h.screen().contains("(Lua)"), "{}", h.screen());
    let mut h = Harness::new().file("tool", "#!/usr/bin/env lua\nx = 1\n");
    h.run();
    assert!(h.screen().contains("(Lua)"), "{}", h.screen());
    // Emacs's `interpreter-mode-alist` names `lua` alone.
    let mut h = Harness::new().file("tool", "#!/usr/bin/luajit\nx = 1\n");
    h.run();
    assert!(!h.screen().contains("(Lua)"), "{}", h.screen());
}

#[test]
fn ret_indents_a_block_before_its_end_is_typed() {
    let mut h = Harness::new()
        .set("indent-tabs-mode", "nil")
        .file("a.lua", "");
    h.type_keys(
        "f u n c t i o n SPC f ( ) RET \
         i f SPC x SPC t h e n RET y ( ) RET \
         e l s e RET z ( ) RET \
         e n d RET \
         f o r SPC i SPC = SPC 1 , SPC 2 SPC d o RET g ( i ) RET \
         e n d RET \
         e n d RET",
    );
    assert_eq!(
        h.text(),
        "function f()\n    if x then\n        y()\n    else\n        z()\n    end\n    \
         for i = 1, 2 do\n        g(i)\n    end\nend\n"
    );
}

#[test]
fn ret_indents_what_an_open_bracket_holds_and_a_function_in_it() {
    let mut h = Harness::new()
        .set("indent-tabs-mode", "nil")
        .file("a.lua", "");
    h.type_keys("l o c a l SPC t SPC = SPC { RET a SPC = SPC 1 , RET f SPC = SPC f u n c t i o n ( ) RET r e t u r n SPC 2 RET");
    assert_eq!(
        h.text(),
        "local t = {\n    a = 1,\n    f = function()\n        return 2\n        "
    );
    // A function straight after an opening parenthesis indents from
    // itself, as lua-ts-mode has it once it is closed.
    let mut h = Harness::new()
        .set("indent-tabs-mode", "nil")
        .file("a.lua", "");
    h.type_keys("r u n ( f u n c t i o n ( ) RET g ( ) RET e n d ) RET");
    assert_eq!(h.text(), "run(function()\n        g()\n    end)\n");
}

#[test]
fn forward_up_list_at_the_end_of_a_long_comment_on_one_line_returns() {
    let mut h = Harness::new().file("a.lua", "x = 1\n--[[ a (long) comment ]]\ny = 2\n");
    h.type_keys("C-n C-e M-- C-M-u");
    assert_eq!(h.message().as_deref(), Some("At top level"));
    assert_eq!(h.point(), "x = 1\n--[[ a (long) comment ]]".len());
}
