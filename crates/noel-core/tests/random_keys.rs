//! Random input never panics the editor, hangs it or overflows its stack
//! (design §24.2, §24.9). Each session types random keys, commands by
//! name, answers, pastes and resizes into a headless editor visiting a
//! small file, and stops at the first panic, wherever it was caught. A
//! panicking session is then shortened a step at a time, so the test
//! fails with the keys to type. A session that runs on has `C-g` typed
//! at it, as random keys may define a macro that never ends, in Emacs
//! too, and fails only if that doesn't end it. No oracle can cover
//! this: there is nothing to compare but that noel is still running.
//!
//! `cargo test` runs the same sessions each time. `just fuzz` runs more,
//! from a seed it prints: `NOEL_FUZZ_SEED` is the first session's seed,
//! `NOEL_FUZZ_SESSIONS` how many there are and `NOEL_FUZZ_STEPS` how long
//! each is. A session is made from its seed alone, so a failure names
//! the seed to run again. `NOEL_FUZZ_NARROW=1 just fuzz` exercises
//! editing and redisplay inside random buffer restrictions, checking
//! after every step that point and changes stayed inside them.
//!
//! Sessions run commands that start programs. The test's `PATH` holds
//! only a `sh` that does nothing, so no command line made of random
//! keys runs, and no other program is found. The keys typed leave out
//! `/`, `~` and `$`, so file names stay in the session's directory.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fmt;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use noel_core::frontend::Event;
use noel_core::key::{describe_keys, parse_keys};
use noel_core::testing::{Harness, TempDir};

/// How long a session may run before `C-g` is typed at it, and how long
/// it may then go on before it counts as hung.
const PATIENCE: Duration = Duration::from_secs(5);
const TIMEOUT: Duration = Duration::from_secs(60);

/// The stack a session runs on: the main thread's usual 8 MB.
const STACK: usize = 8 << 20;

/// The files sessions visit, by name, for their languages.
const FILES: &[(&str, &str)] = &[
    (
        "a.txt",
        "Hello, world.  This is a test.\n\n\tTabbed line with é and 漢字 and 👍🏽.\n\
         A long line: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\
         aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\nlast line, no newline",
    ),
    (
        "a.rs",
        "use std::fmt;\n\n/// Doc.\nfn main() {\n    let x = vec![1, 2, 3];\n    if x.len() > 2 {\n        \
         println!(\"{}\", \"str\"); // comment\n    }\n}\n\nstruct S<'a> { a: &'a str }\n",
    ),
    (
        "a.go",
        "package main\n\nimport \"fmt\"\n\nfunc main() {\n\tfor i := 0; i < 3; i++ {\n\t\t\
         fmt.Println(i) // c\n\t}\n}\n",
    ),
    (
        "a.py",
        "import os\n\ndef f(x):\n    \"\"\"Doc.\"\"\"\n    if x:\n        \
         return [i for i in range(3)]\n    return None\n\nclass C:\n    pass\n",
    ),
    (
        "a.md",
        "# Title\n\nSome *text* and `code`.\n\n- item one\n- item two\n  - nested\n\n\
         | a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn f() {}\n```\n\n## Two\n\n> quote\n",
    ),
    (
        "a.yaml",
        "a:\n  b: 1\n  c:\n    - x\n    - y\n# comment\nd: \"s\"\n",
    ),
    (
        "a.ts",
        "import {x} from './x';\n\nexport function f(a: number): string {\n  return `v=${a}`;\n}\n\n\
         const o = { k: [1, 2], f: () => 3 };\n",
    ),
    (
        "a.js",
        "/**\n * Doc.\n * @param {number} a\n */\nfunction f(a, b) {\n    if (a > 0) {\n        return `v=${a}`;\n    }\n    return b;\n}\n\n\
         const o = { k: [1, 2], f: () => 3 };\n",
    ),
    (
        "a.c",
        "#include <stdio.h>\n\nint main(void) {\n  /* c */\n  if (1) {\n    printf(\"hi\\n\");\n  }\n  \
         return 0;\n}\n",
    ),
    (
        "a.json",
        "{\n  \"a\": [1, 2, {\"b\": null}],\n  \"c\": \"d\"\n}\n",
    ),
    ("a.sh", "#!/bin/sh\nfor f in *; do\n  echo \"$f\"\ndone\n"),
    ("Makefile", "all: a b\n\techo hi\n\nX := 1\n"),
    ("a.tf", "resource \"x\" \"y\" {\n  a = 1\n  b = [1, 2]\n}\n"),
    (
        "a.sql",
        "SELECT a, b FROM t WHERE x = 1;\nCREATE TABLE t (a int);\n",
    ),
    ("a.diff", "--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n-a\n+b\n c\n"),
    (
        "a.textproto",
        "# c\nname: \"a\\n# b\"\npool <\n  size: 1.5f\n  tags: [A, -inf]\n>\n[x.y] { n: 0x1 }\n",
    ),
    (
        "queries/a.scm",
        ";; c\n((call\n   name: (id) @f . (_)* !type)\n (#eq? @f \"g\\n\"))\n[\"a\" \"b\"] @k\n(MISSING \";\")\n",
    ),
    (
        "a.cc",
        "#include <vector>\n\nnamespace n {\n/** Doc. */\ntemplate <typename T>\nclass A : public B\n{\npublic:\n  \
         A () : x_ ('<') {}\n  T f (int x) const { // c\n    return x > 0 ? g<int> (R\"(a )\" \"b\") : T{};\n  }\n\n\
         private:\n  char x_;\n};\n}  // namespace n\n",
    ),
    (
        "A.java",
        "/** Doc. */\n@Deprecated\nclass A<T> {\n    char c = '(';\n    String s = \"\"\"\n        x)\"\"\";\n\
         \n    int f(int x) { // c\n        return x > 0 ? g(y -> y) : 0;\n    }\n}\n",
    ),
    (
        "a.zig",
        "//! Doc.\nconst std = @import(\"std\");\n\npub fn f(x: u8) !u8 {\n    const s =\n        \\\\a ( b\n    ;\n    \
         if (x == ')') return error.No;\n    return switch (x) {\n        0 => s.len,\n        else => g(.{ .a = x }) orelse\n            1,\n    };\n}\n\n\
         test \"t\" {}\n",
    ),
    (
        "CMakeLists.txt",
        "# c\n#[[ b\n]]\nproject(p)\nif(A AND (B OR C))\n  set(S a.c \"b ${X}\\n(\" [[r )]] -D${Y})\nelse()\n  \
         foreach(f IN LISTS S)\n  endforeach()\nendif()\nfunction(f a)\n  g(\n    ${a}\n  )\nendfunction()\n",
    ),
    (
        "go.work",
        "// c\ngo 1.24\n\ntoolchain go1.24.1\n\nuse (\n\t.\n\t\"./a b\"\n)\n\nreplace example.com/a => ../a\n",
    ),
    (
        "tally.rb",
        include_str!("../../../tests/highlight/samples/tally.rb"),
    ),
    (
        "view.php",
        include_str!("../../../tests/highlight/samples/view.php"),
    ),
    (
        "counter.ex",
        include_str!("../../../tests/highlight/samples/counter.ex"),
    ),
    (
        "list.heex",
        include_str!("../../../tests/highlight/samples/list.heex"),
    ),
    (
        "users.html.erb",
        include_str!("../../noel-syntax/tests/indent/samples/users.html.erb"),
    ),
    (
        "List.vue",
        include_str!("../../noel-syntax/tests/indent/samples/List.vue"),
    ),
    (
        "Item.svelte",
        include_str!("../../noel-syntax/tests/indent/samples/Item.svelte"),
    ),
    (
        "default.nix",
        include_str!("../../noel-syntax/tests/indent/samples/default.nix"),
    ),
    (
        "main.dart",
        include_str!("../../noel-syntax/tests/indent/samples/main.dart"),
    ),
    (
        "Main.scala",
        include_str!("../../noel-syntax/tests/indent/samples/Main.scala"),
    ),
    (
        "pom.xml",
        include_str!("../../noel-syntax/tests/indent/samples/pom.xml"),
    ),
    (
        "schema.graphql",
        include_str!("../../noel-syntax/tests/indent/samples/schema.graphql"),
    ),
    (
        "theme.scss",
        include_str!("../../noel-syntax/tests/indent/samples/theme.scss"),
    ),
    (
        "Card.astro",
        include_str!("../../noel-syntax/tests/indent/samples/Card.astro"),
    ),
    (
        "schema.prisma",
        include_str!("../../noel-syntax/tests/indent/samples/schema.prisma"),
    ),
    (
        "paper.tex",
        include_str!("../../noel-syntax/tests/indent/samples/paper.tex"),
    ),
    (
        "report.typ",
        include_str!("../../noel-syntax/tests/indent/samples/report.typ"),
    ),
    (
        "Main.hs",
        include_str!("../../noel-syntax/tests/indent/samples/Main.hs"),
    ),
    (
        "parser.ml",
        include_str!("../../noel-syntax/tests/indent/samples/parser.ml"),
    ),
    (
        "parser.mli",
        include_str!("../../noel-syntax/tests/indent/samples/parser.mli"),
    ),
    (
        "core.clj",
        include_str!("../../noel-syntax/tests/indent/samples/core.clj"),
    ),
    (
        "server.erl",
        include_str!("../../noel-syntax/tests/indent/samples/server.erl"),
    ),
    (
        "main.gleam",
        include_str!("../../noel-syntax/tests/indent/samples/main.gleam"),
    ),
    (
        "config.fish",
        include_str!("../../noel-syntax/tests/indent/samples/config.fish"),
    ),
    (
        "env.nu",
        include_str!("../../noel-syntax/tests/indent/samples/env.nu"),
    ),
    (
        "main.odin",
        include_str!("../../noel-syntax/tests/indent/samples/main.odin"),
    ),
    (
        "shader.frag",
        include_str!("../../noel-syntax/tests/indent/samples/shader.frag"),
    ),
    (
        "shader.wgsl",
        include_str!("../../noel-syntax/tests/indent/samples/shader.wgsl"),
    ),
    (
        "schema.cue",
        include_str!("../../noel-syntax/tests/indent/samples/schema.cue"),
    ),
    (
        "policy.rego",
        include_str!("../../noel-syntax/tests/indent/samples/policy.rego"),
    ),
    (
        "Dockerfile",
        include_str!("../../noel-syntax/tests/indent/samples/Dockerfile"),
    ),
    (
        "go.mod",
        include_str!("../../noel-syntax/tests/indent/samples/go.mod"),
    ),
    (
        "a.lua",
        "#!/usr/bin/env lua\n-- c (\n--[[ b\n] ]]\nlocal M = { n = \"a (b\", [1] = 'c', s = [[l\n]] }\n\
         function M.f(a, ...)\n    if a and not M.n then\n        return a .. \"\\n\", #a\n    \
         elseif a then\n        for i = 1, 2 do print(i) end\n    else\n        \
         repeat a = a - 1 until a < 0\n    end\n    g(function()\n          return 1\n      end)\nend\n\
         return M\n",
    ),
    (
        "A.cs",
        "// c (\n/* b\n * d */\nusing System;\nnamespace N\n{\n    [Serializable]\n    class A<T> : B\n    {\n        \
         string s = \"a (b\", v = @\"c:\\d\", r = \"\"\"raw\"\"\";\n        char c = '(';\n        \
         int F(List<int> xs, int? n = null)\n        {\n            if (n is int m && m > 0) { return m; }\n            \
         foreach (var x in xs) G(x);\n#if DEBUG\n            return $\"{s}: {xs[0]}\".Length;\n#endif\n            \
         return xs.Count switch { 0 => 1, _ => 2 };\n        }\n    }\n    enum E { P, Q }\n}\n",
    ),
    (
        "a.css",
        "/* c */\n@media (min-width: 600px) {\n    .card {\n        color: #ff0000;\n        background: rgb(0, 255, 0);\n        margin: 10px auto;\n    }\n}\n",
    ),
    (
        "a.html",
        "<!DOCTYPE html>\n<html lang=\"en\">\n  <!-- note -->\n  <style>\n    /* css */\n    .a { color: red; }\n  </style>\n  <body>\n    <p>Hello world.</p>\n    <script>\n      /** @param x */\n      function f(x) { return x + 1; }\n    </script>\n  </body>\n</html>\n",
    ),
    (
        "pure.html",
        "<!-- -*- mode: html -*- -->\n<!DOCTYPE html>\n<div class=\"a\">\n  <p>Hello world.</p>\n  <img src=\"x.png\" />\n</div>\n",
    ),
    (
        "Main.kt",
        "/** Doc. */\n@Suppress(\"unused\")\nclass Box<T>(val xs: List<T>) {\n    /* outer /* ( */ */\n    \
         fun `run all`(n: Int): String {\n        val s = \"n=$n (${xs.size})\"\n        val r = \"\"\"\n            a )\n        \"\"\".trimIndent()\n        \
         return when (n) {\n            0 -> s\n            else -> r\n        }\n    }\n}\n",
    ),
    (
        "build.gradle.kts",
        "plugins {\n    kotlin(\"jvm\") version \"2.0.0\"\n}\n\ndependencies {\n    implementation(\"org.example:lib:1.0\")\n}\n",
    ),
    (
        "a.swift",
        "/// Doc.\n/* a /* b ( */ */\n@MainActor\nactor A<T: Sendable> {\n    var x = 1\n    func f(_ y: Int) -> String {\n        \
         switch y {\n        case 0:\n            return \"a \\(y) (\"\n        default:\n            #if DEBUG\n            \
         return #\"raw \\#(y)\"#\n            #endif\n            return \"\"\"\n                multi\n                \"\"\"\n        \
         }\n    }\n}\n",
    ),
    ("empty.txt", ""),
];

/// Characters typed, in `kbd` notation: letters that are also keys in
/// noel's special buffers, delimiters, and text wider than a byte or
/// narrower than a column.
const CHARS: &[&str] = &[
    "a", "b", "e", "f", "g", "n", "o", "p", "q", "r", "s", "t", "x", "y", "z", "A", "Z", "0", "1",
    "2", "9", "SPC", "SPC", "(", ")", "[", "]", "{", "}", "\"", "'", "`", "*", "#", ";", ":", ".",
    ",", "-", "_", "=", "+", "<", ">", "|", "\\", "!", "?", "%", "^", "&", "@", "é", "漢", "👍",
    "\u{301}", "\u{200d}",
];

/// Keys worth typing more often than their share of the bindings.
const COMMON: &[&str] = &[
    "RET",
    "RET",
    "TAB",
    "TAB",
    "DEL",
    "DEL",
    "C-g",
    "C-g",
    "ESC",
    "<up>",
    "<down>",
    "<left>",
    "<right>",
    "<home>",
    "<end>",
    "<next>",
    "<prior>",
    "<deletechar>",
    "S-<right>",
    "S-<down>",
    "M-p",
    "M-n",
    "C-j",
    "C-q",
];

/// Answers to the questions commands ask.
const ANSWERS: &[&str] = &[
    "y",
    "n",
    "!",
    "q",
    ".",
    ",",
    "^",
    "y e s RET",
    "n o RET",
    "C-g",
];

const PASTES: &[&str] = &[
    "pasted text",
    "line1\nline2\n",
    "",
    "tab\there",
    "é漢👍",
    "\x1b[31m",
    "(((",
    "}\n}\n",
];

/// Frame sizes, down to ones no window fits in.
const SIZES: &[(u16, u16)] = &[
    (80, 24),
    (200, 50),
    (100, 30),
    (150, 8),
    (40, 10),
    (20, 6),
    (10, 4),
    (3, 3),
    (1, 1),
];

/// xorshift64.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..8 {
            r.next();
        }
        r
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

#[derive(Clone, Debug)]
enum Step {
    /// Keys in `kbd` notation.
    Keys(String),
    Resize(u16, u16),
    Paste(String),
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Keys(k) => write!(f, "{k}"),
            Step::Resize(c, r) => write!(f, "<resize {c}x{r}>"),
            Step::Paste(p) => write!(f, "<paste {p:?}>"),
        }
    }
}

/// A file, a frame size and what is typed.
#[derive(Clone)]
struct Session {
    file: usize,
    restriction: Option<std::ops::Range<usize>>,
    size: (u16, u16),
    steps: Vec<Step>,
}

impl fmt::Display for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let steps: Vec<String> = self.steps.iter().map(Step::to_string).collect();
        if let Some(r) = &self.restriction {
            write!(f, "narrowed to {r:?}, ")?;
        }
        write!(
            f,
            "{} at {}x{}: {}",
            FILES[self.file].0,
            self.size.0,
            self.size.1,
            steps.join(" | ")
        )
    }
}

/// What sessions are made from: every key sequence bound in any keymap,
/// and every command's name.
struct Vocabulary {
    bound: Vec<String>,
    commands: Vec<String>,
}

impl Vocabulary {
    fn new() -> Vocabulary {
        let h = Harness::new();
        let mut bound: Vec<String> =
            h.ed.keymaps
                .ids()
                .flat_map(|m| h.ed.keymaps.bindings(m))
                .map(|(keys, _)| describe_keys(&keys))
                .collect();
        bound.sort();
        bound.dedup();
        let commands =
            h.ed.commands
                .names()
                .into_iter()
                // The command that panics on purpose (design §22).
                .filter(|n| n != "debug-panic")
                .collect();
        Vocabulary { bound, commands }
    }
}

fn generate(v: &Vocabulary, seed: u64, steps: usize) -> Session {
    let mut rng = Rng::new(seed);
    // Most sessions start at the usual size.
    let size = if rng.below(3) == 0 {
        *rng.pick(SIZES)
    } else {
        (80, 24)
    };
    let file = rng.below(FILES.len());
    let steps = (0..steps)
        .map(|_| match rng.below(100) {
            0..=34 => Step::Keys(rng.pick(&v.bound).clone()),
            35..=59 => Step::Keys(rng.pick(CHARS).to_string()),
            60..=71 => Step::Keys(rng.pick(COMMON).to_string()),
            72..=76 => Step::Keys(match rng.below(6) {
                0 => "C-u".to_string(),
                1 => "C-u C-u".to_string(),
                2 => "M--".to_string(),
                3 => format!("C-u {}", rng.below(10)),
                4 => format!("C-u - {}", rng.below(10)),
                _ => format!("M-{} {}", rng.below(10), rng.below(10)),
            }),
            77..=86 => {
                let typed: Vec<String> = rng
                    .pick(&v.commands)
                    .chars()
                    .map(|c| c.to_string())
                    .collect();
                Step::Keys(format!("M-x {} RET", typed.join(" ")))
            }
            87..=91 => Step::Keys(rng.pick(ANSWERS).to_string()),
            92..=95 => {
                let (c, r) = *rng.pick(SIZES);
                Step::Resize(c, r)
            }
            _ => Step::Paste(rng.pick(PASTES).to_string()),
        })
        .collect();
    Session {
        file,
        restriction: None,
        size,
        steps,
    }
}

/// Commands that can edit or move around any accessible text but
/// shouldn't change the restriction or replace the buffer itself.
fn generate_narrowed(seed: u64, count: usize) -> Session {
    const EDIT: &[&str] = &[
        "M-<",
        "M->",
        "C-a",
        "C-e",
        "C-n",
        "C-p",
        "C-f",
        "C-b",
        "C-v",
        "M-v",
        "C-l",
        "M-f",
        "M-b",
        "M-}",
        "M-{",
        "M-a",
        "M-e",
        "C-M-f",
        "C-M-b",
        "C-M-u",
        "C-M-d",
        "C-M-n",
        "C-M-p",
        "C-M-h",
        "C-M-t",
        "C-M-k",
        r"C-M-\",
        "C-x C-t",
        "C-t",
        "M-t",
        "M-u",
        "M-l",
        "M-c",
        "M-q",
        "M-j",
        "M-;",
        "M-^",
        "M-SPC",
        "C-x 2",
        "C-x 3",
        "C-x 0",
        "C-x 1",
        "C-x o",
        "C-x =",
        "C-x h",
        "C-SPC",
        "C-x C-x",
        "C-g",
        "M-@",
        "C-u C-SPC",
        "M-w",
        "C-y",
        "M-y",
        "C-w",
        "M-d",
        "M-DEL",
        "C-k",
        "C-d",
        "DEL",
        "C-o",
        "RET",
        "TAB",
        "C-j",
        "C-/",
        "C-?",
        "C-/",
        "C-x r k",
        "C-x r y",
        "C-x SPC",
        "C-M-s . RET",
        "C-M-r . RET",
        "C-s a RET",
        "C-r x RET",
        "M-% e RET z RET !",
        "C-x [",
        "C-x ]",
    ];
    let mut rng = Rng::new(seed);
    let file = rng.below(FILES.len());
    let text = FILES[file].1;
    let mut positions: Vec<_> = text.char_indices().map(|(pos, _)| pos).collect();
    positions.push(text.len());
    let a = *rng.pick(&positions);
    let b = *rng.pick(&positions);
    let restriction = Some(a.min(b)..a.max(b));
    let size = *rng.pick(SIZES);
    let steps = (0..count)
        .map(|_| match rng.below(100) {
            0..=5 => {
                let (cols, rows) = *rng.pick(SIZES);
                Step::Resize(cols, rows)
            }
            6..=12 => Step::Paste(rng.pick(PASTES).to_string()),
            13..=25 => Step::Keys(rng.pick(CHARS).to_string()),
            _ => Step::Keys(rng.pick(EDIT).to_string()),
        })
        .collect();
    Session {
        file,
        restriction,
        size,
        steps,
    }
}

thread_local! {
    /// Whether this thread runs a session, and the first panic in it, as
    /// its place and message.
    static IN_SESSION: Cell<bool> = const { Cell::new(false) };
    static PANIC: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
}

/// Panics on the threads sessions start (process readers, parse workers),
/// which no session can be blamed for.
static STRAY: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn record_panics() {
    std::panic::set_hook(Box::new(|info| {
        let at = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let payload = info.payload();
        let msg = payload
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        if IN_SESSION.get() {
            PANIC.with_borrow_mut(|p| {
                p.get_or_insert((at, msg));
            });
        } else {
            STRAY.lock().unwrap().push(format!("{at}: {msg}"));
        }
    }));
}

enum Outcome {
    /// Whether it took a `C-g` to finish.
    Finished(bool),
    /// The first panic: its place, its message, and how many steps had
    /// been typed.
    Panicked(String, String, usize),
    Hung,
}

fn run(s: &Session) -> Outcome {
    let s = s.clone();
    let (tx, rx) = mpsc::channel();
    let (interrupt_tx, interrupt_rx) = mpsc::channel();
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            IN_SESSION.set(true);
            let typed = Cell::new(0);
            // A panic no command or redisplay caught ends the session
            // here, as it would end noel.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (name, contents) = FILES[s.file];
                let mut h = Harness::with_size(s.size.0, s.size.1).file(name, contents);
                // Dired can reach the parent directory without typing "/".
                h.ed.dired_root = Some(h.dir.path().canonicalize().unwrap());
                let buffer = h.ed.current;
                if let Some(r) = s.restriction.clone() {
                    h.ed.cur_mut().text.narrow(r);
                }
                let _ = interrupt_tx.send(h.frontend.state.borrow().interrupt.clone());
                h.run();
                for step in &s.steps {
                    if PANIC.with_borrow(Option::is_some) {
                        break;
                    }
                    typed.set(typed.get() + 1);
                    {
                        let mut f = h.frontend.state.borrow_mut();
                        match step {
                            Step::Keys(k) => {
                                f.queue
                                    .extend(parse_keys(k).unwrap().into_iter().map(Event::Key));
                            }
                            Step::Resize(cols, rows) => {
                                f.size = (*cols, *rows);
                                f.queue.push_back(Event::Resize {
                                    cols: *cols,
                                    rows: *rows,
                                });
                            }
                            Step::Paste(p) => f.queue.push_back(Event::Paste(p.clone())),
                        }
                    }
                    h.run();
                    if let Some(r) = &s.restriction {
                        let t = &h.ed.buf(buffer).text;
                        assert_eq!(t.point(), t.clip(t.point()));
                        assert_eq!(t.point_min(), r.start);
                        assert_eq!(t.len() - t.point_max(), contents.len() - r.end);
                        assert_eq!(t.slice_string(0..t.point_min()), &contents[..r.start]);
                        assert_eq!(t.slice_string(t.point_max()..t.len()), &contents[r.end..]);
                        for w in h.ed.windows_showing(buffer) {
                            let pt = h.ed.window_point(w);
                            assert_eq!(pt, t.clip(pt));
                            let start = h.ed.window_start(w);
                            assert_eq!(start, t.clip(start));
                            for row in &h.ed.win(w).rows {
                                assert_eq!(row.start, t.clip(row.start));
                                assert_eq!(row.end, t.clip(row.end));
                            }
                        }
                    }
                }
            }));
            let _ = tx.send((PANIC.take(), typed.get()));
        })
        .unwrap();
    let outcome = |(panic, typed): (Option<(String, String)>, usize), quit: bool| match panic {
        Some((at, msg)) => Outcome::Panicked(at, msg, typed),
        None => Outcome::Finished(quit),
    };
    if let Ok(done) = rx.recv_timeout(PATIENCE) {
        return outcome(done, false);
    }
    // Something runs on: a macro that never fails, as random keys may
    // define, runs in Emacs too until `C-g`. Typed over and over, as each
    // one ends one command, it must let the session end.
    let started = Instant::now();
    let interrupt = interrupt_rx.try_recv().ok();
    while started.elapsed() < TIMEOUT {
        if let Some(i) = &interrupt {
            i.store(true, Ordering::SeqCst);
        }
        if let Ok(done) = rx.recv_timeout(Duration::from_millis(50)) {
            return outcome(done, true);
        }
    }
    Outcome::Hung
}

/// The session without the steps its panic at `at` doesn't need.
fn minimize(mut s: Session, at: &str, typed: usize) -> Session {
    s.steps.truncate(typed);
    let mut i = s.steps.len();
    while i > 0 {
        i -= 1;
        let mut shorter = s.clone();
        shorter.steps.remove(i);
        if matches!(run(&shorter), Outcome::Panicked(a, _, _) if a == at) {
            s = shorter;
        }
    }
    s
}

fn env_number(name: &str, default: u64) -> u64 {
    match std::env::var(name) {
        Ok(v) => v
            .parse()
            .unwrap_or_else(|_| panic!("{name}: not a number: {v}")),
        Err(_) => default,
    }
}

/// A directory holding only a `sh` that does nothing, to be the `PATH`.
fn empty_path() -> TempDir {
    let dir = TempDir::new("fuzz-path");
    let sh = dir.path().join("sh");
    std::fs::write(&sh, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&sh, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

#[test]
fn random_keys_never_panic() {
    let first = env_number("NOEL_FUZZ_SEED", 1);
    let sessions = env_number("NOEL_FUZZ_SESSIONS", 64);
    let steps = env_number("NOEL_FUZZ_STEPS", 100) as usize;
    let narrow = env_number("NOEL_FUZZ_NARROW", 0) != 0;
    let path = empty_path();
    // SAFETY: this is the binary's only test, and no other thread runs
    // yet.
    unsafe { std::env::set_var("PATH", path.path()) };
    record_panics();
    let vocabulary = Vocabulary::new();

    // Each place that panicked: how many sessions it ended, and the one
    // it ended soonest, with its seed and message.
    type Found = BTreeMap<String, (usize, usize, u64, String, Session)>;
    let found: Mutex<Found> = Mutex::new(BTreeMap::new());
    let hung: Mutex<Vec<(u64, Session)>> = Mutex::new(Vec::new());
    let next = AtomicU64::new(0);
    let quits = AtomicU64::new(0);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= sessions {
                        break;
                    }
                    let seed = first.wrapping_add(i);
                    let s = if narrow {
                        generate_narrowed(seed, steps)
                    } else {
                        generate(&vocabulary, seed, steps)
                    };
                    match run(&s) {
                        Outcome::Finished(false) => {}
                        Outcome::Finished(true) => {
                            quits.fetch_add(1, Ordering::Relaxed);
                        }
                        Outcome::Hung => hung.lock().unwrap().push((seed, s)),
                        Outcome::Panicked(at, msg, typed) => {
                            let mut found = found.lock().unwrap();
                            let e = found.entry(at).or_insert((0, typed, seed, msg, s));
                            e.0 += 1;
                        }
                    }
                }
            });
        }
    });

    let mut report = Vec::new();
    let mut found: Vec<_> = found.into_inner().unwrap().into_iter().collect();
    found.sort_by_key(|(_, e)| std::cmp::Reverse(e.0));
    for (at, (count, typed, seed, msg, s)) in found {
        let s = minimize(s, &at, typed);
        report.push(format!(
            "{at}: {msg}\n  in {count} sessions; from seed {seed}, {s}"
        ));
    }
    for (seed, s) in hung.into_inner().unwrap() {
        report.push(format!("seed {seed} ran on for {TIMEOUT:?} of C-g: {s}"));
    }
    for stray in STRAY.lock().unwrap().iter() {
        report.push(format!("on another thread: {stray}"));
    }
    // The test's own panic is the default hook's to print.
    let _ = std::panic::take_hook();
    if !report.is_empty() {
        let report = report.join("\n\n");
        let out = std::env::temp_dir().join("noel-random-keys-failures.txt");
        let _ = std::fs::write(&out, &report);
        panic!(
            "random keys broke noel (seeds {first} to {}, {steps} steps; full list in {}):\n\n{report}",
            first.wrapping_add(sessions).wrapping_sub(1),
            out.display(),
        );
    }
    eprintln!(
        "{sessions} sessions of {steps} random steps, from seed {first}, ran without a panic; \
         {} took a C-g to end",
        quits.into_inner()
    );
}
