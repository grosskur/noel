//! Indentation cases that the round-trip samples can't show: blank lines
//! (what `RET` gives before the user types), broken code, and lines a
//! formatter would never leave misindented. In each case `@` marks the
//! line to indent and is removed first.

#[path = "indent/common.rs"]
mod common;

use noel_syntax::{IndentOptions, Indentation, Lang, closed_block, electric, indent_line};
use noel_text::Text;

fn indent(lang: Lang, src: &str) -> Indentation {
    let line = src
        .lines()
        .position(|l| l.contains('@'))
        .expect("a line marked with @");
    let src = src.replacen('@', "", 1);
    let tree = common::parse(lang, &src);
    let text = Text::from_str(&src);
    let mut opts = IndentOptions::new(lang, 8);
    // These cases' Go levels are a tab, 8 columns wide.
    if lang == Lang::Go {
        opts.offset = 8;
    }
    indent_line(lang, &tree, &text, line, &opts)
}

#[track_caller]
fn col(lang: Lang, src: &str, want: usize) {
    assert_eq!(indent(lang, src), Indentation::Column(want), "{src}");
}

#[track_caller]
fn cycle(lang: Lang, src: &str, want: &[usize]) {
    assert_eq!(
        indent(lang, src),
        Indentation::Cycle(want.to_vec()),
        "{src}"
    );
}

#[test]
fn go_blank_lines() {
    // After an opening brace, and between statements.
    col(Lang::Go, "func f() {\n@\n}\n", 8);
    col(Lang::Go, "func f() {\n\tx()\n@\n\ty()\n}\n", 8);
    // At the end of a function that isn't closed yet.
    col(Lang::Go, "func f() {\n\tif x {\n\t\ty()\n@", 16);
    // After a case, for its statements; right after the switch's brace,
    // for a case.
    col(
        Lang::Go,
        "func f() {\n\tswitch x {\n\tcase 1:\n@\n\t}\n}\n",
        16,
    );
    col(Lang::Go, "func f() {\n\tswitch x {\n@\n\t}\n}\n", 8);
    col(
        Lang::Go,
        "func f() {\n\tswitch x {\n\tcase 1: // one\n@\n\tcase 2:\n\t}\n}\n",
        16,
    );
    // Continuing an expression that ends with an operator.
    col(Lang::Go, "func f() bool {\n\treturn a &&\n@\n}\n", 16);
    col(
        Lang::Go,
        "func f() bool {\n\treturn a &&\n\t\tb &&\n@\n}\n",
        16,
    );
    col(Lang::Go, "func f() {\n\tx.\n\t\tA().\n@\n}\n", 16);
    // Inside an argument list that isn't closed.
    col(Lang::Go, "func f() {\n\tfoo(a,\n@", 16);
}

#[test]
fn go_closing_lines() {
    col(
        Lang::Go,
        "func f() {\n\tif a ||\n\t\tb {\n\t\tc()\n@}\n}\n",
        8,
    );
    col(Lang::Go, "func f() {\n\tx := []int{\n\t\t1,\n@}\n}\n", 8);
}

#[test]
fn go_misindented_lines() {
    col(Lang::Go, "func f() {\nx()\n@y()\n}\n", 8);
    col(Lang::Go, "func f() {\n\t\t\t@x()\n}\n", 8);
}

#[test]
fn go_lines_in_the_middle_of_a_statement() {
    use Indentation::Keep;
    // What gofmt joins to the line before, or can't read, has no shape
    // of its own, and go-ts-mode has no rule for it: it stays where it
    // is (design §15.5).
    let keep = |src: &str| assert_eq!(indent(Lang::Go, src), Keep, "{src}");
    let stmt = |s: &str| format!("func f() {{\n\t{s}\n}}\n");
    keep("func\n@add(a, b int) int {\n}\n");
    keep("func add\n@(a, b int) int {\n}\n");
    keep("func (p *T)\n@Scale() {\n}\n");
    keep("func Map\n@[T any](x T) {\n}\n");
    keep("func add(a\n@int) {\n}\n");
    keep("const limit =\n@10\n");
    keep("var count int =\n@3\n");
    keep("var s\n@Shape\n");
    keep("var l List[\n@T]\n");
    keep("var m map\n@[string]int\n");
    keep("var m map[\n@string]int\n");
    keep(&stmt("if\n@a > 0 {\n\t}"));
    keep(&stmt("if a\n@> 0 {\n\t}"));
    keep(&stmt("for\n@i := 0; i < n; i++ {\n\t}"));
    keep(&stmt("for i := 0;\n@i < n; i++ {\n\t}"));
    keep(&stmt("for i := 0\n@; i < n; i++ {\n\t}"));
    keep(&stmt("for k, v :=\n@range m {\n\t}"));
    keep(&stmt("for k,\n@v := range m {\n\t}"));
    keep(&stmt("for k, v := range\n@m {\n\t}"));
    keep(&stmt("p := &Point{X:\n@1}"));
    keep(&stmt("q[\n@0]++"));
    keep(&stmt("z := q[1:\n@2]"));
    keep(&stmt("defer\n@g()"));
    keep(&stmt("go\n@g()"));
    keep(&stmt("ok := !\n@done"));
    keep(&stmt("p := &\n@Point{}"));
    keep(&stmt("x, y\n@= 1, 2"));
    // What gofmt keeps on a line of its own is a level in from the line
    // its statement or its list starts on.
    let go = |src: &str, want: usize| col(Lang::Go, src, want);
    go(&stmt("x := a +\n@b"), 16);
    go(&stmt("x := a + // why\n@b"), 16);
    go(&stmt("x := a +\n@// why\n\t\tb"), 16);
    go(&stmt("x =\n@1"), 16);
    go(&stmt("x :=\n@1"), 16);
    go(&stmt("x, y = 1,\n@2"), 16);
    go(&stmt("return a,\n@b"), 16);
    go(&stmt("x := T(\n@y)"), 16);
    go(&stmt("select {\n\tcase v :=\n@<-ch:\n\t}"), 16);
    go("func add(a,\n@b int) {\n}\n", 8);
    go("var g Pair[\n@int,\n\tstring,\n]\n", 8);
    go("var g Pair[\n\tint,\n@string,\n]\n", 8);
    go("type N interface {\n\tint |\n@string\n}\n", 16);
    go("var t pkg.\n@Type\n", 8);
    // The names after the first of a field or a spec line up with it
    // in a group, and are a level in after `var` or `const`.
    go("type T struct {\n\tX,\n@Y int\n}\n", 8);
    go("var (\n\tx,\n@y = 1, 2\n)\n", 8);
    go("const (\n\tx,\n@y = 1, 2\n)\n", 8);
    go("var p,\n@q = 1, 2\n", 8);
    go("const p,\n@q = 1, 2\n", 8);
    go(&stmt("var s,\n@t int"), 16);
}

#[test]
fn go_comments_in_switch() {
    let src = "func f() {\n\tswitch x {\n\tcase 1:\n\t\ta()\n@%s// c\n\tcase 2:\n\t}\n}\n";
    // Either column is gofmt-clean before a case; anything else goes with
    // the statements.
    col(Lang::Go, &src.replace("%s", "\t"), 8);
    col(Lang::Go, &src.replace("%s", "\t\t"), 16);
    col(Lang::Go, &src.replace("%s", "   "), 16);
}

#[test]
fn star_comments() {
    col(Lang::Go, "func f() {\n\t/*\n@* x\n\t */\n}\n", 9);
    // Without stars on the second line, the comment is left alone.
    assert_eq!(indent(Lang::Go, "/*\nx\n@*/\n"), Indentation::Keep);
}

#[test]
fn raw_strings_are_kept() {
    assert_eq!(
        indent(Lang::Go, "func f() {\n\tq := `\n@  select\n`\n}\n"),
        Indentation::Keep
    );
}

#[test]
fn rust_lines() {
    col(Lang::Rust, "fn f() {\n@\n}\n", 4);
    col(
        Lang::Rust,
        "fn f() {\n    match x {\n        A => 1,\n@\n    }\n}\n",
        8,
    );
    col(Lang::Rust, "fn f() {\n    let x = foo(\n@", 8);
    // A return type too long for the signature's line.
    col(
        Lang::Rust,
        "impl A {\n    fn f()\n    @-> u32 {\n        1\n    }\n}\n",
        4,
    );
    col(
        Lang::Rust,
        "fn f() {\n    let Some(x) = y\n        .z()\n    @else {\n        return;\n    };\n}\n",
        4,
    );
    col(
        Lang::Rust,
        "fn f() {\n    match x {\n        #[allow(unused)]\n        @A => 1,\n    }\n}\n",
        8,
    );
    // In a macro's token tree, method calls continue the line before.
    col(
        Lang::Rust,
        "fn f() {\n    assert!(\n        x\n            .y()\n@.z()\n    );\n}\n",
        12,
    );
    col(
        Lang::Rust,
        "fn f() {\n    assert!(\n        x\n@.y()\n    );\n}\n",
        12,
    );
    // ... and so do operators, guards and values after `=` or `:`, but not
    // an argument that starts with `&` or `|`.
    col(
        Lang::Rust,
        "fn f() {\n    assert!(matches!(\n        x,\n        A\n@| B\n    ));\n}\n",
        12,
    );
    col(
        Lang::Rust,
        "fn f() {\n    assert!(matches!(\n        x,\n        A(y)\n@if y > 0\n    ));\n}\n",
        12,
    );
    col(
        Lang::Rust,
        "fn f() {\n    select! {\n        _ = a => {\n            x =\n@y;\n        }\n    }\n}\n",
        16,
    );
    col(
        Lang::Rust,
        "fn f() {\n    assert_eq!(\n        a,\n@&b,\n    );\n}\n",
        8,
    );
    // A match arm's block after a guard on a line of its own.
    col(
        Lang::Rust,
        "fn f() {\n    match x {\n        A(y)\n            if y > 0 =>\n        @{\n            1\n        }\n    }\n}\n",
        8,
    );
}

#[test]
fn rust_lines_in_the_middle_of_a_statement() {
    use Indentation::Keep;
    // What rustfmt never starts a line with has no shape of its own,
    // and where rust-ts-mode has no rule for it either it stays where
    // it is (design §15.5).
    let keep = |src: &str| assert_eq!(indent(Lang::Rust, src), Keep, "{src}");
    let stmt = |s: &str| format!("fn f() {{\n    {s}\n}}\n");
    keep("fn\n@main() {}\n");
    keep("fn main\n@() {}\n");
    keep("pub\n@fn main() {}\n");
    keep("fn f(a\n@: i32) {}\n");
    keep("fn f(a:\n@i32) {}\n");
    keep("fn f(a: &\n@mut T) {}\n");
    keep("fn f() ->\n@i32 {}\n");
    keep("type P = Vec\n@<T>;\n");
    keep("use std\n@::fmt;\n");
    keep("use std::\n@fmt;\n");
    keep("use std::fmt\n@;\n");
    keep(&stmt("let v = vec\n@![1, 2, 3];"));
    keep(&stmt("let v = vec!\n@[1, 2, 3];"));
    keep(&stmt("g()\n@;"));
    keep(&stmt("g\n@();"));
    keep(&stmt("x = *\n@y;"));
    keep(&stmt("let c = |a|\n@a + 1;"));
    keep(&stmt("let t = (a\n@, b);"));
    keep(&stmt("match x {\n        A\n@=> 1,\n    }"));
    keep(&stmt("match x {\n        A => 1\n@,\n    }"));
    // What rustfmt does start a line with is a level in from the line
    // its statement or its list starts on.
    let rust = |src: &str, want: usize| col(Lang::Rust, src, want);
    rust("const X: u32 =\n@1;\n", 4);
    rust("static X: u32 =\n@1;\n", 4);
    rust("type P =\n@Vec<T>;\n", 4);
    rust("struct S {\n    a:\n@Vec<u8>,\n}\n", 8);
    rust("fn f()\nwhere\n@T: Copy,\n{\n}\n", 4);
    rust("impl<T> A\n@for B<T>\n{\n}\n", 4);
    rust("fn f<T: A\n@+ B>() {}\n", 4);
    rust(&stmt("x =\n@1;"), 8);
    rust(&stmt("x +=\n@1;"), 8);
    rust(&stmt("let t = (\n@a,\n        b,\n    );"), 8);
    rust(&stmt("let (\n        a,\n@_,\n    ) = t;"), 8);
    rust(&stmt("let t: (\n@A,\n        B,\n    ) = t;"), 8);
    rust(&stmt("let x = y\n@as u64;"), 8);
    rust(&stmt("let x = &buf\n@[1..2];"), 8);
    rust(&stmt("if let Some(x) = y\n@&& z\n    {\n    }"), 8);
    rust(&stmt("if let Some(x) =\n@y\n    {\n    }"), 8);
    rust(&stmt("for x in\n@y\n    {\n    }"), 8);
    rust(&stmt("match x {\n        A(y)\n@if y > 0 => 1,\n    }"), 12);
    rust(&stmt("match x {\n        A =>\n@g!(a),\n    }"), 12);
    rust(&stmt("let s = S {\n        a:\n@g(),\n    };"), 12);
    // A comment has a line anywhere, and so has what follows one.
    rust(&stmt("let c = |a|\n@// why\n        a;"), 8);
    rust(&stmt("let c = |a|\n        // why\n@a;"), 8);
}

#[test]
fn js_lines() {
    col(Lang::TypeScript, "const x = {\n@\n};\n", 2);
    col(
        Lang::TypeScript,
        "switch (x) {\n  case 1:\n    a();\n@\n}\n",
        4,
    );
    col(
        Lang::Tsx,
        "const x = (\n  <div>\n    <p />\n@</div>\n);\n",
        2,
    );
    // In a conditional's branch, dprint and Prettier differ: a line keeps
    // Prettier's column, and gets dprint's otherwise.
    let src = "const x = a\n  ? f({\n@%sb: 1,\n  })\n  : null;\n";
    col(Lang::TypeScript, &src.replace("%s", "      "), 6);
    col(Lang::TypeScript, &src.replace("%s", "    "), 4);
    col(Lang::TypeScript, &src.replace("%s", ""), 4);
    // `else` without braces, as Biome and Prettier leave it.
    col(Lang::TypeScript, "if (a) foo();\n@else bar();\n", 0);
    col(
        Lang::JavaScript,
        "function f() {\n  if (a)\n    foo();\n  @else\n    bar();\n}\n",
        2,
    );
    // A class's `extends` and `implements` on lines of their own are a
    // level in, and the `{` after them is at the class's column, as
    // Prettier has them.
    let src = "class A\n  extends B\n  implements C\n{\n  x = 1;\n}\n";
    col(
        Lang::TypeScript,
        &src.replacen("  extends", "@extends", 1),
        2,
    );
    col(
        Lang::TypeScript,
        &src.replacen("  implements", "@implements", 1),
        2,
    );
    col(Lang::TypeScript, &src.replacen("{", "@  {", 1), 0);
    col(Lang::TypeScript, &src.replacen("  x", "@x", 1), 2);
}

/// The indentation of line `line` of `src`, which may have an `@` in it.
fn indent_of_line(lang: Lang, src: &str, line: usize) -> Indentation {
    let tree = common::parse(lang, src);
    let text = Text::from_str(src);
    indent_line(lang, &tree, &text, line, &IndentOptions::new(lang, 8))
}

#[test]
fn js_lines_in_the_middle_of_a_statement() {
    use Indentation::{Column, Keep};
    use Lang::{JavaScript, TypeScript};
    // What no formatter starts a line with, and the modes have no rule
    // for, stays where it is (design §15.5).
    let keep = |lang: Lang, src: &str| assert_eq!(indent(lang, src), Keep, "{src}");
    for lang in [JavaScript, TypeScript] {
        keep(lang, "class A {\n  add\n@(a, b) {}\n}\n");
        keep(lang, "function\n@f(a) {}\n");
        keep(lang, "function f\n@(a) {}\n");
        keep(lang, "if (x) {\n  g\n@(a);\n}\n");
        keep(lang, "if (x) {\n  new G\n@(a);\n}\n");
        keep(lang, "if (x) {\n  o.k\n@[0];\n}\n");
        keep(lang, "import\n@a from \"b\";\n");
        keep(lang, "import { a }\n@from \"b\";\n");
        keep(lang, "import { a } from\n@\"b\";\n");
        keep(lang, "import a,\n@{ b } from \"c\";\n");
        keep(lang, "import *\n@as ns from \"b\";\n");
        keep(lang, "import * as\n@ns from \"b\";\n");
        keep(lang, "import a from\n@// from b\n\"b\";\n");
        // An `export` is like an `import`.
        keep(lang, "export\n@* from \"b\";\n");
        keep(lang, "export *\n@from \"b\";\n");
        keep(lang, "export * from\n@\"b\";\n");
        keep(lang, "export *\n@as ns from \"b\";\n");
        keep(lang, "export * as\n@ns from \"b\";\n");
        keep(lang, "export default\n@f;\n");
        keep(lang, "export default\n@function f() {}\n");
        // A tagged template's string is where a call's arguments are.
        keep(lang, "const s = tag\n@`a`;\n");
        keep(lang, "if (x) {\n  g(a.tag\n@`a`);\n}\n");
    }
    keep(TypeScript, "function f(a: number)\n@: number {}\n");
    keep(TypeScript, "function f(a: number):\n@number {}\n");
    keep(TypeScript, "function f<T>(a: T)\n@{\n}\n");
    keep(TypeScript, "class A {\n  add(a: number)\n@{\n  }\n}\n");
    keep(TypeScript, "interface A\n@{\n  a: string;\n}\n");
    keep(TypeScript, "enum E\n@{\n  A,\n}\n");
    keep(TypeScript, "let x:\n@string;\n");
    // The first name a declaration declares: js-ts-mode has no rule
    // for it, and typescript-ts-mode has it a level in.
    keep(JavaScript, "if (x) {\n  const\n@o = 1;\n}\n");
    col(TypeScript, "if (x) {\n  const\n@o = 1;\n}\n", 4);
    // A function's `{` is at its statement's column in JavaScript.
    col(JavaScript, "if (x) {\n  function f(a)\n@{\n  }\n}\n", 2);
    // Formatters put a leading semicolon at its statement's column
    // when it protects the expression that follows it. For a line
    // with just a semicolon follow the modes (design §15.5).
    for lang in [JavaScript, TypeScript] {
        col(lang, "if (x) {\n  const o = a\n@;[1, 2].forEach(g)\n}\n", 2);
        keep(lang, "if (x) {\n  g(a)\n@;\n}\n");
        keep(lang, "function f() {\n  return a\n@;\n}\n");
        keep(lang, "import { a } from \"b\"\n   @;\n");
        keep(lang, "export * from \"b\"\n   @;\n");
    }
    keep(JavaScript, "if (x) {\n  const o = a\n@;\n}\n");
    col(TypeScript, "if (x) {\n  const o = a\n@;\n}\n", 4);
    // What the formatters do start a line with is theirs: a
    // declaration's later names, a union's types after a `:`, and in
    // JavaScript, whose grammar has a method's decorators in the method,
    // a decorator and what follows one.
    col(JavaScript, "if (x) {\n  const a = 1,\n@b = 2;\n}\n", 6);
    col(TypeScript, "if (x) {\n  const a = 1,\n@b = 2;\n}\n", 4);
    col(
        TypeScript,
        "if (x) {\n  let y:\n@| \"a\"\n    | \"b\";\n}\n",
        4,
    );
    let src = "class A {\n    @a\n        @b\n    static m() {}\n}\n";
    assert_eq!(indent_of_line(JavaScript, src, 2), Column(4));
    let src = "class A {\n    @a\n        m() {}\n}\n";
    assert_eq!(indent_of_line(JavaScript, src, 2), Column(4));
    // After two decorators too, in either grammar.
    let src = "class A {\n    @a\n    @b\n        m() {}\n}\n";
    assert_eq!(indent_of_line(JavaScript, src, 3), Column(4));
    let src = "class A {\n  @a\n  @b\n        m() {}\n}\n";
    assert_eq!(indent_of_line(TypeScript, src, 3), Column(2));
    let src = "@a\n@b\n    class A {}\n";
    assert_eq!(indent_of_line(JavaScript, src, 2), Column(0));
    assert_eq!(indent_of_line(TypeScript, src, 2), Column(0));
    // And so does the `export` of a class after its decorators, which
    // is no line to leave where it is.
    let src = "@a\n    export class A {}\n";
    assert_eq!(indent_of_line(JavaScript, src, 1), Column(0));
    assert_eq!(indent_of_line(TypeScript, src, 1), Column(0));
}

#[test]
fn c_lines() {
    col(Lang::C, "int\nf (void)\n{\n@\n}\n", 2);
    col(
        Lang::C,
        "int\nf (void)\n{\n  if (x)\n    {\n@\n    }\n}\n",
        6,
    );
    col(Lang::C, "int\nf (void)\n{\n  foo (a,\n@", 7);
    col(Lang::C, "int\nf (void)\n{\n  x = 1;\n@#ifdef A\n}\n", 0);
    // A header whose body is still to come: a blank line after it lines
    // up with it, as in c-ts-mode, and the body's brace, which the
    // parser pairs with the function's, goes a level in once typed.
    col(Lang::C, "int\nf (void)\n{\n  if (x)\n@\n}\n", 2);
    col(Lang::C, "int\nf (void)\n{\n  if (x)\n@{\n}\n", 4);
}

#[test]
fn json_lines() {
    col(Lang::Json, "{\n  \"a\": [\n@\n  ]\n}\n", 4);
    col(Lang::Json, "{\n  \"a\": [\n    1\n@]\n}\n", 2);
}

#[test]
fn shell_lines() {
    col(Lang::Bash, "if x; then\n@\nfi\n", 4);
    col(Lang::Bash, "if x; then\n    y\n@else\n    z\nfi\n", 0);
    col(Lang::Bash, "for f in a b; do\n    y\n@done\n", 0);
    col(Lang::Bash, "while x\n@do\n    y\ndone\n", 0);
    // The body of a `for` whose header spans lines is indented from the
    // `for`.
    col(
        Lang::Bash,
        "for f in \\\n    a \\\n    b; do\n@echo\ndone\n",
        4,
    );
    // Continuations nest.
    col(Lang::Bash, "a ||\n    b \\\n@-c\n", 8);
    col(Lang::Bash, "foo \\\n    --bar \\\n@", 4);
    col(Lang::Bash, "foo \\\n@", 4);
    // An arithmetic command is a statement, not a brace group.
    col(Lang::Bash, "if x; then\n@((n += 1))\nfi\n", 4);
    col(
        Lang::Bash,
        "if x; then\n    ((n += 1))\n@else\n    y\nfi\n",
        0,
    );
    // Case items may line up with `case` (shfmt) or be indented (sh-mode).
    let src = "case x in\n%sa)\n    y\n    ;;\nesac\n";
    col(Lang::Bash, &src.replace("%s", "@"), 0);
    col(Lang::Bash, &src.replace("%s", "@    "), 4);
    col(Lang::Bash, &src.replace("%s", "@  "), 4);
}

#[test]
fn generic_lines() {
    col(
        Lang::Proto,
        "service S {\n  rpc R(A)\n@returns (B);\n}\n",
        6,
    );
    col(Lang::Proto, "message M {\n@\n}\n", 2);
    col(Lang::Toml, "a = [\n  1,\n@\n]\n", 2);
    col(Lang::Toml, "[t]\n@x = 1\n", 0);
    col(Lang::Terraform, "a \"b\" {\n  c = [\n@\n  ]\n}\n", 4);
    col(Lang::Hcl, "a {\n  b = 1\n@}\n", 0);
}

#[test]
fn makefile_lines() {
    let tab = |src: &str| assert_eq!(indent(Lang::Make, src), Indentation::Tab, "{src}");
    tab("all: x\n@\n");
    tab("all: x\n\techo\n@\n");
    tab("all: x\n@\techo\n");
    col(Lang::Make, "all: x\n\techo\n\n@\n", 0);
    col(Lang::Make, "A = a \\\n@b\n", 8);
}

#[test]
fn python_cycles() {
    // The lists python-mode cycles through (the oracle Emacs).
    cycle(Lang::Python, "def f():\n@\n", &[4, 0]);
    cycle(Lang::Python, "def f():\n    x = 1\n@\n", &[4, 0]);
    cycle(
        Lang::Python,
        "def f():\n    if x:\n        return 1\n@\n",
        &[4, 0],
    );
    cycle(
        Lang::Python,
        "def f():\n    if x:\n        y = 1\n@\n",
        &[8, 4, 0],
    );
    cycle(
        Lang::Python,
        "def f():\n    if x:\n        y = 1\n@else:\n",
        &[4],
    );
    cycle(
        Lang::Python,
        "if a:\n    if b:\n        x = 1\n    else:\n        y = 2\n@else:\n",
        &[0],
    );
    cycle(
        Lang::Python,
        "def f():\n    if x:\n        y = 1\n    # c\n@\n",
        &[4, 0],
    );
    cycle(Lang::Python, "x = foo(\n@\n", &[4]);
    cycle(Lang::Python, "x = foo(a,\n@\n", &[8, 4]);
    cycle(Lang::Python, "def add(a, b\n@):\n    pass\n", &[8, 4, 0]);
    cycle(Lang::Python, "x = [\n    1,\n@]\n", &[0]);
    cycle(
        Lang::Python,
        "try:\n    x\nexcept E:\n    y\n@finally:\n",
        &[0],
    );
    cycle(Lang::Python, "for x in y:\n    pass\n@\n", &[0]);
    // A body emptied in the middle of a function.
    cycle(
        Lang::Python,
        "def f():\n    if x:\n@\n    y = 1\n",
        &[8, 4, 0],
    );
    assert_eq!(
        indent(
            Lang::Python,
            "def f():\n    \"\"\"Doc\n@    string.\"\"\"\n"
        ),
        Indentation::Keep
    );
}

#[test]
fn yaml_indents_relatively() {
    // yaml-ts-mode's indentation is `indent-relative`'s.
    assert_eq!(indent(Lang::Yaml, "a:\n@\n"), Indentation::Relative);
    assert_eq!(
        indent(Lang::Yaml, "a:\n  - b: 1\n@\n"),
        Indentation::Relative
    );
}

#[test]
fn starlark_cycles() {
    cycle(Lang::Starlark, "cc_library(\n@\n)\n", &[4]);
    cycle(
        Lang::Starlark,
        "cc_library(\n    srcs = [\n@\n    ],\n)\n",
        &[8],
    );
    cycle(Lang::Starlark, "def f():\n@\n", &[4, 0]);
}

#[test]
fn python_dedenters() {
    // A colon ending a dedenter's line reindents it (python-mode's
    // electric colon); other lines and other colons don't.
    let src = "if x:\n    y\n    else:\n";
    let text = Text::from_str(src);
    let after = src.find("else:").unwrap() + "else:".len();
    assert!(electric(Lang::Python, &text, after, ':'));
    assert!(!electric(
        Lang::Python,
        &text,
        src.find("x:").unwrap() + 2,
        ':'
    ));
    let text2 = Text::from_str("if x:\n    y\nelsewhere = {a::\n");
    assert!(!electric(Lang::Python, &text2, text2.len() - 1, ':'));
    assert!(electric(Lang::Rust, &text, after, '}') && !electric(Lang::Rust, &text, after, ']'));
    // The block an `else` closes is the deepest one not indented more.
    let src = "for a in b:\n    if x:\n        y\n    else:\n        z\nelse:\n";
    let tree = common::parse(Lang::Python, src);
    let text = Text::from_str(src);
    let opts = IndentOptions::new(Lang::Python, 8);
    assert_eq!(closed_block(&tree, &text, 3, &opts), src.find("if x"));
    assert_eq!(closed_block(&tree, &text, 5, &opts), Some(0));
    assert_eq!(closed_block(&tree, &text, 2, &opts), None);
}

#[test]
fn vendored_languages() {
    // Justfiles: one level in after a header, lined up with the recipe's
    // line before, and the recipe's own indentation kept.
    col(Lang::Just, "build:\n@\n", 4);
    col(Lang::Just, "build target: deps\n    a\n@\n", 4);
    col(
        Lang::Just,
        "test:\n    #!/usr/bin/env bash\n    if x; then\n        y\n@\n",
        8,
    );
    assert_eq!(
        indent(Lang::Just, "test:\n    #!/usr/bin/env bash\n@        y\n"),
        Indentation::Keep
    );
    col(Lang::Just, "build:\n    a\n@version := \"1\"\n", 0);
    // go.mod: a block's lines are a level in, with a tab per level.
    col(Lang::GoMod, "module m\n\nrequire (\n@\n)\n", 8);
    col(Lang::GoMod, "require (\n\ta v1.0.0\n@)\n", 0);
    // go.work: use, replace, and godebug blocks indent by one tab.
    col(Lang::GoWork, "go 1.24\n\nuse (\n@\n)\n", 8);
    col(Lang::GoWork, "use (\n\t./app\n@)\n", 0);
    col(Lang::GoWork, "replace (\n@example.com/a => ../a\n)\n", 8);
    col(Lang::GoWork, "godebug (\n@panicnil=1\n)\n", 8);
    col(Lang::GoWork, "use (\n\t./app\n)\n@replace a => b\n", 0);
    // Dockerfiles: a continued line is a level in, and stays there.
    col(Lang::Dockerfile, "RUN a && \\\n@\n", 4);
    col(Lang::Dockerfile, "RUN a && \\\n    b && \\\n@\n", 4);
    col(Lang::Dockerfile, "RUN a && \\\n    b\n@\n", 0);
    assert_eq!(
        indent(Lang::Dockerfile, "RUN <<EOF\n  keep\n@  this\nEOF\n"),
        Indentation::Keep
    );
    // Protocol Buffers' text format: a message's fields and a list's
    // items are a level in, whichever brackets the message has.
    col(Lang::TextProto, "a {\n@\n}\n", 2);
    col(Lang::TextProto, "a {\n  b: 1\n@c: 2\n}\n", 2);
    col(Lang::TextProto, "a {\n  b {\n@c: 2\n  }\n}\n", 4);
    col(Lang::TextProto, "a {\n  b: 1\n@  }\n", 0);
    col(Lang::TextProto, "a <\n@b: 1\n>\n", 2);
    col(Lang::TextProto, "a <\n  b: 1\n@  >\n", 0);
    col(Lang::TextProto, "a: [\n@1,\n  2\n]\n", 2);
    col(Lang::TextProto, "a: [\n  1\n@  ]\n", 0);
    col(Lang::TextProto, "a: [\n  {\n@b: 1\n  }\n]\n", 4);
    col(Lang::TextProto, "a { b: 1 }\n@  c: 2\n", 0);
    // Before the message is closed, and on a blank line after a field.
    col(Lang::TextProto, "a {\n  b {\n@", 4);
    col(Lang::TextProto, "a {\n  b: 1\n@\n", 2);
    // A string that continues the one before it.
    col(Lang::TextProto, "a {\n  b: \"x\"\n@\"y\"\n}\n", 4);
    col(Lang::TextProto, "a {\n  b:\n@\"x\"\n}\n", 4);
    col(Lang::TextProto, "a {\n  b:\n    \"x\"\n@\"y\"\n}\n", 4);
    col(Lang::TextProto, "a {\n  b: \"x\"\n    \"y\"\n@c: 1\n}\n", 2);
}

#[test]
fn query_lines() {
    // `%` marks the line here, as captures start with `@`.
    #[track_caller]
    fn col(src: &str, want: usize) {
        let line = src.lines().position(|l| l.contains('%')).unwrap();
        let src = src.replacen('%', "", 1);
        let tree = common::parse(Lang::Query, &src);
        let text = Text::from_str(&src);
        let opts = IndentOptions::new(Lang::Query, 8);
        assert_eq!(
            indent_line(Lang::Query, &tree, &text, line, &opts),
            Indentation::Column(want),
            "{src}"
        );
    }
    // What a node holds is a level in from its bracket, wherever that is.
    col("(pair\n%key: (_))\n", 2);
    col("(a\n  left: (b\n%object: (c)))\n", 10);
    col("(a\n  left: (b\n          object: (c))\n%right: (d))\n", 2);
    // What a group holds lines up with its first pattern.
    col("((identifier) @x\n%(#eq? @x \"y\"))\n", 1);
    col(
        "((call\n%function: (identifier) @f)\n (#eq? @f \"g\"))\n",
        3,
    );
    // A predicate's parameters, a list's items and its closing bracket.
    col("((a) @x\n (#any-of? @x\n%\"b\" \"c\"))\n", 3);
    col("[\n%\"a\"\n  \"b\"\n] @k\n", 2);
    col("[\n  \"a\"\n%  ] @k\n", 0);
    col("(a\n  [(b) (c)]\n%@x)\n", 4);
    col("(a\n  (b)\n%  )\n", 0);
    // Comments go with the patterns around them.
    col("(a\n%;; why\n  (b))\n", 2);
    col("(a (b))\n%  ;; next\n(c)\n", 0);
    // Blank lines, in a pattern that isn't closed yet too.
    col("(a\n%\n  (b))\n", 2);
    col("(a\n  (b\n%", 4);
    col("((a\n   (b)) @x\n%", 1);
    col("((a) @x\n (#eq? @x\n%", 3);
    col("(a\n  [\n    (b)+\n%", 4);
    col("(a\n  [\n    (b)\n%]", 2);
    col("(a) @x\n%\n", 0);
}

#[test]
fn zig_lines() {
    // `%` marks the line here, as builtins start with `@`.
    #[track_caller]
    fn col(src: &str, want: usize) {
        let line = src.lines().position(|l| l.contains('%')).unwrap();
        let src = src.replacen('%', "", 1);
        let tree = common::parse(Lang::Zig, &src);
        let text = Text::from_str(&src);
        let opts = IndentOptions::new(Lang::Zig, 8);
        assert_eq!(
            indent_line(Lang::Zig, &tree, &text, line, &opts),
            Indentation::Column(want),
            "{src}"
        );
    }
    // Blank lines: in a block, between statements, among a container's
    // fields, in a list, and at the top of the file.
    col("fn f() void {\n%\n}\n", 4);
    col("fn f() void {\n    a();\n%\n    b();\n}\n", 4);
    col("const S = struct {\n    a: u32,\n%\n};\n", 4);
    col("fn f() void {\n    g(.{\n%\n    });\n}\n", 8);
    col("const a = 1;\n%\nconst b = 2;\n", 0);
    // In a function that isn't closed yet, the brackets decide.
    col("fn f() void {\n    if (x) {\n        y();\n%", 8);
    // Comments go with the statements, before a closing brace too.
    col("fn f() void {\n    a();\n%// c\n}\n", 4);
    col("const S = struct {\n%/// A field.\n    a: u32,\n};\n", 4);
    // A list that starts on an operator's line is a level in from the
    // statement, not from that line, and closes at the statement's.
    let wrapped = "fn f() void {\n    p(\"a\" ++\n        \"b\", .{\n        x,\n    });\n}\n";
    col(&wrapped.replacen("        \"b\"", "%\"b\"", 1), 8);
    col(&wrapped.replacen("        x,", "%x,", 1), 8);
    col(&wrapped.replacen("    });", "%});", 1), 4);
    // An error further up the file doesn't change that.
    col(
        &format!(
            "const a = ;\n\n{}",
            wrapped.replacen("        x,", "%x,", 1)
        ),
        8,
    );
    // After `=`, a level in, and an operator's lines there no further.
    col("fn f() void {\n    const x =\n%a + b;\n}\n", 8);
    col("const x =\n    a +\n%b;\n", 4);
    col("const x = a +\n%b;\n", 4);
    // A multiline string's lines line up, and what follows it is a
    // level out.
    col("const s =\n%\\\\a\n    \\\\b\n;\n", 4);
    col("const s =\n    \\\\a\n%\\\\b\n;\n", 4);
    col("const s =\n    \\\\a\n    \\\\b\n%;\n", 0);
    col("fn f() void {\n    p(\n        \\\\a\n%, .{x});\n}\n", 4);
    // But not a field's value in an initializer.
    col(
        "const o = .{\n    .a =\n%\\\\a\n    ,\n    .b = 1,\n};\n",
        4,
    );
    col(
        "const o = .{\n    .a =\n    \\\\a\n    ,\n%.b = 1,\n};\n",
        4,
    );
    // A switch's cases, and a case's values on lines of their own.
    col("fn f() void {\n    switch (x) {\n%.a => {},\n    }\n}\n", 8);
    col(
        "fn f() void {\n    switch (x) {\n        .a,\n%.b,\n        => {},\n    }\n}\n",
        8,
    );
    col(
        "fn f() void {\n    switch (x) {\n        .a,\n        .b,\n%=> {},\n    }\n}\n",
        8,
    );
    // A chain of calls is a level in, once.
    col(
        "fn f() void {\n    const x = a\n%.b()\n        .c();\n}\n",
        8,
    );
    col(
        "fn f() void {\n    const x = a\n        .b()\n%.c();\n}\n",
        8,
    );
    // `else` lines up with the statement its `if` is in, and a body on
    // a line of its own is a level in.
    let branches = "fn f() void {\n    const x = if (c)\n        1\n    else\n        2;\n}\n";
    col(&branches.replacen("        1", "%1", 1), 8);
    col(&branches.replacen("    else", "%else", 1), 4);
    col(&branches.replacen("        2", "%2", 1), 8);
    col("fn f() void {\n    if (c)\n%return;\n    g();\n}\n", 8);
    col("fn f() void {\n    if (c)\n        return;\n%g();\n}\n", 4);
    // A body's brace on a line of its own, after a condition that
    // spans lines.
    let cond = "fn f() void {\n    if (a or\n        b)\n    {\n        c();\n    }\n}\n";
    col(&cond.replacen("        b)", "%b)", 1), 8);
    col(&cond.replacen("    {", "%{", 1), 4);
    col(&cond.replacen("        c();", "%c();", 1), 8);
    col(&cond.replacen("    }\n}", "%}\n}", 1), 4);
    // A `for`'s inputs and captures on lines of their own.
    let each = "fn f() void {\n    for (\n        a,\n        b,\n    ) |\n        x,\n        y,\n    | {\n        g(x, y);\n    }\n}\n";
    col(&each.replacen("        b,", "%b,", 1), 8);
    col(&each.replacen("    ) |", "%) |", 1), 4);
    col(&each.replacen("        y,", "%y,", 1), 8);
    col(&each.replacen("    | {", "%| {", 1), 4);
    col(&each.replacen("        g(x, y);", "%g(x, y);", 1), 8);
    // A `*.zon` file is one value.
    col(".{\n    .name = .x,\n%.version = \"0\",\n}\n", 4);
    col(".{\n    .dependencies = .{\n%\n    },\n}\n", 8);
    col(".{\n    .name = .x,\n%}\n", 0);
}

/// CMake, each column as the oracle Emacs's cmake-ts-mode gives it, and
/// `Keep` where its rules don't reach the line.
#[test]
fn cmake_lines() {
    let keep = |src: &str| assert_eq!(indent(Lang::Cmake, src), Indentation::Keep, "{src}");
    // A block's commands, blank lines and comments are a level in.
    col(Lang::Cmake, "if(A)\n@set(X 1)\nendif()\n", 2);
    col(Lang::Cmake, "if(A)\n@\nendif()\n", 2);
    col(Lang::Cmake, "if(A)\n  set(X 1)\n@# c\nendif()\n", 2);
    col(
        Lang::Cmake,
        "if(A)\n  if(B)\n@set(X 1)\n  endif()\nendif()\n",
        4,
    );
    // What ends a block, or starts its next part, lines up with it.
    col(Lang::Cmake, "if(A)\n  set(X 1)\n@  else()\nendif()\n", 0);
    col(Lang::Cmake, "if(A)\n  if(B)\n@endif()\nendif()\n", 2);
    col(Lang::Cmake, "foreach(f a)\n@  endforeach()\n", 0);
    // A command's arguments on lines of their own, a comment among
    // them, and the parenthesis that closes them.
    col(Lang::Cmake, "set(X\n@a.c\n)\n", 2);
    col(Lang::Cmake, "if(A)\n  set(X\n@a.c)\nendif()\n", 4);
    col(Lang::Cmake, "set(X\n  a.c\n@# c\n)\n", 2);
    col(Lang::Cmake, "set(X\n  a.c\n@  )\n", 0);
    col(Lang::Cmake, "if(A AND\n@B)\nendif()\n", 2);
    col(Lang::Cmake, "set(X\n@\n)\n", 2);
    // Before the parenthesis is closed, the brackets decide.
    col(Lang::Cmake, "if(A)\n  set(X\n@", 4);
    // A comment that starts an if, a foreach or a function is a level
    // in, and so is a blank line before it.
    col(Lang::Cmake, "if(A)\n@# c\n  set(X 1)\nendif()\n", 2);
    col(Lang::Cmake, "function(f)\n@# c\nendfunction()\n", 2);
    col(Lang::Cmake, "if(A)\n@\n  # c\nendif()\n", 2);
    // cmake-ts-mode's rules don't reach one that starts a while, a
    // macro or a block,
    keep("while(A)\n@      # c\n  set(X 1)\nendwhile()\n");
    keep("macro(m)\n@# c\nendmacro()\n");
    keep("block()\n@    # c\nendblock()\n");
    // nor a command, a comment or a blank line outside any block,
    keep("@   set(X 1)\n");
    keep("set(X 1)\n@   # c\n");
    keep("set(X 1)\n@\n");
    // nor an argument with text before a variable or an escape,
    keep("set(X\n@      -D${Y}\n)\n");
    keep("set(X\n@a\\;b\n)\n");
    col(Lang::Cmake, "set(X\n@${Y}\n)\n", 2);
    // and the lines of a quoted or bracket argument, and of a bracket
    // comment, are their text.
    keep("set(X \"a\n@      b\")\n");
    keep("set(X [[a\n@b]])\n");
    keep("#[[ a\n@      b ]]\n");
}

/// Lua, each column as the oracle Emacs's lua-ts-mode gives it, and
/// what noel does where the mode does nothing or signals an error.
#[test]
fn lua_lines() {
    let lua = |src: &str, want: usize| col(Lang::Lua, src, want);
    // What a function, a loop or an `if` holds is a level in, a blank
    // line too, and what closes it or starts its next part lines up
    // with it.
    lua("function f()\n@x = 1\nend\n", 4);
    lua("function f()\n@\nend\n", 4);
    lua("function f()\n    x = 1\n@    end\n", 0);
    lua("for i = 1, 2 do\n@f(i)\nend\n", 4);
    lua("while a do\n@\nend\n", 4);
    lua("repeat\n@f()\nuntil a\n", 4);
    lua("repeat\n    f()\n@    until a\n", 0);
    lua("do\n@local x = 1\nend\n", 4);
    lua(
        "if a then\n    b()\n@    elseif c then\n    d()\nelse\n    e()\nend\n",
        0,
    );
    lua(
        "if a then\n    b()\nelseif c then\n    d()\n@    else\n    e()\nend\n",
        0,
    );
    lua("if a then\n    b()\nelse\n@e()\nend\n", 4);
    lua("local h = function()\n@return 1\nend\n", 4);
    // A block's statements after its first line up with that one,
    // wherever it is, and a blank line among them goes a level in.
    lua("function f()\n  a()\n@b()\nend\n", 2);
    lua("function f()\n    x = 1\n@\nend\n", 4);
    // Nothing outside every statement is indented.
    lua("x = 1\n@\ny = 2\n", 0);
    // What a function that is an argument, or in parentheses, holds is
    // a level in from its `function`, and its `end` lines up with it.
    lua("f(function()\n@x()\nend)\n", 6);
    lua("f(function()\n      x()\n@end)\n", 2);
    lua("local v = (function()\n@return 1\nend)()\n", 15);
    // A table's first field on a line of its own is a level in, the
    // rest line up with the first, and the brace closes it.
    lua("t = {\n@a = 1,\n}\n", 4);
    lua("t = {\n    a = 1,\n@b = 2,\n}\n", 4);
    lua("t = {\n    a = 1,\n@    }\n", 0);
    lua("t = { a = 1,\n@b = 2 }\n", 6);
    lua("local t = {\n    1,\n@\n}\n", 4);
    // A table that is the last of several arguments is indented from
    // the call's line, and one before the last from its own brace.
    lua("g(1, {\n@a = 1,\n})\n", 4);
    lua("g(1, {\n    a = 1,\n@    })\n", 0);
    lua("g({\n@a = 1,\n}, 2)\n", 6);
    lua("g({\n      a = 1,\n@}, 2)\n", 2);
    // Arguments and parameters: the first on a line of its own a level
    // in, the others lined up with the one before or with the first.
    lua("f(\n@a,\nb)\n", 4);
    lua("f(\n    a,\n@b)\n", 4);
    lua("f(a,\n@b)\n", 2);
    lua("f(\n    a\n@    )\n", 0);
    lua("function f(\n@a,\nb)\nend\n", 4);
    lua("function M.f(a,\n@b)\nend\n", 13);
    // One that starts with `a.b` lines up with the call: the mode's
    // rule for `do` takes every kind with those letters in its name.
    lua("f(\n    a,\n@    b.c\n)\n", 0);
    // A line that continues an expression is a level in from where
    // its statement starts.
    lua("local x = a +\n@b\n", 4);
    lua("local x =\n@a\n", 4);
    lua("x = a +\n@b\n", 4);
    lua("if a and\n@b then\nend\n", 4);
    lua("return a ..\n@b\n", 4);
    lua("x = y\n@:z()\n", 4);
    // A comment outside every statement stays where it is, and so do
    // the first line of a long comment and the later lines of one and
    // of a long string; one in a block goes with its statements.
    lua("@   -- c\nx = 1\n", 3);
    lua("@      --[[ a\nb ]]\nx = 1\n", 6);
    lua("--[[ a\n@   b ]]\nx = 1\n", 3);
    lua("s = [[\n@   a\n]]\n", 3);
    lua("s = [[\n   a\n@     ]]\n", 5);
    lua("function f()\n@-- c\n    x = 1\nend\n", 4);
    // A line that starts with `end` goes a level out for each `end` on
    // it after the first, one in a comment too. Left of column 0 is an
    // error in Emacs.
    lua(
        "for i = 1, 2 do\n    for j = 1, 2 do\n        f()\n@        end end\n",
        0,
    );
    lua(
        "function f()\n    if x then\n        y()\n@        end -- the end\nend\n",
        0,
    );
    assert_eq!(
        indent(Lang::Lua, "if x then\n    y()\n@end -- the end\n"),
        Indentation::Error("Wrong type argument: wholenump, -4".to_string())
    );
    // On a blank line after an argument that continues, c-ts-common's
    // rule signals an error in Emacs; noel lines the line up with the
    // argument before it that starts a line.
    lua("r(\n    \"a\" ..\n        \"b\",\n@\n    {d=5}\n)\n", 4);

    // A block being typed, with no `end` yet, is an error to the
    // grammar, where lua-ts-mode indents nothing: the line goes by the
    // keyword or bracket open around it.
    lua("function f()\n@", 4);
    lua("function f()\n@-- c\n", 4);
    lua("function f()\n    if x then\n@", 8);
    lua("function f()\n    if x then\n        y()\n@        else", 4);
    lua("if a then\n    b()\nelse\n@", 4);
    lua("for i = 1, 2 do\n@", 4);
    lua("repeat\n@", 4);
    lua("repeat\n    x()\n@    until", 0);
    lua("local t = {\n@", 4);
    lua("local t = {\n    f = function()\n@", 8);
    lua(
        "local t = {\n    f = function()\n        g()\n@        end",
        4,
    );
    // The parser closes some of these itself, with an `end` the text
    // doesn't have: the line after is in the block all the same.
    lua(
        "local t = {\n    a = 1,\n    f = function()\n        return 2\n@",
        8,
    );
    lua("function f()\n    return 1\n@", 4);
    lua("function f()\n    return 1\n@    -- c", 4);
    // What follows a bracket on its line is what the rest lines up
    // with, and a function straight after `(` indents from itself.
    lua("foo(a,\n@", 4);
    lua("foo(function()\n@", 8);
    lua("foo(function()\n        g()\n@        end", 4);
    // With everything closed again, the tree decides.
    lua("function f()\n    if x then\n        y()\n    end\n@", 4);
}

/// C#, each column as the oracle Emacs's csharp-ts-mode gives it, and
/// `Keep` where its rules don't reach the line.
#[test]
fn csharp_lines() {
    let cs = |src: &str, want: usize| col(Lang::CSharp, src, want);
    let keep = |src: &str| assert_eq!(indent(Lang::CSharp, src), Indentation::Keep, "{src}");
    // What a namespace's, a class's and a method's braces hold is a
    // level in, a blank line too, and the braces line up with it.
    cs("class A\n{\n@int x;\n}\n", 4);
    cs("class A\n{\n@\n}\n", 4);
    cs("class A\n{\n    int x;\n@    }\n", 0);
    cs("namespace N\n{\n@class A { }\n}\n", 4);
    cs("class A\n{\n    void F()\n@{\n    }\n}\n", 4);
    cs("class A\n{\n    void F()\n    {\n@G();\n    }\n}\n", 8);
    cs("class A\n{\n    void F()\n    {\n@\n    }\n}\n", 8);
    cs("enum E\n{\n@A,\n    B,\n}\n", 4);
    // An `if`'s statement is a level in; its braces and its `else`
    // line up with it, and so do a `while`'s, a `using`'s and a
    // `lock`'s braces.
    cs(
        "class A\n{\n    void F()\n    {\n        if (a)\n@G();\n    }\n}\n",
        12,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        if (a)\n@{\n        }\n    }\n}\n",
        8,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        if (a) { }\n@else { }\n    }\n}\n",
        8,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        while (a)\n@{\n        }\n    }\n}\n",
        8,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        using (var r = G())\n@{\n        }\n    }\n}\n",
        8,
    );
    // Arguments on lines of their own are a level in from the call's
    // line, and the parenthesis that closes them lines up with it.
    cs(
        "class A\n{\n    void F()\n    {\n        G(\n@a,\n            b);\n    }\n}\n",
        12,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        G(\n            a\n@);\n    }\n}\n",
        8,
    );
    // What follows `=`, a member access and a conditional's parts are a
    // level in; what follows an operator lines up with its expression.
    cs(
        "class A\n{\n    void F()\n    {\n        var x =\n@1;\n    }\n}\n",
        12,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        var y = a +\n@b;\n    }\n}\n",
        16,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        var z = a\n@.B()\n            .C();\n    }\n}\n",
        12,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        var q = x\n@? 1\n            : 2;\n    }\n}\n",
        12,
    );
    // An initializer's braces line up with the `new`, and what it
    // holds is a level in; so with a lambda's block and a switch
    // expression's arms.
    cs(
        "class A\n{\n    void F()\n    {\n        var t = new T\n@{\n            X = 1,\n        };\n    }\n}\n",
        8,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        var t = new T\n        {\n@X = 1,\n        };\n    }\n}\n",
        12,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        Action a = () =>\n@{\n        };\n    }\n}\n",
        8,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        var s = x switch\n        {\n@1 => 2,\n        };\n    }\n}\n",
        12,
    );
    // A switch's sections are a level in, and their statements another.
    cs(
        "class A\n{\n    void F()\n    {\n        switch (x)\n        {\n@case 1:\n                break;\n        }\n    }\n}\n",
        12,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        switch (x)\n        {\n            case 1:\n@break;\n        }\n    }\n}\n",
        16,
    );
    // A `try`'s braces and its `catch` line up with it.
    cs(
        "class A\n{\n    void F()\n    {\n        try\n@{\n        }\n        catch (E e)\n        {\n        }\n    }\n}\n",
        8,
    );
    cs(
        "class A\n{\n    void F()\n    {\n        try\n        {\n        }\n@catch (E e)\n        {\n        }\n    }\n}\n",
        8,
    );
    // A constructor's initializer lines up with it.
    cs("class A\n{\n    A()\n@: base()\n    {\n    }\n}\n", 4);
    // A block comment's `*` lines go under its first star, and its
    // other lines after the prefix of the line before.
    cs("class A\n{\n    /* a\n@* b\n     */\n    int x;\n}\n", 5);
    cs("class A\n{\n    /* a\n@b */\n    int x;\n}\n", 4);
    // The preprocessor's lines are indented as the code around them,
    // and what a `#if` holds lines up with it.
    cs(
        "class A\n{\n    void F()\n    {\n@#if X\n        G();\n#endif\n    }\n}\n",
        8,
    );
    cs(
        "class A\n{\n    void F()\n    {\n#if X\n@G();\n#endif\n    }\n}\n",
        0,
    );
    // Nothing outside every declaration is indented, a comment
    // neither: the line keeps the first line's indentation.
    cs("@   // c\nclass A { }\n", 3);
    cs("[Attr]\n@class A\n{\n}\n", 0);
    // The mode's rules don't reach a parameter after the first on a
    // line of its own, the braces of a `foreach`'s, a `catch`'s and a
    // `lock`'s block, a property's accessors, or a base on a line of
    // its own,
    keep("class A\n{\n    void F(int a,\n@int b)\n    {\n    }\n}\n");
    keep(
        "class A\n{\n    void F()\n    {\n        foreach (var x in xs)\n@{\n        }\n    }\n}\n",
    );
    keep(
        "class A\n{\n    void F()\n    {\n        try\n        {\n        }\n        catch (E e)\n@{\n        }\n    }\n}\n",
    );
    keep("class A\n{\n    void F()\n    {\n        lock (m)\n@{\n        }\n    }\n}\n");
    keep("class A\n{\n    int P\n    {\n@get { return 1; }\n    }\n}\n");
    keep("class A :\n@B\n{\n}\n");
    // though what such a block holds is a level in from its brace,
    cs(
        "class A\n{\n    void F()\n    {\n        foreach (var x in xs)\n        {\n@G(x);\n        }\n    }\n}\n",
        12,
    );
    // nor the lines of a raw string.
    keep("class A\n{\n    string s = \"\"\"\n@   b\n        \"\"\";\n}\n");
    // In code that doesn't parse, the brackets around the line decide.
    cs("class A\n{\n    void F()\n    {\n        G(a,\n@", 12);
    cs("class A\n{\n    void F()\n    {\n@", 8);
}

#[test]
fn web_lines() {
    // `%` marks the line here, as CSS at-rules start with `@`.
    #[track_caller]
    fn col(lang: Lang, src: &str, want: usize) {
        let line = src.lines().position(|l| l.contains('%')).unwrap();
        let src = src.replacen('%', "", 1);
        let tree = common::parse(lang, &src);
        let text = Text::from_str(&src);
        let opts = IndentOptions::new(lang, 8);
        assert_eq!(
            indent_line(lang, &tree, &text, line, &opts),
            Indentation::Column(want),
            "{lang:?}: {src}"
        );
    }
    #[track_caller]
    fn mhtml_col(
        src: &str,
        rel: noel_syntax::TagRelativeIndent,
        js_css_offset: usize,
        want: usize,
    ) {
        let line = src.lines().position(|l| l.contains('%')).unwrap();
        let src = src.replacen('%', "", 1);
        let tree = common::parse(Lang::Mhtml, &src);
        let text = Text::from_str(&src);
        let mut opts = IndentOptions::new(Lang::Mhtml, 8);
        opts.tag_relative_indent = rel;
        opts.mhtml_js_css_offset = js_css_offset;
        assert_eq!(
            indent_line(Lang::Mhtml, &tree, &text, line, &opts),
            Indentation::Column(want),
            "{rel:?}/{js_css_offset}: {src}"
        );
    }

    // CSS blocks, arguments, wrapped declarations, and closing delimiters.
    col(Lang::Css, ".a {\n%color: red;\n}\n", 4);
    col(Lang::Css, ".a {\n    color: red;\n%}\n", 0);
    col(
        Lang::Css,
        "@media (min-width: 600px) {\n%.a {\n    }\n}\n",
        4,
    );
    col(
        Lang::Css,
        ".a {\n    background: linear-gradient(\n%red,\n        blue\n    );\n}\n",
        8,
    );
    col(Lang::Css, ".a {\n    margin: 10px\n%auto;\n}\n", 8);
    col(Lang::Css, ".a {\n    padding: 1px 2px\n%auto;\n}\n", 13);

    // HTML elements, multi-line tags, and comments.
    col(Lang::Html, "<html>\n%<body>\n</body>\n</html>\n", 2);
    col(Lang::Html, "<html>\n  <body>\n%</body>\n</html>\n", 2);
    col(Lang::Html, "<div\n%class=\"a\"\n>\n</div>\n", 2);
    col(Lang::Html, "<div\n  class=\"a\"\n%>\n</div>\n", 0);
    col(Lang::Html, "<img\n  src=\"x\"\n%/>\n", 0);

    // MHTML tag-relative indentation modes (True / Nil / Ignore) and offset.
    let style = "<html>\n  <style>\n%.a {\n      color: red;\n    }\n  </style>\n</html>\n";
    mhtml_col(style, noel_syntax::TagRelativeIndent::True, 2, 4);
    mhtml_col(style, noel_syntax::TagRelativeIndent::True, 4, 6);
    mhtml_col(style, noel_syntax::TagRelativeIndent::Nil, 2, 2);
    mhtml_col(style, noel_syntax::TagRelativeIndent::Ignore, 2, 0);

    let script =
        "<html>\n  <script>\n%function f() {\n      return 1;\n    }\n  </script>\n</html>\n";
    mhtml_col(script, noel_syntax::TagRelativeIndent::True, 2, 4);
    mhtml_col(script, noel_syntax::TagRelativeIndent::Nil, 2, 2);
    mhtml_col(script, noel_syntax::TagRelativeIndent::Ignore, 2, 0);
}

#[test]
fn kotlin_lines() {
    #[track_caller]
    fn col(src: &str, want: usize) {
        let line = src.lines().position(|l| l.contains('%')).unwrap();
        let src = src.replacen('%', "", 1);
        let tree = common::parse(Lang::Kotlin, &src);
        let text = Text::from_str(&src);
        let opts = IndentOptions::new(Lang::Kotlin, 8);
        assert_eq!(
            indent_line(Lang::Kotlin, &tree, &text, line, &opts),
            Indentation::Column(want),
            "{src}"
        );
    }
    #[track_caller]
    fn keep(src: &str) {
        let line = src.lines().position(|l| l.contains('%')).unwrap();
        let src = src.replacen('%', "", 1);
        let tree = common::parse(Lang::Kotlin, &src);
        let text = Text::from_str(&src);
        let opts = IndentOptions::new(Lang::Kotlin, 8);
        assert_eq!(
            indent_line(Lang::Kotlin, &tree, &text, line, &opts),
            Indentation::Keep,
            "{src}"
        );
    }

    // Blank lines: inside functions, classes, lambdas, arguments, and top level.
    col("fun f() {\n%\n}\n", 4);
    col("class A {\n%\n}\n", 4);
    col("val x = items.map {\n%\n}\n", 4);
    col("fun f() {\n    g(\n%\n    )\n}\n", 8);
    col("val a = 1\n%\nval b = 2\n", 0);
    // Incomplete code while typing falls back to open brackets.
    col("fun f() {\n    if (a) {\n        g()\n%", 8);
    col("fun f() {\n    when (x) {\n%", 8);
    // Owned body whose `{` sits on a continued supertype or parameter line.
    col(
        "class Foo(\n    val a: Int,\n) : Bar,\n    Baz {\n%fun f() {}\n}\n",
        4,
    );
    col(
        "class Foo(\n    val a: Int,\n) : Bar,\n    Baz {\n    fun f() {}\n%}\n",
        0,
    );
    // Annotations on lines above declarations align with them.
    col("@Deprecated(\"old\")\n%class Foo\n", 0);
    col("class A {\n    @Suppress(\"unused\")\n%fun f() {}\n}\n", 4);
    // Property accessors indent one level from the property.
    col("class A {\n    val x: Int\n%get() = 1\n}\n", 8);
    col(
        "class A {\n    var x: Int = 0\n        set(value) {\n%field = value\n        }\n}\n",
        12,
    );
    // `when` entries: multiple conditions align; body after `->` indents.
    col(
        "fun f(x: Int) = when (x) {\n    1,\n%2 -> \"small\"\n    else -> \"other\"\n}\n",
        4,
    );
    col(
        "fun f(x: Int) = when (x) {\n    1 ->\n%\"one\"\n    else -> \"other\"\n}\n",
        8,
    );
    // Fluent call chains with multiline lambdas.
    let chain = "fun f(xs: List<Int>) =\n    xs\n        .filter {\n            it > 0\n        }\n        .map {\n            it * 2\n        }\n";
    col(&chain.replacen("        .filter", "%.filter", 1), 8);
    col(&chain.replacen("            it > 0", "%it > 0", 1), 12);
    col(
        &chain.replacen("        }\n        .map", "%}\n        .map", 1),
        8,
    );
    col(&chain.replacen("        .map", "%.map", 1), 8);
    // Mixed-precedence binary and elvis chains indent once.
    col("val ok = a ||\n    b &&\n%c\n", 4);
    col("val name = user?.name\n    ?: fallback\n%?: \"none\"\n", 4);
    col("if (\n    a ||\n%b\n) {\n}\n", 4);
    // A chain on a line of its own indents its later operands, except
    // inside a condition's parentheses.
    col("val ok =\n    a ||\n%b\n", 8);
    col("fun f() =\n    \"a\" +\n%\"b\"\n", 8);
    col("val x = f(\n    \"a\" +\n%\"b\"\n)\n", 8);
    col(
        "fun f() {\n    while (\n        a &&\n%b\n    ) {\n    }\n}\n",
        8,
    );
    // An `annotation class` under annotations, which upstream's grammar
    // reads as a chain running on to the next declaration.
    col(
        "/**\n * A.\n */\n@Target(AnnotationTarget.CLASS)\n@RequiresOptIn(\n    level = RequiresOptIn.Level.WARNING, message =\n    \"a \" +\n        \"b\"\n)\npublic annotation class A\n\n/**\n * B.\n */\n%@Target(AnnotationTarget.CLASS)\npublic annotation class B\n",
        0,
    );
    // A comment between clauses goes with the next clause.
    col(
        "fun f(x: Int) = when (x) {\n    1 -> a()\n\n%// Two.\n    2 -> b()\n}\n",
        4,
    );
    col(
        "fun f(x: Int) = when (x) {\n    1 -> {\n        a()\n    }\n%// Others.\n    else -> b()\n}\n",
        4,
    );
    col(
        "fun f(x: Int) = when (x) {\n    1 ->\n%// One.\n        a()\n    else -> b()\n}\n",
        8,
    );
    col(
        "fun f() {\n    if (a) {\n        b()\n    }\n%// C.\n    else if (c) {\n        d()\n    }\n}\n",
        4,
    );
    col(
        "fun f() {\n    try {\n        a()\n    }\n%// B.\n    catch (e: E) {\n    }\n}\n",
        4,
    );
    // Annotations over a loop, which upstream's grammar doesn't parse.
    col(
        "fun f() {\n    @Suppress(\"a\")\n%for (i in xs) {\n    }\n}\n",
        4,
    );
    col(
        "fun f() {\n    @Suppress(\"a\")\n    for (i in xs) {\n%g(i)\n    }\n}\n",
        8,
    );
    // A primary constructor on a line of its own.
    col(
        "class A<T>\n%@Inject\ninternal constructor(\n    val a: T\n) : B()\n",
        0,
    );
    col(
        "class A<T>\n@Inject\n%internal constructor(\n    val a: T\n) : B()\n",
        0,
    );
    col(
        "class A<T>\n@Inject\ninternal constructor(\n%val a: T\n) : B()\n",
        4,
    );
    // An expression body after a `where` clause.
    col(
        "fun <A, B> f(): Int where A : C,\n                        B : D =\n%g()\n",
        4,
    );
    // Context parameters, `when` guards, multi-dollar strings, and calls of
    // `get` and `set` after a property, none of which upstream's grammar
    // parses.
    col("class A {\n    context(a: A)\n%fun f() = 1\n}\n", 4);
    col("context(\n%a: A,\n)\nfun f() = 1\n", 4);
    col("fun f() {\n    context(a, b) {\n%g()\n    }\n}\n", 8);
    col(
        "fun f(x: X) = when (x) {\n    is A if x.b ->\n%g()\n    else if x.c -> h()\n}\n",
        8,
    );
    col(
        "fun f(x: X) = when (x) {\n    is A if x.b -> g()\n%else if x.c -> h()\n}\n",
        4,
    );
    col("val a = $$\"\"\"\n    $b $${c}\n\"\"\"\n%val d = 1\n", 0);
    col("fun f() {\n    val a = 1\n%get(\"/\") {\n    }\n}\n", 4);
    col(
        "fun f() {\n    val a = 1\n    get(\"/\") {\n%g()\n    }\n}\n",
        8,
    );
    col("fun f() {\n    val a = b\n%-c\n}\n", 4);
    // A loop's body on the next line without braces.
    col("fun f() {\n    for (i in xs)\n%send(i)\n}\n", 8);
    col("fun f() {\n    while (a) // Spin.\n%g()\n}\n", 8);
    col("fun f() {\n    for (i in xs)\n%\n}\n", 8);
    col("fun f() {\n    while (busy());\n%g()\n}\n", 4);
    col(
        "fun f() {\n    for (i in xs)\n        send(i)\n%close()\n}\n",
        4,
    );
    // Gradle Kotlin DSL (`.kts`) top-level blocks and trailing lambdas.
    col("plugins {\n%kotlin(\"jvm\")\n}\n", 4);
    col(
        "dependencies {\n    implementation(\n%\"org.example:lib:1.0\"\n    )\n}\n",
        8,
    );
    // KDoc `*` lines align one column after `/`; multiline strings keep indent.
    col("/**\n%* Doc.\n */\nclass A\n", 1);
    col(
        "class A {\n    /**\n%* Doc.\n     */\n    fun f() {}\n}\n",
        5,
    );
    keep("val s = \"\"\"\n%    keep me\n\"\"\"\n");
}

#[test]
fn swift_lines() {
    let swift_indent = |src: &str| {
        let line = src
            .lines()
            .position(|l| l.contains('%'))
            .expect("a line marked with %");
        let src = src.replacen('%', "", 1);
        let tree = common::parse(Lang::Swift, &src);
        let text = Text::from_str(&src);
        let opts = IndentOptions::new(Lang::Swift, 8);
        indent_line(Lang::Swift, &tree, &text, line, &opts)
    };
    let sw =
        |src: &str, want: usize| assert_eq!(swift_indent(src), Indentation::Column(want), "{src}");
    let keep = |src: &str| assert_eq!(swift_indent(src), Indentation::Keep, "{src}");

    // Basic blocks and top-level declarations.
    sw("import Foundation\n%struct S {\n}\n", 0);
    sw("struct S {\n%let x: Int\n}\n", 4);
    sw("struct S {\n    let x: Int\n%}\n", 0);
    sw("func f() {\n    let a = 1\n%let b = 2\n}\n", 4);

    // Attributes and stacked modifiers align with the first attribute.
    sw(
        "@MainActor\n%@available(macOS 14, *)\npublic class C {}\n",
        0,
    );
    sw(
        "@MainActor\n@available(macOS 14, *)\n%public final class C {}\n",
        0,
    );
    sw("class C {\n    @MainActor\n%func run() {}\n}\n", 4);
    sw("class C {\n    @Published\n%var x = 0\n}\n", 4);

    // Switch: case/default align with switch; body indents 1 level.
    sw(
        "func f(_ x: Int) {\n    switch x {\n%case 0:\n        break\n    }\n}\n",
        4,
    );
    sw(
        "func f(_ x: Int) {\n    switch x {\n    case 0:\n%break\n    }\n}\n",
        8,
    );
    sw(
        "func f(_ x: Int) {\n    switch x {\n    case 0:\n        let a = 1\n%let b = a\n    }\n}\n",
        8,
    );
    sw(
        "func f(_ x: Int) {\n    switch x {\n    case 0,\n%1:\n        break\n    }\n}\n",
        8,
    );
    sw(
        "func f(_ x: Int) {\n    switch x {\n    case 0:\n        break\n%default:\n        break\n    }\n}\n",
        4,
    );
    sw(
        "func f(_ x: Int) {\n    switch x {\n    case 0:\n        break\n%}\n}\n",
        4,
    );
    // Comments after a case's statements go with the next case; after
    // the last case's, they stay in its body.
    sw(
        "func f(_ x: Int) {\n    switch x {\n    case 0:\n        a()\n\n%// One.\n    case 1:\n        b()\n    }\n}\n",
        4,
    );
    sw(
        "func f(_ x: Int) {\n    switch x {\n    case 0:\n        a()\n    // Others.\n%// More.\n    default:\n        b()\n    }\n}\n",
        4,
    );
    sw(
        "func f(_ x: Int) {\n    switch x {\n    case 0:\n        a()\n%// Then.\n        b()\n    case 1:\n        c()\n    }\n}\n",
        8,
    );
    sw(
        "func f(_ x: Int) {\n    switch x {\n    case 0:\n        a()\n%// Done.\n    }\n}\n",
        8,
    );

    // Conditional compilation: #if/#elseif/#else/#endif and body unindented.
    sw("#if DEBUG\n%import Foundation\n#endif\n", 0);
    sw(
        "func f() {\n    #if DEBUG\n%let x = 1\n    #elseif RELEASE\n    let x = 2\n    #else\n    let x = 3\n    #endif\n}\n",
        4,
    );
    sw(
        "func f() {\n    #if DEBUG\n    let x = 1\n%#else\n    let x = 2\n    #endif\n}\n",
        4,
    );
    sw(
        "func f() {\n    #if DEBUG\n    let x = 1\n    #else\n    let x = 2\n%#endif\n}\n",
        4,
    );
    sw(
        "struct S {\n    #if os(macOS)\n%var x = 1\n    #endif\n}\n",
        4,
    );

    // Control flow: guard/else, if/else if/else, do/catch, repeat/while.
    sw(
        "func f(_ x: Int?) {\n    guard\n%let x = x\n    else {\n        return\n    }\n}\n",
        8,
    );
    sw(
        "func f(_ x: Int?) {\n    guard\n        let x = x\n%else {\n        return\n    }\n}\n",
        4,
    );
    sw(
        "func f() {\n    do {\n        try work()\n%} catch {\n        handle()\n    }\n}\n",
        4,
    );
    sw(
        "func f() {\n    do {\n        try work()\n    }\n%catch {\n        handle()\n    }\n}\n",
        4,
    );
    sw(
        "func f() {\n    repeat {\n        step()\n%} while cond\n}\n",
        4,
    );
    sw(
        "func f() {\n    repeat {\n        step()\n    }\n%while cond\n}\n",
        4,
    );

    // Multi-line signatures, generics, where clauses, return arrows.
    sw("func f(\n%a: Int,\n    b: Int\n) {}\n", 4);
    sw("func f(\n    a: Int,\n%b: Int\n) {}\n", 4);
    sw("func f(\n    a: Int\n%) {}\n", 0);
    sw("func f(\n    a: Int\n)\n%-> Int {\n    a\n}\n", 4);
    sw("func f(a: Int)\n%-> Int\n{\n    a\n}\n", 4);
    sw("func f(a: Int)\n    -> Int\n%{\n    a\n}\n", 0);
    sw("struct Box<\n%T: Sendable,\n    U\n> {}\n", 4);
    sw("struct Box<\n    T: Sendable\n%> {}\n", 0);
    sw(
        "struct Box<T, U>\n%where T: Hashable,\n      U: Equatable\n{}\n",
        4,
    );
    sw(
        "struct Box<T, U>\n    where T: Hashable,\n%U: Equatable\n{}\n",
        10,
    );
    sw(
        "struct Box<T, U>\n    where\n%T: Hashable,\n        U: Equatable\n{}\n",
        8,
    );
    sw("struct Box<T, U>\n    where T: Hashable\n%{\n}\n", 0);

    // Closures, multiple trailing closures, method chains, expressions.
    sw(
        "func f() {\n    let xs = items\n%.filter { $0 > 0 }\n        .map { $0 * 2 }\n}\n",
        8,
    );
    sw(
        "func f() {\n    let xs = items\n        .filter { x in\n%x > 0\n        }\n        .map { $0 }\n}\n",
        12,
    );
    sw(
        "func f() {\n    let xs = items\n        .filter { x in\n            x > 0\n%}\n        .map { $0 }\n}\n",
        8,
    );
    sw(
        "func f() {\n    let xs = items\n        .filter { x in\n            x > 0\n        }\n%.map { $0 }\n}\n",
        8,
    );
    sw(
        "func f() {\n    Button {\n%action()\n    } label: {\n        Text(\"OK\")\n    }\n}\n",
        8,
    );
    sw(
        "func f() {\n    Button {\n        action()\n%} label: {\n        Text(\"OK\")\n    }\n}\n",
        4,
    );
    sw(
        "func f() {\n    Button {\n        action()\n    } label: {\n%Text(\"OK\")\n    }\n}\n",
        8,
    );
    sw(
        "func f() {\n    Button {\n        action()\n    } label: {\n        Text(\"OK\")\n%}\n}\n",
        4,
    );
    sw("func f() {\n    let x = a +\n%b\n}\n", 8);
    sw("func f() {\n    let x =\n%a\n        + b\n}\n", 8);
    sw("func f() {\n    let x =\n        a\n%+ b\n}\n", 8);
    sw(
        "func f() {\n    g(\n        \"a\"\n%+ \"b\"\n    )\n}\n",
        12,
    );
    sw(
        "func f() {\n    g(\n        x: \"a\"\n%+ \"b\"\n    )\n}\n",
        12,
    );
    sw(
        "func f() {\n    let s = ok\n%? \"yes\"\n        : \"no\"\n}\n",
        8,
    );
    sw(
        "func f() {\n    let s = ok\n        ? \"yes\"\n%: \"no\"\n}\n",
        8,
    );

    // Multi-line strings keep their inner indentation; star block comments align `*`.
    keep("func f() {\n    let s = \"\"\"\n%  hello\n        \"\"\"\n}\n");
    keep("func f() {\n    let s = \"\"\"\n        hello\n%\"\"\"\n}\n");
    keep("func f() {\n    let s = #\"\"\"\n%  raw\n        \"\"\"#\n}\n");
    sw("/**\n%* doc line\n */\n", 1);
    sw("/**\n * doc line\n%*/\n", 1);
    keep("/*\n  plain line\n%  second\n */\n");

    // Incomplete code while typing with RET.
    sw("func f() {\n%\n", 4);
    sw("func f() {\n    if x {\n%\n", 8);
    sw("func f(_ x: Int) {\n    switch x {\n%\n", 4);
    sw("func f(_ x: Int) {\n    switch x {\n%case 0:\n", 4);
    sw("func f(_ x: Int) {\n    switch x {\n    case 0:\n%\n", 8);
    sw(
        "func f(_ x: Int) {\n    switch x {\n    case 0:\n        break\n%default:\n",
        4,
    );
    sw("func f() {\n    call(\n%\n", 8);
    sw("func f() {\n    let xs = [\n%\n", 8);
    sw("func f() {\n    let x =\n%\n", 8);

    // Blank lines inside switch: after `{` stays at switch column, after a
    // `case`/`default` entry indents one level in.
    sw("func f(_ x: Int) {\n    switch x {\n%\n    }\n}\n", 4);
    sw(
        "func f(_ x: Int) {\n    switch x {\n    case 0:\n%\n    }\n}\n",
        8,
    );
    sw(
        "func f(_ x: Int) {\n    switch x {\n    case 0:\n        break\n%\n    default:\n        break\n    }\n}\n",
        8,
    );
    sw(
        "func f(_ x: Int) {\n    switch x {\n    default:\n%\n    }\n}\n",
        8,
    );

    // Both committed samples reindent unchanged, and Router.swift retypes cleanly.
    for path in [
        "tests/indent/samples/sample.swift",
        "../../tests/highlight/samples/Router.swift",
    ] {
        let src =
            std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
                .unwrap();
        let opts = IndentOptions::new(Lang::Swift, 8);
        let r = common::reindent(Lang::Swift, &src, &opts);
        assert!(r.failures.is_empty(), "{path} reindent: {:?}", r.failures);
        if path.ends_with("Router.swift") {
            let rt = common::retype(Lang::Swift, &src, &opts, 1);
            assert!(rt.failures.is_empty(), "{path} retype: {:?}", rt.failures);
        }
    }
}

#[test]
fn script_and_template_blocks() {
    col(Lang::Ruby, "class A\n  def run\n@work\n  end\nend\n", 4);
    col(
        Lang::Ruby,
        "def run\n  if ok\n    f()\n@else\n    g()\n  end\nend",
        2,
    );
    col(Lang::Ruby, "items.each do |item|\n@\nend", 2);
    col(Lang::Ruby, "def add(x)\n@", 2);
    col(
        Lang::Elixir,
        "defmodule M do\n  def run(x) do\n@\n  end\nend",
        4,
    );
    col(Lang::Elixir, "case flag do\n  :ok ->\n@done()\nend", 4);
    col(Lang::Elixir, "def run(x) do\n@", 2);
    col(Lang::Php, "<?php\nfunction f() {\n@\n}", 4);
    col(Lang::Php, "<?php\nfunction f() {\n@", 4);
    col(
        Lang::Php,
        "<?php echo 1; ?>\n<div>\n@<p>test</p>\n</div>",
        2,
    );
    col(
        Lang::Heex,
        "<.card>\n  <:name>\n@Title\n  </:name>\n</.card>",
        4,
    );
    col(Lang::Heex, "<div>\n@\n</div>", 2);
    col(Lang::Heex, "<div>\n@", 2);
}

#[test]
fn nix_rules() {
    let nix = |src: &str, want: usize| col(Lang::Nix, src, want);
    let keep = |src: &str| assert_eq!(indent(Lang::Nix, src), Indentation::Keep, "{src}");

    // `let ... in` and bindings.
    nix("let\n@x = 1;\nin\nx\n", 2);
    nix("let\n  x = 1;\n@in\nx\n", 0);
    nix("let\n  x = 1;\nin\n@x\n", 0);
    nix("{\n  a =\n@1;\n}\n", 4);

    // `inherit` and `inherit (expr)` across multiple lines.
    nix("{\n  inherit (lib)\n    any\n@attrValues\n    ;\n}\n", 4);
    nix("{\n  inherit\n    foo\n@bar\n    ;\n}\n", 4);
    nix(
        "{\n  inherit\n    (\n      (import ./a.nix {})\n@)\n    foo\n    ;\n}\n",
        4,
    );

    // Binary operator chains and wrapped RHS after an operator.
    nix("{\n  a = {\n    x = 1;\n  }\n@// b;\n}\n", 2);
    nix("let\n  a = 1;\nin\nx\n@++ y\n++ z\n", 0);
    nix("{\n  xs = [\n    1\n  ]\n  ++\n@[\n      2\n    ];\n}\n", 4);
    nix("x:\n{\n  a = 1;\n}\n@.a\n", 0);

    // `if ... then ... else` and comments before `else`.
    nix("if a then\n@b\nelse\n  c\n", 2);
    nix("if a then\n  b\n@# comment for else\nelse\n  c\n", 0);
    nix("if a then\n  b\n@else if c then\n  d\nelse\n  e\n", 0);
    nix(
        "if a then\n  b\nelse\n@# comment for chained if\nif c then\n  d\nelse\n  e\n",
        0,
    );

    // Standalone vs mid-line functions and `with`.
    nix("{ pkgs }:\n@let\n  x = 1;\nin\nx\n", 0);
    nix("{\n  f = x:\n@x + 1;\n}\n", 4);
    nix("with pkgs;\n@[ git ]\n", 0);

    // Strings keep inner indentation; star comments align `*`.
    keep("{\n  s = ''\n@    indented\n  '';\n}\n");
    nix("/*\n@* doc\n */\n", 1);

    // Incomplete code while typing with RET.
    nix("let\n@\n", 2);
    nix("{\n  a =\n@\n", 4);
    nix("if a then\n@\n", 2);
}

#[test]
fn dart_rules() {
    let dart = |src: &str, want: usize| col(Lang::Dart, src, want);
    let keep = |src: &str| assert_eq!(indent(Lang::Dart, src), Indentation::Keep, "{src}");

    // Optional named/positional parameters share the parameter list's column.
    dart(
        "void f(\n  int a, {\n@int? b,\n  required int c,\n}) {\n}\n",
        2,
    );
    dart("void f(\n  int a, {\n  int? b,\n@}) {\n}\n", 0);

    // Switch statements, switch expressions, `when` guards, and case comments.
    dart(
        "void f(int x) {\n  switch (x) {\n    case 1:\n@return;\n  }\n}\n",
        6,
    );
    dart(
        "void f(int x) {\n  switch (x) {\n    case 1:\n      work();\n@// next case\n    case 2:\n      break;\n  }\n}\n",
        4,
    );
    dart(
        "int f(Object x) => switch (x) {\n  int n\n@when n > 0 =>\n    n,\n  _ => 0,\n};\n",
        6,
    );
    dart(
        "int f(Object x) => switch (x) {\n  1 ||\n@2 =>\n    10,\n  _ => 0,\n};\n",
        2,
    );

    // Owned bodies after wrapped headers, `=>` bodies, chains, cascades, and initializers.
    dart(
        "class Foo extends Bar\n    implements Baz {\n@int x = 1;\n}\n",
        2,
    );
    dart("class Foo extends Bar\n@implements Baz {\n}\n", 4);
    dart("void f() {\n  if (a &&\n      b) {\n@work();\n  }\n}\n", 4);
    dart("void f() {\n  if (a &&\n@b) {\n    work();\n  }\n}\n", 6);
    dart(
        "void f() {\n  for (\n@var i = 0;\n    i < 10;\n    i++\n  ) {}\n}\n",
        4,
    );
    dart("class C {\n  int get value =>\n@1 + 2;\n}\n", 6);
    dart(
        "void f() {\n  var xs = items\n@.where((x) => x > 0)\n      .toList();\n}\n",
        6,
    );
    dart("void f() {\n  req\n@..status = 200\n    ..send();\n}\n", 4);
    dart(
        "class C {\n  C(\n    int a,\n  ) : x = a,\n@y = a + 1;\n}\n",
        6,
    );
    dart("void f() {\n  g(\n    help:\n@'text',\n  );\n}\n", 8);

    // Multi-line strings keep inner indentation; doc block comments align `*`.
    keep("final s = '''\n@  raw\n''';\n");
    dart("/**\n@* doc\n */\n", 1);

    // Incomplete code while typing with RET.
    dart("void main() {\n@\n", 2);
    dart("int f() =>\n@\n", 4);
}

#[test]
fn scala_rules() {
    let sc = |src: &str, want: usize| col(Lang::Scala, src, want);
    let keep = |src: &str| assert_eq!(indent(Lang::Scala, src), Indentation::Keep, "{src}");

    // Owned bodies after wrapped `extends` clauses (braced and Scala 3 colon).
    sc("case class Impl(x: Int)\n@extends Base:\n  def y = x\n", 4);
    sc(
        "case class Impl(x: Int)\n    extends Base:\n@def y = x\n",
        2,
    );
    sc(
        "case class Impl(x: Int)\n    extends Base {\n  def y = x\n@}\n",
        0,
    );
    sc("class A extends B\n@with C {\n}\n", 4);

    // Chained `.` calls and trailing blocks/case blocks.
    sc(
        "object M {\n  val xs = items\n@.map(_ + 1)\n    .toList\n}\n",
        4,
    );
    sc(
        "object M {\n  val xs = items\n    .flatMap {\n@case Some(x) => List(x)\n    }\n}\n",
        6,
    );
    sc(
        "object M {\n  val xs = items\n    .flatMap {\n      case Some(x) => List(x)\n@}\n}\n",
        4,
    );

    // Match guards, case comments, `for` enumerators, and Scala 3 `end` markers.
    sc(
        "object M {\n  x match {\n    case n\n@if n > 0 => n\n  }\n}\n",
        8,
    );
    sc(
        "object M {\n  x match {\n    case 1 => 1\n@// fallback\n    case _ => 0\n  }\n}\n",
        4,
    );
    sc(
        "object M {\n  for\n    a <- xs\n@b <- ys\n  yield a + b\n}\n",
        4,
    );
    sc("object M:\n  def f(x: Int) =\n    x + 1\n@end M\n", 0);

    // Trailing comment after an indented block introduces the next member.
    sc("object M:\n  def a =\n    1\n@// next\n  def b = 2\n", 2);

    // Standalone `&&`/`||` align; other infix chains indent +2.
    sc("object M {\n  val ok = {\n    a &&\n@b\n  }\n}\n", 4);
    sc("object M {\n  val xs =\n    a ++\n@b\n}\n", 6);

    // ScalaDoc (`/** text\n  * ...`) vs JavaDoc (`/**\n * ...`).
    sc("/** Summary.\n@* Details.\n  */\n", 2);
    sc("/**\n@* Details.\n */\n", 1);
    keep("val s = \"\"\"\n@  |hello\n  \"\"\"\n");

    // Incomplete code while typing with RET.
    sc("object App:\n@\n", 2);
    sc("def greet =\n@\n", 2);
}

// No built-in tree-sitter indentation modes in the pinned Emacs for XML,
// GraphQL, SCSS, Astro, Prisma, LaTeX, or Typst.
#[test]
fn web_data_docs_indent_rules() {
    // Use `│` as the line marker since GraphQL, SCSS, and Prisma use `@`.
    #[track_caller]
    fn check(lang: Lang, src: &str, want: Indentation) {
        let line = src.lines().position(|l| l.contains('│')).unwrap();
        let src = src.replacen('│', "", 1);
        let tree = common::parse(lang, &src);
        let text = Text::from_str(&src);
        let opts = IndentOptions::new(lang, 8);
        assert_eq!(indent_line(lang, &tree, &text, line, &opts), want, "{src}");
    }
    let at = |lang: Lang, src: &str, want: usize| check(lang, src, Indentation::Column(want));
    let keep = |lang: Lang, src: &str| check(lang, src, Indentation::Keep);

    // XML: empty file, nested tags, multi-line attributes, closing tag, CDATA, RET.
    at(Lang::Xml, "│", 0);
    at(Lang::Xml, "<root>\n│<child/>\n</root>\n", 2);
    at(Lang::Xml, "<root>\n  <child/>\n│</root>\n", 0);
    at(Lang::Xml, "<svg\n│viewBox=\"0 0 24 24\"\n/>\n", 2);
    at(Lang::Xml, "<svg\n  viewBox=\"0 0 24 24\"\n│/>\n", 0);
    at(Lang::Xml, "<root>\n│\n", 2);
    keep(Lang::Xml, "<n><![CDATA[\n│    raw\n]]></n>\n");

    // GraphQL: descriptions, blocks, field directives, stacked type directives, RET.
    at(
        Lang::Graphql,
        "\"\"\"\nDoc\n\"\"\"\n│type User {\n  id: ID!\n}\n",
        0,
    );
    at(
        Lang::Graphql,
        "type User {\n  \"\"\"\n  Doc\n  \"\"\"\n│id: ID!\n}\n",
        2,
    );
    at(
        Lang::Graphql,
        "type User {\n  old: String\n│@deprecated(reason: \"x\")\n}\n",
        4,
    );
    at(
        Lang::Graphql,
        "type Book\n│  @join__owner(graph: BOOKS)\n  @join__type(graph: BOOKS) {\n  id: ID!\n}\n",
        0,
    );
    at(Lang::Graphql, "type User {\n│\n", 2);
    keep(
        Lang::Graphql,
        "\"\"\"\n│  keep doc text\n\"\"\"\ntype A { x: Int }\n",
    );

    // SCSS: nested rules, `@if`/`@else`, keyframes, maps, block comments, RET.
    at(Lang::Scss, ".a {\n  .b {\n│color: red;\n  }\n}\n", 4);
    at(Lang::Scss, "@if $a {\n  x: 1;\n│} @else {\n  x: 2;\n}\n", 0);
    at(
        Lang::Scss,
        "@if $a {\n  x: 1;\n}\n│@else {\n  x: 2;\n}\n",
        0,
    );
    at(
        Lang::Scss,
        "@keyframes k {\n  0%,\n│100% {\n    opacity: 1;\n  }\n}\n",
        2,
    );
    at(Lang::Scss, "$m: (\n│a: 1,\n);\n", 2);
    at(Lang::Scss, "/*\n│* doc\n */\n", 1);
    at(Lang::Scss, "@mixin m {\n│\n", 2);

    // Astro: frontmatter TS at col 0, HTML interpolation, `<script>`, `<style lang="scss">`.
    at(
        Lang::Astro,
        "---\nconst x = {\n│a: 1,\n};\n---\n<p>{x.a}</p>\n",
        2,
    );
    at(Lang::Astro, "---\nconst x = 1;\n│---\n<p>{x}</p>\n", 0);
    at(
        Lang::Astro,
        "<ul>\n  {ok && (\n│<li>hi</li>\n  )}\n</ul>\n",
        4,
    );
    at(
        Lang::Astro,
        "<ul>\n  {ok && (\n    <li>hi</li>\n│)}\n</ul>\n",
        2,
    );
    at(
        Lang::Astro,
        "<style lang=\"scss\">\n  .a {\n│color: red;\n  }\n</style>\n",
        4,
    );

    // Prisma: models, enums, wrapped attribute arguments, RET.
    at(Lang::Prisma, "model User {\n│id Int @id\n}\n", 2);
    at(Lang::Prisma, "model User {\n  id Int @id\n│}\n", 0);
    at(
        Lang::Prisma,
        "model Post {\n  author User @relation(\n│fields: [authorId]\n  )\n}\n",
        4,
    );
    at(Lang::Prisma, "model User {\n│\n", 2);

    // LaTeX: `\begin{document}` unindented, nested environments indented, verbatim kept.
    at(
        Lang::Latex,
        "\\begin{document}\n│\\section{Intro}\n\\end{document}\n",
        0,
    );
    at(
        Lang::Latex,
        "\\begin{itemize}\n│\\item One\n\\end{itemize}\n",
        2,
    );
    at(
        Lang::Latex,
        "\\begin{itemize}\n  \\item One\n│\\end{itemize}\n",
        0,
    );
    at(Lang::Latex, "\\begin{align}\n│\n", 2);
    keep(
        Lang::Latex,
        "\\begin{verbatim}\n│    raw code\n\\end{verbatim}\n",
    );

    // Typst: headings & sections at col 0 or nested content col, code blocks, math `&`, raw kept.
    at(Lang::Typst, "= Title\n\n│Paragraph.\n", 0);
    at(Lang::Typst, "= Title\n│\nParagraph.\n", 0);
    at(
        Lang::Typst,
        "#let f(x) = {\n  if x {\n│1\n  } else {\n    2\n  }\n}\n",
        4,
    );
    at(
        Lang::Typst,
        "#let f(x) = {\n  if x {\n    1\n│} else {\n    2\n  }\n}\n",
        2,
    );
    at(Lang::Typst, "[\n  = Nested\n│- item\n]\n", 2);
    at(Lang::Typst, "$\n  a & = b \\\n│& = c\n$\n", 4);
    at(Lang::Typst, "#let f() = {\n│\n", 2);
    keep(Lang::Typst, "```rs\n│    fn main() {}\n```\n");
}

#[test]
fn functional_beam_indent_rules() {
    let at = |lang: Lang, marked: &str, want: usize| {
        let pos = marked.find('│').expect("marker │");
        let src = marked.replacen('│', "", 1);
        let line = src[..pos].matches('\n').count();
        let tree = common::parse(lang, &src);
        let text = Text::from_str(&src);
        let opts = IndentOptions::new(lang, 8);
        assert_eq!(
            indent_line(lang, &tree, &text, line, &opts),
            Indentation::Column(want),
            "{lang:?}\n{marked}"
        );
    };
    let keep = |lang: Lang, marked: &str| {
        let pos = marked.find('│').expect("marker │");
        let src = marked.replacen('│', "", 1);
        let line = src[..pos].matches('\n').count();
        let tree = common::parse(lang, &src);
        let text = Text::from_str(&src);
        let opts = IndentOptions::new(lang, 8);
        assert_eq!(
            indent_line(lang, &tree, &text, line, &opts),
            Indentation::Keep,
            "{lang:?}\n{marked}"
        );
    };

    // Haskell: ormolu signatures, `if`/`then`/`else`, `let`/`in`, `where`, `data`, RET.
    at(Lang::Haskell, "f ::\n  Int ->\n│  String\n", 2);
    at(Lang::Haskell, "f x =\n  if x\n│  then 1\n    else 2\n", 4);
    at(
        Lang::Haskell,
        "f =\n  let a = 1\n│      b = 2\n   in a + b\n",
        6,
    );
    at(
        Lang::Haskell,
        "f =\n  let a = 1\n      b = 2\n│   in a + b\n",
        3,
    );
    at(Lang::Haskell, "f x = y\n  where\n│    y = x\n", 4);
    at(Lang::Haskell, "data T\n  = A\n│  | B\n", 2);
    at(Lang::Haskell, "main = do\n│\n", 2);

    // OCaml (.ml and .mli): leading `;`, `function`/`match` bars, `match_case` body, arrows.
    at(Lang::Ocaml, "let f = function\n│| A -> 1\n", 2);
    at(Lang::Ocaml, "let f x =\n  match x with\n│| A -> 1\n", 2);
    at(Lang::Ocaml, "let f x =\n  match x with\n  | A ->\n│1\n", 6);
    at(Lang::Ocaml, "let r =\n  { a = 1\n│; b = 2\n  }\n", 2);
    at(Lang::OcamlInterface, "val f :\n     int\n│-> string\n", 2);
    at(Lang::Ocaml, "module M = struct\n│\n", 2);

    // Clojure: body forms (+2), aligned calls, next-line calls (+1), vectors/maps, RET.
    at(Lang::Clojure, "(defn f [x]\n│(inc x))\n", 2);
    at(Lang::Clojure, "(foo a\n│b)\n", 5);
    at(Lang::Clojure, "(foo\n│a)\n", 1);
    at(Lang::Clojure, "(ns a\n  (:require [b]\n│[c]))\n", 12);
    at(Lang::Clojure, "[1\n│2]\n", 1);
    at(Lang::Clojure, "(let [x 1]\n│\n", 2);
    keep(Lang::Clojure, "(def s \"a\n│b\")\n");

    // Erlang: 4-space clauses, union pipes, binary chains, `try`/`after`, RET.
    at(Lang::Erlang, "f(X) ->\n│X + 1.\n", 4);
    at(
        Lang::Erlang,
        "f(X) ->\n    case X of\n        1 ->\n│ok\n    end.\n",
        12,
    );
    at(Lang::Erlang, "-type t() ::\n    a\n│| b.\n", 4);
    at(
        Lang::Erlang,
        "f() ->\n    try\n        ok\n│after\n        done\n    end.\n",
        4,
    );
    at(Lang::Erlang, "f(X) ->\n│\n", 4);

    // Gleam: 2-space blocks, `type` constructors, pipe chains, RET.
    at(Lang::Gleam, "pub type T {\n  A\n│B\n}\n", 2);
    at(Lang::Gleam, "pub fn f(xs) {\n  xs\n  |> a\n│|> b\n}\n", 2);
    at(Lang::Gleam, "pub fn f() {\n│\n", 2);
    keep(Lang::Gleam, "const s = \"a\n│b\"\n");
}

#[test]
fn shell_systems_config_indent_rules() {
    let at = |lang: Lang, marked: &str, want: usize| {
        let pos = marked.find('│').expect("marker │");
        let src = marked.replacen('│', "", 1);
        let line = src[..pos].matches('\n').count();
        let tree = common::parse(lang, &src);
        let text = Text::from_str(&src);
        let opts = IndentOptions::new(lang, 8);
        assert_eq!(
            indent_line(lang, &tree, &text, line, &opts),
            Indentation::Column(want),
            "{lang:?}\n{marked}"
        );
    };

    // Fish: 4-space blocks, `else`/`end` dedent, `switch`/`case`, unclosed block RET.
    at(Lang::Fish, "function f\n│echo hi\nend\n", 4);
    at(
        Lang::Fish,
        "if true\n    echo a\n│else\n    echo b\nend\n",
        0,
    );
    at(Lang::Fish, "switch $x\n│case a\n    echo 1\nend\n", 4);
    at(Lang::Fish, "function f\n    echo hi\n│\n", 4);
    at(Lang::Fish, "function f\n    echo hi\n│end\n", 0);

    // Nushell: 4-space blocks, `@example` attributes aligned with `export def`, RET.
    at(
        Lang::Nu,
        "@example \"a\" { 1 }\n│export def f [] {\n    1\n}\n",
        0,
    );
    at(Lang::Nu, "def f [] {\n│let x = 1\n}\n", 4);
    at(Lang::Nu, "def f [] {\n│\n", 4);

    // Odin: tab blocks (8 cols), `case` aligned with `switch`, RET.
    at(Lang::Odin, "package main\nf :: proc() {\n│x := 1\n}\n", 8);
    at(
        Lang::Odin,
        "package main\nf :: proc(x: int) {\n\tswitch x {\n│case 0:\n\t\treturn\n\t}\n}\n",
        8,
    );
    at(Lang::Odin, "package main\nf :: proc() {\n│\n", 8);

    // GLSL: 4-space C blocks, preprocessor at col 0, Allman `{`, RET.
    at(Lang::Glsl, "void main() {\n│#define X 1\n}\n", 0);
    at(Lang::Glsl, "void main()\n│{\n    return;\n}\n", 0);
    at(Lang::Glsl, "void main() {\n│return;\n}\n", 4);
    at(Lang::Glsl, "void main() {\n│\n", 4);

    // WGSL: 4-space Rust-style blocks, transparent `param_list`/`argument_list`, RET.
    at(Lang::Wgsl, "fn f(\n│x: f32,\n) {}\n", 4);
    at(
        Lang::Wgsl,
        "fn f() {\n    let v = vec2(\n│1.0,\n    );\n}\n",
        8,
    );
    at(Lang::Wgsl, "fn f() {\n│\n", 4);

    // CUE: tab blocks (8 cols), lists, imports, RET.
    at(Lang::Cue, "#App: {\n│host: string\n}\n", 8);
    at(Lang::Cue, "#App: {\n\thost: string\n│}\n", 0);
    at(Lang::Cue, "#App: {\n│\n", 8);

    // Rego: tab rule bodies (8 cols), `with` continuation +2 levels, named closing braces, RET.
    at(Lang::Rego, "package p\na if {\n│x := 1\n}\n", 8);
    at(Lang::Rego, "package p\na if {\n\tx := 1\n│}\n", 0);
    at(
        Lang::Rego,
        "package p\nt if {\n\ta\n│with input as {}\n}\n",
        16,
    );
    at(Lang::Rego, "package p\na if {\n│\n", 8);
}

#[test]
fn upgraded_rule_based_modes() {
    let at = |lang: Lang, marked: &str, want: usize| {
        let pos = marked.find('│').expect("marker │");
        let src = marked.replacen('│', "", 1);
        let line = src[..pos].matches('\n').count();
        let tree = common::parse(lang, &src);
        let text = Text::from_str(&src);
        let opts = IndentOptions::new(lang, 8);
        assert_eq!(
            indent_line(lang, &tree, &text, line, &opts),
            Indentation::Column(want),
            "{lang:?}\n{marked}"
        );
    };
    let keep = |lang: Lang, marked: &str| {
        let pos = marked.find('│').expect("marker │");
        let src = marked.replacen('│', "", 1);
        let line = src[..pos].matches('\n').count();
        let tree = common::parse(lang, &src);
        let text = Text::from_str(&src);
        let opts = IndentOptions::new(lang, 8);
        assert_eq!(
            indent_line(lang, &tree, &text, line, &opts),
            Indentation::Keep,
            "{lang:?}\n{marked}"
        );
    };

    // Bash: aligned inline arrays vs newline-opened arrays, plus extglob loop recovery.
    at(Lang::Bash, "opts=(-a -b\n│-c -d)\n", 6);
    at(Lang::Bash, "opts=(\n│-a\n)\n", 4);
    at(
        Lang::Bash,
        "for f in \"$x\"?('.gz'|'.bz2'); do\n│echo \"$f\"\ndone\n",
        4,
    );

    // HCL / Terraform: `terraform fmt` nested closing delimiters and block comments.
    at(
        Lang::Terraform,
        "locals {\n  x = merge({\n    a = 1\n│},\n    b\n  )\n}\n",
        4,
    );
    at(
        Lang::Terraform,
        "variable \"v\" {\n  type = optional(object({\n    a = string\n│})\n  )\n}\n",
        4,
    );
    at(
        Lang::Terraform,
        "variable \"v\" {\n  type = optional(object({\n    a = string\n│}))\n}\n",
        2,
    );
    keep(Lang::Hcl, "/*\n  note\n│*/\n");

    // Protobuf: `block_lit` list brackets, `key:\n  value`, multi-chunk strings, `oneof_field` options.
    at(
        Lang::Proto,
        "message M {\n  string x = 1 [(opt) = {\n    cel: [\n      {\n        id: \"a\"\n      }\n│]\n  }];\n}\n",
        4,
    );
    at(
        Lang::Proto,
        "message M {\n  string x = 1 [(opt) = {\n    expr:\n      // note\n│\"a\"\n  }];\n}\n",
        6,
    );
    at(
        Lang::Proto,
        "message M {\n  string x = 1 [(opt) = {\n    expr:\n      \"a\"\n│\"b\"\n  }];\n}\n",
        6,
    );
    at(
        Lang::Proto,
        "message M {\n  oneof u {\n    float gt = 4 [\n│(opt) = true\n    ];\n  }\n}\n",
        6,
    );

    // TOML: inline tables, and dangling `=` doesn't indent the next key.
    at(Lang::Toml, "t = {\n│a = 1,\n}\n", 2);
    at(Lang::Toml, "lib =\n\n│b = 1\n", 0);
    at(Lang::Toml, "a = [\n│", 2);

    // Dockerfile: exec-form arrays, embedded RUN shell nesting, comments, and post-RUN reset.
    at(Lang::Dockerfile, "CMD [\n│\"app\"\n]\n", 4);
    at(Lang::Dockerfile, "CMD [\n    \"app\"\n│]\n", 0);
    at(
        Lang::Dockerfile,
        "RUN set -eux; \\\n    apk add --no-cache \\\n│ca-certificates \\\n    ;\n",
        8,
    );
    at(
        Lang::Dockerfile,
        "RUN set -eux; \\\n    apk add --no-cache \\\n        ca-certificates \\\n│;\n",
        4,
    );
    at(
        Lang::Dockerfile,
        "RUN set -eux; \\\n    case \"$a\" in \\\n        x) \\\n            echo ok; \\\n            ;; \\\n│esac\n",
        4,
    );
    keep(Lang::Dockerfile, "RUN set -eux; \\\n│# note\n    echo hi\n");

    // GoMod / GoWork: comments inside blocks, empty block blank line, unclosed block.
    at(Lang::GoMod, "require (\n│// core\n\ta v1.0.0\n)\n", 8);
    at(Lang::GoMod, "require (\n│", 8);
    at(Lang::GoWork, "use (\n│// local\n\t./app\n)\n", 8);
    at(Lang::GoWork, "use (\n│", 8);

    // TextProto: unclosed angle-bracket `<` message recovery.
    at(Lang::TextProto, "pools <\n│name: \"a\"\n", 2);
    at(Lang::TextProto, "pools <\n  name: \"a\"\n│>\n", 0);
}
