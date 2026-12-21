//! Structure primitives on cases the recorded samples (structure.rs) don't
//! cover. Each expectation comes from the oracle Emacs where it has one, in the
//! mode named in the comment, or says why noel differs.

use noel_syntax::{Context, Lang, Structure};
use noel_text::Text;
use tree_sitter::Tree;

fn parse(lang: Option<Lang>, src: &str) -> (Text, Option<Tree>) {
    let tree = lang.map(|l| {
        let mut p = tree_sitter::Parser::new();
        p.set_language(&l.grammar()).unwrap();
        p.parse(src, None).unwrap()
    });
    (Text::from_str(src), tree)
}

/// The byte position of the `n`th occurrence of `pat` in `src`.
fn at(src: &str, pat: &str, n: usize) -> usize {
    src.match_indices(pat)
        .nth(n)
        .unwrap_or_else(|| panic!("{pat:?} #{n} not in {src:?}"))
        .0
}

#[test]
fn character_syntax_respects_quotes_and_accessible_comment_boundaries() {
    // dockerfile-ts-mode and go-mod-ts-mode scan double quotes and
    // line comments even when the grammar sees an opaque command.
    for (lang, delimiter) in [(Lang::Dockerfile, "#"), (Lang::GoMod, "//")] {
        let src = format!("ignored \"\nα \"\n{delimiter} β\" {delimiter} γ\nδ\n{delimiter} ε\nend");
        let (mut text, tree) = parse(Some(lang), &src);
        let begin = at(&src, "α", 0);
        let end = at(&src, "ε", 0) + "ε".len();
        text.narrow(begin..end);
        let s = Structure::new(&text, tree.as_ref(), Some(lang));
        assert_eq!(s.context_at(at(&src, "β", 0)), Context::String);
        assert_eq!(s.context_at(at(&src, "γ", 0)), Context::Comment);
        assert_eq!(s.context_at(end), Context::Comment);
        let segments = s.literal_segments();
        let comment_between = s.comment_lookup();
        for p in (begin..=end).filter(|&p| src.is_char_boundary(p)) {
            assert_eq!(comment_between(p, end), s.comment_between(p, end));
            assert_eq!(comment_between(begin, p), s.comment_between(begin, p));
            let context = segments
                .iter()
                .find(|(r, _)| r.contains(&p))
                .map_or(Context::Code, |(_, c)| *c);
            assert_eq!(s.context_at(p), context, "{lang:?} at {p}");
        }
    }
}

#[test]
fn rust_angle_brackets_are_lists_in_generics() {
    // rust-mode, with rust-match-angle-brackets: `<T: Clone>` and `<T>`
    // are lists; `<` and `>` as operators are punctuation.
    let src =
        "fn f<T: Clone>(v: Vec<T>) -> Option<T> {\n    if a < b && c > d { v } else { w }\n}\n";
    let (text, tree) = parse(Some(Lang::Rust), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Rust));
    assert_eq!(s.forward_sexp(4, 1), Ok(14));
    assert_eq!(s.forward_sexp(21, 1), Ok(24));
    let lt = at(src, "a < b", 0) + 1;
    assert_eq!(s.forward_sexp(lt, 1), Ok(lt + 4), "over ` < b`");
    let gt = at(src, "> d", 0);
    assert_eq!(s.forward_sexp(gt, 1), Ok(gt + 3), "over `> d`");
    let m = s.paren_match(4).unwrap();
    assert_eq!((m.here, m.there, m.mismatch), (4..5, Some(13..14), false));
}

#[test]
fn python_docstring_is_one_sexp() {
    // python-mode's own forward-sexp (python-nav-forward-sexp) moves over
    // a triple-quoted string; with only its syntax table, `"""` scans as
    // an empty string and a quote.
    let src = "def f():\n    \"\"\"Doc ( string.\"\"\"\n    return 1\n";
    let (text, tree) = parse(Some(Lang::Python), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Python)).character_scan();
    let start = at(src, "\"\"\"", 0);
    let end = at(src, "\"\"\"", 1) + 3;
    assert_eq!(s.forward_sexp(start, 1), Ok(end));
    assert_eq!(s.forward_sexp(end, -1), Ok(start));
    assert_eq!(s.context_at(start + 3), Context::String);
    assert_eq!(s.context_at(start + 1), Context::Code, "in the delimiter");
    // From inside, C-M-u leaves the string, as python-mode does.
    assert_eq!(s.up_list(at(src, "(", 1), -1), Ok(start));
}

#[test]
fn template_substitutions_are_code() {
    // The character scan knows `${}` holds code: C-M-u from `${a(|b)}`
    // goes to `(`, then `{`, then the backquote, and down-list moves there.
    // (typescript-ts-mode's lists, which the structure test checks, start
    // the substitution at `$`.)
    let src = "const s = `x ${a(b, [c])} y`;\n";
    let (text, tree) = parse(Some(Lang::TypeScript), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::TypeScript)).character_scan();
    let b = at(src, "b", 0);
    assert_eq!(s.context_at(b), Context::Code);
    assert_eq!(s.context_at(at(src, " y", 0)), Context::String);
    let paren = at(src, "(", 0);
    let brace = at(src, "{", 0);
    let tick = at(src, "`", 0);
    assert_eq!(s.up_list(b, -1), Ok(paren));
    assert_eq!(s.up_list(paren, -1), Ok(brace));
    assert_eq!(s.up_list(brace, -1), Ok(tick));
    assert_eq!(s.up_list(b, -3), Ok(tick));
    assert_eq!(
        s.up_list(tick, -1).unwrap_err().message,
        "At top level",
        "the string is at top level"
    );
    assert_eq!(s.down_list(b, 1), Ok(at(src, "[", 0) + 1));
    assert_eq!(s.forward_sexp(b, 2), Ok(at(src, "]", 0) + 1));
    // Forward out of the call, the substitution, then the string.
    assert_eq!(s.up_list(b, 2), Ok(at(src, "}", 0) + 1));
    assert_eq!(s.up_list(b, 3), Ok(at(src, ";", 0)));
    // The whole string is one sexp from outside.
    assert_eq!(s.forward_sexp(tick, 1), Ok(at(src, ";", 0)));
}

#[test]
fn python_f_string_interpolation() {
    // In python-mode an f-string is all string, and its start is the
    // quote; the tree has the `f` as part of the string, so C-M-u out of
    // it goes to the `f`.
    let src = "x = f\"a {b(c)} d\"\n";
    let (text, tree) = parse(Some(Lang::Python), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Python)).character_scan();
    let c = at(src, "c", 0);
    assert_eq!(s.context_at(c), Context::Code);
    assert_eq!(s.up_list(c, -1), Ok(at(src, "(", 0)));
    assert_eq!(s.up_list(c, -2), Ok(at(src, "{", 0)));
    assert_eq!(s.up_list(c, -3), Ok(at(src, "f", 0)));
    assert_eq!(s.forward_sexp(at(src, "f", 0), 1), Ok(at(src, "\n", 0)));
}

#[test]
fn shell_case_patterns() {
    // sh-mode: `(b)` is a list; the `)` after a pattern without `(` isn't
    // a bracket (sh-mode makes it a symbol constituent, so its C-M-f from
    // before `a` also takes the `)`; noel stops after `a`).
    let src = "f() {\n  case $1 in\n    a) echo \"(\" ;;\n    (b) echo b ;;\n  esac\n}\n";
    let (text, tree) = parse(Some(Lang::Bash), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Bash));
    let a = at(src, "a)", 0);
    assert_eq!(s.forward_sexp(a, 1), Ok(a + 1));
    let open = at(src, "(b)", 0);
    assert_eq!(s.forward_sexp(open, 1), Ok(open + 3));
    // The function body is still one list; in bash-ts-mode `case_statement`
    // is also a list, while sh-mode's character scan goes directly to `{`.
    let brace = at(src, "{", 0);
    let case_kw = at(src, "case", 0);
    assert_eq!(s.forward_sexp(brace, 1), Ok(src.len() - 1));
    assert_eq!(s.up_list(a, -1), Ok(case_kw));
    assert_eq!(s.character_scan().up_list(a, -1), Ok(brace));
    // `$1` is one sexp: sh-mode has `$` as an expression prefix.
    let dollar = at(src, "$1", 0);
    assert_eq!(s.forward_sexp(dollar + 2, -1), Ok(dollar));
}

#[test]
fn context_follows_emacs_at_delimiters() {
    // Go's character scan, as go-mode's syntax-ppss had it: inside a
    // string after its
    // opening quote, through its closing one; inside a line comment after
    // `//`, through the end of the line.
    let src = "x := \"a(b\" // c(\ny := 1\n";
    let (text, tree) = parse(Some(Lang::Go), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Go)).character_scan();
    let q = at(src, "\"", 0);
    assert_eq!(s.context_at(q), Context::Code);
    assert_eq!(s.context_at(q + 1), Context::String);
    assert_eq!(s.context_at(at(src, "\"", 1)), Context::String);
    assert_eq!(s.context_at(at(src, "\"", 1) + 1), Context::Code);
    let slash = at(src, "//", 0);
    assert_eq!(s.context_at(slash), Context::Code);
    assert_eq!(s.context_at(slash + 1), Context::Code);
    assert_eq!(s.context_at(slash + 2), Context::Comment);
    assert_eq!(s.context_at(at(src, "\n", 0)), Context::Comment);
    assert_eq!(s.context_at(at(src, "\n", 0) + 1), Context::Code);
    // down-list says so inside them, with Emacs's curved quote.
    assert_eq!(
        s.down_list(q + 2, 1).unwrap_err().message,
        "This command doesn\u{2019}t work in strings or comments"
    );
    // A block comment ends after `*/`.
    let src = "a /* b */ c";
    let (text, tree) = parse(Some(Lang::Go), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Go)).character_scan();
    assert_eq!(s.context_at(at(src, "*/", 0) + 1), Context::Comment);
    assert_eq!(s.context_at(at(src, "*/", 0) + 2), Context::Code);
}

#[test]
fn inside_strings_and_comments() {
    // Inside a string or comment, noel scans its text by characters and
    // its delimiters act as brackets. Emacs's modes scan the text as code
    // and run on into what follows; this is what treesit-forward-sexp
    // does instead.
    let src = "s := \"one (two) three\" // four (five\n";
    let (text, tree) = parse(Some(Lang::Go), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Go)).character_scan();
    let one = at(src, "one", 0);
    assert_eq!(s.forward_sexp(one, 1), Ok(one + 3));
    assert_eq!(s.forward_sexp(one, 2), Ok(at(src, ")", 0) + 1));
    let three = at(src, "three", 0);
    let close = at(src, "\"", 1);
    let err = s.forward_sexp(three + 5, 1).unwrap_err();
    assert_eq!(err.reason, Some("Containing expression ends prematurely"));
    assert_eq!(err.obstacle, close..close + 1);
    assert_eq!(
        s.forward_sexp(one, -1).unwrap_err().obstacle,
        one - 1..one - 1
    );
    // C-M-u escapes the string, as Emacs's does.
    assert_eq!(s.up_list(three, -1), Ok(one - 1));
    assert_eq!(s.up_list(at(src, "two", 0), -1), Ok(at(src, "(", 0)));
    // show-paren inside a string or comment matches within it.
    let m = s.paren_match(at(src, "(", 0)).unwrap();
    assert_eq!(m.there, Some(at(src, ")", 0)..at(src, ")", 0) + 1));
    let m = s.paren_match(at(src, "(", 1)).unwrap();
    assert_eq!((m.there, m.mismatch), (None, true));
}

#[test]
fn text_mode() {
    // text-mode: words are letters, digits, `'` and its symbol
    // characters (`-` and `_`); `"` is punctuation.
    let src = "It's \"foo-bar\" (baz_qux) [x]";
    let (text, _) = parse(None, src);
    let s = Structure::new(&text, None, None);
    assert_eq!(s.forward_sexp(0, 1), Ok(4));
    assert_eq!(s.forward_sexp(4, 1), Ok(at(src, "\" ", 0)));
    assert_eq!(s.forward_sexp(4, 2), Ok(at(src, ")", 0) + 1));
    assert_eq!(s.forward_sexp(src.len(), -1), Ok(at(src, "[", 0)));
    assert_eq!(s.context_at(6), Context::Code);
    assert_eq!(s.up_list(at(src, "baz", 0), -1), Ok(at(src, "(", 0)));
}

#[test]
fn scan_error_positions_count_characters() {
    // Emacs's positions are 1-based characters, not bytes.
    let src = "é ü (x";
    let (text, _) = parse(None, src);
    let s = Structure::new(&text, None, None);
    let err = s.forward_sexp(at(src, "(", 0), 1).unwrap_err();
    assert_eq!(err.message, "Scan error: \"Unbalanced parentheses\", 5, 7");
    assert_eq!(err.obstacle, at(src, "(", 0)..src.len());
}

#[test]
fn blink_matching_open() {
    // blink-matching-open in text-mode: "Mismatched parentheses" for
    // `(a]`, "No matching parenthesis found" for a lone `)`.
    let src = "(a] b) (c)";
    let (text, _) = parse(None, src);
    let s = Structure::new(&text, None, None);
    let m = s.matching_open(3).unwrap();
    assert_eq!((m.here, m.there, m.mismatch), (2..3, Some(0..1), true));
    let m = s.matching_open(at(src, ")", 0) + 1).unwrap();
    assert_eq!((m.there, m.mismatch), (None, true));
    let m = s.matching_open(src.len()).unwrap();
    assert_eq!((m.there, m.mismatch), (Some(7..8), false));
    assert_eq!(s.matching_open(1), None, "not after a closer");
    // show-paren: the same pair, as a mismatch.
    let m = s.paren_match(0).unwrap();
    assert_eq!((m.here, m.there, m.mismatch), (0..1, Some(2..3), true));
}

#[test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn short_blink_search_survives_a_scheduling_delay() {
    // A recorded session cannot control when the OS preempts the
    // editor. Simulate a pause longer than the parse budget.
    let src = "(a] more";
    let (text, _) = parse(None, src);
    let s = Structure::new(&text, None, None);
    let paused = std::cell::Cell::new(false);
    let m = s.blink_open_until(3, || {
        if !paused.replace(true) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        false
    });
    assert!(m.unwrap().mismatch);
    assert!(s.blink_open_until(3, || true).is_none());
}

#[test]
fn blink_open_looks_back_a_set_distance() {
    // blink-matching-open narrows the buffer to the 102,400 characters
    // before point (`blink-matching-paren-distance`). No oracle case
    // has this: one would hold 100 KB of text, twice. The oracle Emacs
    // says, with `)` typed at the end of a text that starts with `f(`
    // and is N characters long: nothing for N up to 102,400, and from
    // there on "No matching parenthesis found" in text-mode and
    // "Mismatched parentheses" in js-ts-mode, c-ts-mode and
    // rust-ts-mode, where the search goes by the tree of the narrowed
    // text.
    let filled = |n: usize, fill: &str| {
        let line = format!("{}\n", fill.repeat(50));
        let mut src = String::from("f(\n");
        src.push_str(&line.repeat((n - 3) / 51));
        src.push_str(&fill.repeat((n - 3) % 51));
        assert_eq!(src.chars().count(), n);
        src.push(')');
        src
    };
    // The distance counts characters, not bytes.
    for fill in ["a", "é"] {
        let near = filled(102_400, fill);
        let (text, _) = parse(None, &near);
        let s = Structure::new(&text, None, None);
        let m = s.blink_open(near.len()).unwrap();
        assert_eq!((m.there, m.mismatch), (Some(1..2), false), "{fill}");
        let far = filled(102_401, fill);
        let (text, _) = parse(None, &far);
        let s = Structure::new(&text, None, None);
        let m = s.blink_open(far.len()).unwrap();
        assert_eq!((m.there, m.mismatch), (None, true), "{fill}");
        // The other searches look as far as the text goes.
        let m = s.matching_open(far.len()).unwrap();
        assert_eq!((m.there, m.mismatch), (Some(1..2), false), "{fill}");
    }
    for lang in [Lang::JavaScript, Lang::C, Lang::Rust] {
        let far = filled(110_000, "a");
        let (text, tree) = parse(Some(lang), &far);
        let s = Structure::new(&text, tree.as_ref(), Some(lang));
        let m = s.blink_open(far.len()).unwrap();
        assert!(m.mismatch, "{lang:?}");
        assert_ne!(m.there, Some(1..2), "{lang:?}");
        // An opening bracket within the distance is found whatever
        // comes before it, at its place in the whole text.
        let src = format!("{}f(a,\nb)", "g(1);\n".repeat(30_000));
        let (text, tree) = parse(Some(lang), &src);
        let s = Structure::new(&text, tree.as_ref(), Some(lang));
        let open = src.len() - "(a,\nb)".len();
        let m = s.blink_open(src.len()).unwrap();
        assert_eq!(
            (m.here, m.there, m.mismatch),
            (src.len() - 1..src.len(), Some(open..open + 1), false),
            "{lang:?}"
        );
    }
}

#[test]
fn scanning_can_leave_a_directly_located_item_in_a_wide_file() {
    let item = "fn run() { test(42); }\n";
    let lang = Some(Lang::Rust);
    let (small, small_tree) = parse(lang, &item.repeat(3));
    let (big, big_tree) = parse(lang, &item.repeat(500));
    let reference = Structure::new(&small, small_tree.as_ref(), lang).character_scan();
    let wide = Structure::new(&big, big_tree.as_ref(), lang).character_scan();
    let offset = item.len() * 385;
    for (pos, n) in [(item.len() + 2, -2), (2 * item.len() - 1, 2)] {
        let want = reference.forward_sexp(pos, n).unwrap();
        assert!(want < item.len() || want > 2 * item.len());
        assert_eq!(wide.forward_sexp(pos + offset, n), Ok(want + offset));
    }
}

#[test]
fn blink_agrees_with_parsing_just_the_prefix() {
    // The oracle narrows the buffer before moving backward. Compare
    // against a fresh parse, including unfinished lists and comments.
    for (lang, src) in [
        (
            Lang::Rust,
            include_str!("../../../tests/highlight/samples/ring.rs"),
        ),
        (
            Lang::Go,
            include_str!("../../../tests/highlight/samples/cache.go"),
        ),
        (
            Lang::Tsx,
            include_str!("../../../tests/highlight/samples/TaskList.tsx"),
        ),
        (
            Lang::JavaScript,
            "f([a), b] /* ) */
g(')'); h(x))",
        ),
        (
            Lang::Python,
            "if foo(bar[0]):
    x = [foo(é)] # )
",
        ),
        (
            Lang::Rust,
            "fn f() { let é = (abc[0], nested(x)); /* ) */ }",
        ),
    ] {
        let (text, tree) = parse(Some(lang), src);
        let s = Structure::new(&text, tree.as_ref(), Some(lang));
        for (i, _) in src.match_indices([')', ']', '}']) {
            let pos = i + 1;
            let (prefix, tree) = parse(Some(lang), &src[..pos]);
            let want = Structure::new(&prefix, tree.as_ref(), Some(lang)).matching_open(pos);
            assert_eq!(s.blink_open(pos), want, "{lang:?} at {pos}");
        }
    }
}

#[test]
fn blink_context() {
    // blink-paren-open-paren-line-string in text-mode.
    let src = "(\nfoo (bar\n  (x\n  prev line  \n\n   (\nbaz)))";
    let (text, _) = parse(None, src);
    let s = Structure::new(&text, None, None);
    assert_eq!(s.blink_context(0), "(");
    assert_eq!(s.blink_context(6), "foo (");
    assert_eq!(s.blink_context(13), "(x");
    assert_eq!(s.blink_context(34), "  prev line...(");
}

#[test]
fn node_path() {
    let src = "package main\n\nfunc main() {\n\tf(x)\n}\n";
    let (text, tree) = parse(Some(Lang::Go), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Go));
    let p = at(src, "(x", 0);
    assert_eq!(
        s.node_path(p),
        "source_file > function_declaration > body: block > statement_list > \
         expression_statement > call_expression > arguments: argument_list > \"(\" [31, 32)"
    );
    assert_eq!(
        s.node_path(at(src, "x", 0)),
        "source_file > function_declaration > body: block > statement_list > \
         expression_statement > call_expression > arguments: argument_list > identifier [32, 33)"
    );
    let (text, _) = parse(None, src);
    assert_eq!(
        Structure::new(&text, None, None).node_path(0),
        "No syntax tree"
    );
}

#[test]
fn empty_and_edges() {
    // At the buffer's edges with nothing to move over, Emacs's
    // forward-sexp goes to the edge without an error.
    for lang in [None, Some(Lang::Go)] {
        let (text, tree) = parse(lang, "");
        let s = Structure::new(&text, tree.as_ref(), lang).character_scan();
        assert_eq!(s.forward_sexp(0, 1), Ok(0));
        assert_eq!(s.forward_sexp(0, -1), Ok(0));
        assert_eq!(s.forward_list(0, 1), Ok(0));
        assert_eq!(s.up_list(0, -1).unwrap_err().message, "At top level");
        assert_eq!(
            s.down_list(0, 1).unwrap_err().message,
            "Scan error: \"Unbalanced parentheses\", 1, 1"
        );
        assert_eq!(s.beginning_of_defun(0, 1), None);
        // C-M-h sets an active, empty region even in an empty buffer.
        // Use the mode's ordinary defun rules here. The character-scan
        // override above disables Go's tree-sitter defun motion.
        let ordinary = Structure::new(&text, tree.as_ref(), lang);
        assert_eq!(ordinary.defun_range(0), Some(0..0));
        assert_eq!(s.defun_range(0), lang.is_none().then_some(0..0));
        assert_eq!(s.paren_match(0), None);
        assert_eq!(s.matching_open(0), None);
        assert_eq!(s.context_at(0), Context::Code);
    }
    let src = "f(x)  ";
    let (text, _) = parse(None, src);
    let s = Structure::new(&text, None, None);
    assert_eq!(s.forward_sexp(4, 1), Ok(src.len()));
    assert_eq!(s.forward_sexp(0, 0), Ok(0));
    assert_eq!(s.forward_sexp(0, i64::MAX), Ok(src.len()));
    assert_eq!(s.forward_sexp(src.len(), i64::MIN), Ok(0));
    assert_eq!(s.beginning_of_defun(3, i64::MIN), None);
}

/// Zig has no mode in Emacs to record: its motion is that of the
/// tree-sitter modes, over what brackets enclose, with functions, tests
/// and containers' declarations as defuns.
#[test]
fn zig_moves_over_brackets_strings_and_defuns() {
    let src = "const S = struct {\n    a: u8 = ')',\n\n    fn f(x: u8) u8 {\n        return g(x, \"(\") + @as(u8, 1);\n    }\n};\n\nconst m =\n    \\\\a ( b\n    \\\\c\n;\n\ntest \"t\" {\n    _ = S{ .a = 1 };\n}\n";
    let (text, tree) = parse(Some(Lang::Zig), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Zig));
    // Over a parameter list, an argument list with a bracket in a
    // string, and a block.
    let params = at(src, "(x: u8)", 0);
    assert_eq!(s.forward_sexp(params, 1), Ok(params + "(x: u8)".len()));
    let args = at(src, "(x, \"(\")", 0);
    assert_eq!(s.forward_sexp(args, 1), Ok(args + "(x, \"(\")".len()));
    let body = at(src, "{\n        return", 0);
    let body_end = at(src, "    }\n};", 0) + 5;
    assert_eq!(s.forward_sexp(body, 1), Ok(body_end));
    assert_eq!(s.forward_sexp(body_end, -1), Ok(body));
    // A character and a multiline string are strings, brackets and all.
    let ch = at(src, "')'", 0);
    assert_eq!(s.forward_sexp(ch, 1), Ok(ch + 3));
    assert_eq!(s.context_at(ch + 1), Context::String);
    assert_eq!(s.context_at(at(src, "( b", 0)), Context::String);
    // A builtin's name takes its `@`.
    let builtin = at(src, "@as", 0);
    assert_eq!(s.forward_sexp(builtin, 1), Ok(builtin + 3));
    // Out of the function's body, and to the bracket that matches.
    assert_eq!(s.up_list(at(src, "return", 0), -1), Ok(body));
    let m = s.paren_match(body).unwrap();
    assert_eq!(
        (m.here, m.there, m.mismatch),
        (body..body + 1, Some(body_end - 1..body_end), false)
    );
    // Defuns: the function in the struct, the struct, and the test.
    let f = at(src, "    fn f", 0);
    let st = at(src, "const S", 0);
    let test = at(src, "test \"t\"", 0);
    assert_eq!(s.beginning_of_defun(at(src, "return", 0), 1), Some(f));
    assert_eq!(s.beginning_of_defun(f, 1), Some(st));
    assert_eq!(s.beginning_of_defun(src.len(), 1), Some(test));
    // `C-M-h` takes the blank line before the defun too, as mark-defun
    // does.
    assert_eq!(
        s.defun_range(at(src, "_ = S", 0)),
        Some(test - 1..src.len())
    );
}

/// Kotlin has no built-in mode in Emacs to record: its motion follows the
/// tree-sitter modes over brackets, generic `<...>`, strings with
/// interpolations, nested comments, backtick identifiers, and defuns.
#[test]
fn kotlin_moves_over_brackets_generics_strings_and_defuns() {
    let src = "@Deprecated(\"old\")\nclass Box<T>(val x: List<Int>) {\n    /* outer /* ( */ still */\n    fun `keep total`(a: String = \"hi ${x.size} (\"): Int {\n        val raw = \"\"\"\n            (not a bracket)\n        \"\"\"\n        loop@ for (n in x) {\n            return@`keep total` n\n        }\n        return raw.length\n    }\n}\n\nobject Helper {\n    fun id(v: Int) = v\n}\n";
    let (text, tree) = parse(Some(Lang::Kotlin), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Kotlin));
    // Annotation prefix `@` moves as one sexp with its name.
    let ann = at(src, "@Deprecated", 0);
    assert_eq!(s.forward_sexp(ann, 1), Ok(ann + "@Deprecated".len()));
    // Generic angle brackets match and move as one list.
    let type_arg = at(src, "<Int>", 0);
    assert_eq!(s.forward_sexp(type_arg, 1), Ok(type_arg + "<Int>".len()));
    let gm = s.paren_match(type_arg).unwrap();
    assert_eq!(
        (gm.here, gm.there, gm.mismatch),
        (
            type_arg..type_arg + 1,
            Some(type_arg + 4..type_arg + 5),
            false
        )
    );
    // Nested block comment stays a single comment context.
    assert_eq!(s.context_at(at(src, "still", 0)), Context::Comment);
    // Backtick-escaped identifier moves as one sexp despite spaces.
    let bt = at(src, "`keep total`", 0);
    assert_eq!(s.forward_sexp(bt, 1), Ok(bt + "`keep total`".len()));
    assert_eq!(s.forward_sexp(bt + "`keep total`".len(), -1), Ok(bt));
    // String with interpolation moves as one sexp from outside, while
    // code inside `${...}` is Code.
    let str_pos = at(src, "\"hi ${x.size} (\"", 0);
    assert_eq!(
        s.forward_sexp(str_pos, 1),
        Ok(str_pos + "\"hi ${x.size} (\"".len())
    );
    assert_eq!(s.context_at(at(src, "x.size", 0)), Context::Code);
    assert_eq!(s.context_at(at(src, "(not a bracket)", 0)), Context::String);
    // Label `loop@` moves as one sexp.
    let lbl = at(src, "loop@", 0);
    assert_eq!(s.forward_sexp(lbl, 1), Ok(lbl + "loop@".len()));
    // Defuns: nested function, enclosing class, and top-level object.
    let f = at(src, "    fun `keep total`", 0);
    let cls = at(src, "@Deprecated", 0);
    let obj = at(src, "object Helper", 0);
    assert_eq!(s.beginning_of_defun(at(src, "return raw", 0), 1), Some(f));
    assert_eq!(s.beginning_of_defun(f, 1), Some(cls));
    assert_eq!(s.beginning_of_defun(src.len(), 1), Some(obj));
}

#[test]
fn swift_moves_over_brackets_generics_strings_comments_and_defuns() {
    let src = "\
/* outer /* inner ( */ ) */
@MainActor
actor Store<K: Hashable, V> {
    var items: [K: V] = [:]

    init?(seed: V) {
        let a = \"hi \\(foo(seed))\"
        let b = #\"raw ( \\#(seed) )\"#
        let c = \"\"\"
            line ( one
            \"\"\"
        let d = #/[a-z]+/#
        _ = (a, b, c, d)
    }

    func get(_ key: K) -> V? {
        items[key]
    }
}
";
    let (text, tree) = parse(Some(Lang::Swift), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Swift));

    // Nested block comments are a single comment atom, ignoring inner `(`.
    assert_eq!(s.context_at(at(src, "inner", 0)), Context::Comment);
    assert_eq!(s.context_at(at(src, ") */", 0)), Context::Comment);

    // `@MainActor` is one symbol.
    let attr = at(src, "@MainActor", 0);
    assert_eq!(s.forward_sexp(attr, 1), Ok(attr + "@MainActor".len()));

    // Generic `<K: Hashable, V>` pairs as a list and matches parens.
    let generics = at(src, "<K: Hashable, V>", 0);
    let generics_end = generics + "<K: Hashable, V>".len();
    assert_eq!(s.forward_sexp(generics, 1), Ok(generics_end));
    assert_eq!(s.forward_sexp(generics_end, -1), Ok(generics));
    let m = s.paren_match(generics).unwrap();
    assert_eq!(
        (m.here, m.there, m.mismatch),
        (
            generics..generics + 1,
            Some(generics_end - 1..generics_end),
            false
        )
    );

    // Regular, interpolated, raw, multiline and regex literals.
    let interp_call = at(src, "foo(seed)", 0);
    assert_eq!(s.context_at(interp_call + 1), Context::Code);
    assert_eq!(s.context_at(at(src, "hi ", 0)), Context::String);
    let raw = at(src, "#\"raw", 0);
    let raw_end = at(src, ")\"#", 0) + 3;
    assert_eq!(s.forward_sexp(raw, 1), Ok(raw_end));
    assert_eq!(s.context_at(at(src, "( \\#", 0)), Context::String);
    assert_eq!(s.context_at(at(src, "seed) )\"#", 0) + 1), Context::Code);
    assert_eq!(s.context_at(at(src, "line ( one", 0)), Context::String);
    let rx = at(src, "#/[a-z]+/#", 0);
    assert_eq!(s.forward_sexp(rx, 1), Ok(rx + "#/[a-z]+/#".len()));
    assert_eq!(s.context_at(rx + 3), Context::String);

    // `literal_segments` agrees with `context_at` at every character boundary.
    let segs = s.literal_segments();
    for (p, _) in text.chars_from(0) {
        let seg = segs
            .iter()
            .find(|(r, _)| r.contains(&p))
            .map_or(Context::Code, |(_, c)| *c);
        assert_eq!(seg, s.context_at(p), "mismatch at byte {p}");
    }

    // Defuns: nested `init?`, `func get`, and enclosing `actor Store`.
    let actor = at(src, "@MainActor", 0);
    let init = at(src, "    init?", 0);
    let get = at(src, "    func get", 0);
    assert_eq!(s.beginning_of_defun(at(src, "items[key]", 0), 1), Some(get));
    assert_eq!(s.beginning_of_defun(get, 1), Some(init));
    assert_eq!(s.beginning_of_defun(init, 1), Some(actor));
    assert_eq!(
        s.end_of_defun(at(src, "items[key]", 0), 1),
        Some(at(src, "    }\n}\n", 0) + 6)
    );

    // Unclosed raw strings and regex literals ending in multibyte UTF-8 must
    // keep valid character boundaries across every structure query.
    for broken in ["let s = ##\"日本語", "let r = #/é"] {
        let (text, tree) = parse(Some(Lang::Swift), broken);
        let s = Structure::new(&text, tree.as_ref(), Some(Lang::Swift));
        let _ = s.literal_segments();
        for (p, _) in text.chars_from(0) {
            let _ = s.context_at(p);
        }
    }
}

#[test]
fn definitions_and_interpolation_in_scripts() {
    for (lang, src, function, inner) in [
        (
            Lang::Ruby,
            "class M\n  def show(x)\n    puts \"hé #{work(x)}\"\n  end\nend\n",
            "def show",
            "work",
        ),
        (
            Lang::Elixir,
            "defmodule M do\n  def show(x) do\n    IO.puts(\"hé #{work(x)}\")\n  end\nend\n",
            "def show",
            "work",
        ),
        (
            Lang::Php,
            "<?php\nfunction show($name) {\n    echo \"hé $name\";\n}\n",
            "function show",
            "$name\"",
        ),
    ] {
        let (text, tree) = parse(Some(lang), src);
        let s = Structure::new(&text, tree.as_ref(), Some(lang));
        let body = at(src, inner, 0) + 1;
        assert_eq!(s.context_at(at(src, "hé", 0)), Context::String, "{lang:?}");
        assert_eq!(s.context_at(body), Context::Code, "{lang:?}");
        assert_eq!(
            s.defun_at(body).unwrap().start,
            at(src, function, 0),
            "{lang:?}"
        );
    }
}

#[test]
fn nix_dart_and_scala_structure() {
    // Nix: block comments, indented strings, `${...}` interpolation as code,
    // and attrset defuns.
    let nix = "/* block ( */\n{\n  msg = ''hello ${toString (1 + 2)}'';\n  other = 3;\n}\n";
    let (text, tree) = parse(Some(Lang::Nix), nix);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Nix));
    assert_eq!(s.context_at(at(nix, "block", 0)), Context::Comment);
    assert_eq!(s.context_at(at(nix, "hello", 0)), Context::String);
    assert_eq!(s.context_at(at(nix, "toString", 0)), Context::Code);
    let interp_paren = at(nix, "(1 + 2)", 0);
    assert_eq!(
        s.forward_sexp(interp_paren, 1),
        Ok(interp_paren + "(1 + 2)".len())
    );
    assert_eq!(
        s.beginning_of_defun(at(nix, "toString", 0), 1),
        Some(at(nix, "  msg =", 0))
    );

    // Dart: `/** ... */` documentation_block_comment, `<K, V>` generic list,
    // template interpolation, and defun motion.
    let dart =
        "/** Doc ( */\nclass Box<K, V> {\n  String show(K k) => 'val: ${k.toString()}';\n}\n";
    let (text, tree) = parse(Some(Lang::Dart), dart);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Dart));
    assert_eq!(s.context_at(at(dart, "Doc", 0)), Context::Comment);
    assert_eq!(s.context_at(at(dart, "val:", 0)), Context::String);
    assert_eq!(s.context_at(at(dart, "k.toString", 0)), Context::Code);
    let generics = at(dart, "<K, V>", 0);
    assert_eq!(s.forward_sexp(generics, 1), Ok(generics + "<K, V>".len()));
    let m = s.paren_match(generics).unwrap();
    assert_eq!(
        (m.here, m.there, m.mismatch),
        (
            generics..generics + 1,
            Some(generics + 5..generics + 6),
            false
        )
    );
    assert_eq!(
        s.beginning_of_defun(at(dart, "k.toString", 0), 1),
        Some(at(dart, "  String show", 0))
    );

    // Scala: ScalaDoc block comments, `[T]` type lists, interpolated strings,
    // and Scala 3 colon-indented defuns.
    let scala =
        "/** Doc ( */\nobject App:\n  def wrap[T](x: T): String = s\"v=${x.toString}\"\nend App\n";
    let (text, tree) = parse(Some(Lang::Scala), scala);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Scala));
    assert_eq!(s.context_at(at(scala, "Doc", 0)), Context::Comment);
    assert_eq!(s.context_at(at(scala, "v=", 0)), Context::String);
    assert_eq!(s.context_at(at(scala, "x.toString", 0)), Context::Code);
    let tp = at(scala, "[T]", 0);
    assert_eq!(s.forward_sexp(tp, 1), Ok(tp + "[T]".len()));
    assert_eq!(
        s.beginning_of_defun(at(scala, "x.toString", 0), 1),
        Some(at(scala, "  def wrap", 0))
    );
    assert_eq!(
        s.beginning_of_defun(at(scala, "  def wrap", 0), 1),
        Some(at(scala, "object App", 0))
    );
}

// No built-in tree-sitter structure oracle modes in the pinned Emacs for
// XML, GraphQL, SCSS, Astro, Prisma, LaTeX, or Typst.
#[test]
fn web_data_docs_structure() {
    // XML: comments, CDATA, attribute strings, element lists & defuns.
    let xml = "<!-- c --><root attr=\"(a)\"><item><![CDATA[(raw)]]></item></root>\n";
    let (text, tree) = parse(Some(Lang::Xml), xml);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Xml));
    assert_eq!(s.context_at(at(xml, "(a)", 0)), Context::String);
    assert_eq!(s.context_at(at(xml, "(raw)", 0)), Context::String);
    assert_eq!(
        s.forward_sexp(at(xml, "<item>", 0), 1),
        Ok(at(xml, "</root>", 0))
    );
    assert_eq!(
        s.beginning_of_defun(at(xml, "raw", 0), 1),
        Some(at(xml, "<item>", 0))
    );

    // GraphQL: `#` comments, descriptions, balanced blocks, type defuns.
    let gql = "# note (\ntype User {\n  id: ID!\n}\nquery Q { user { id } }\n";
    let (text, tree) = parse(Some(Lang::Graphql), gql);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Graphql));
    assert_eq!(s.context_at(at(gql, "note", 0)), Context::Comment);
    assert_eq!(
        s.beginning_of_defun(at(gql, "id: ID!", 0), 1),
        Some(at(gql, "type User", 0))
    );
    assert_eq!(
        s.forward_sexp(at(gql, "{\n  id", 0), 1),
        Ok(at(gql, "\nquery", 0))
    );

    // SCSS: `//` js_comment, `/* */` comment, mixin defun, block sexp.
    let scss = "// line (\n@mixin box($w) {\n  width: $w;\n}\n";
    let (text, tree) = parse(Some(Lang::Scss), scss);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Scss));
    assert_eq!(s.context_at(at(scss, "line", 0)), Context::Comment);
    assert_eq!(
        s.beginning_of_defun(at(scss, "width", 0), 1),
        Some(at(scss, "@mixin box", 0))
    );

    // Prisma: `///` developer_comment, model defun, brace matching.
    let prisma = "/// doc (\nmodel User {\n  id Int @id\n}\n";
    let (text, tree) = parse(Some(Lang::Prisma), prisma);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Prisma));
    assert_eq!(s.context_at(at(prisma, "doc", 0)), Context::Comment);
    assert_eq!(
        s.beginning_of_defun(at(prisma, "id Int", 0), 1),
        Some(at(prisma, "model User", 0))
    );

    // LaTeX: `%` comments, environments as lists & defuns.
    let tex = "% comment (\n\\section{Intro}\n\\begin{itemize}\n  \\item One\n\\end{itemize}\n";
    let (text, tree) = parse(Some(Lang::Latex), tex);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Latex));
    assert_eq!(s.context_at(at(tex, "comment", 0)), Context::Comment);
    assert_eq!(
        s.beginning_of_defun(at(tex, "\\item", 0), 1),
        Some(at(tex, "\\begin{itemize}", 0))
    );
    assert_eq!(
        s.forward_sexp(at(tex, "\\begin{itemize}", 0), 1),
        Ok(tex.len() - 1)
    );

    // Typst: `//` comments, raw blocks as strings, `#let` defun, content `[...]`.
    let typ = "// note (\n#let f(x) = {\n  [hello]\n}\n```rs\nfn x( {\n```\n";
    let (text, tree) = parse(Some(Lang::Typst), typ);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Typst));
    assert_eq!(s.context_at(at(typ, "note", 0)), Context::Comment);
    assert_eq!(s.context_at(at(typ, "fn x", 0)), Context::String);
    assert_eq!(
        s.forward_sexp(at(typ, "[hello]", 0), 1),
        Ok(at(typ, "[hello]", 0) + "[hello]".len())
    );
    assert_eq!(
        s.beginning_of_defun(at(typ, "[hello]", 0), 1),
        Some(at(typ, "#let f", 0))
    );
}

// No built-in tree-sitter structure oracle modes in the pinned Emacs for
// Haskell, OCaml, Clojure, Erlang, or Gleam.
#[test]
fn functional_beam_structure() {
    // Haskell: `{- -}` block comments, `--` line comments, function defun, tuple sexp.
    let hs = "{- block ( -}\nf :: Int -> Int\nf x = (x + 1)\n";
    let (text, tree) = parse(Some(Lang::Haskell), hs);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Haskell));
    assert_eq!(s.context_at(at(hs, "block", 0)), Context::Comment);
    assert_eq!(
        s.forward_sexp(at(hs, "(x + 1)", 0), 1),
        Ok(at(hs, "(x + 1)", 0) + "(x + 1)".len())
    );
    assert_eq!(
        s.beginning_of_defun(at(hs, "x + 1", 0), 1),
        Some(at(hs, "f x =", 0))
    );

    // OCaml: `(* *)` comments, `struct ... end` list, `let` defun.
    let ml = "(* note ( *)\nmodule M = struct\n  let f x = (x + 1)\nend\n";
    let (text, tree) = parse(Some(Lang::Ocaml), ml);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Ocaml));
    assert_eq!(s.context_at(at(ml, "note", 0)), Context::Comment);
    assert_eq!(
        s.beginning_of_defun(at(ml, "x + 1", 0), 1),
        Some(at(ml, "  let f", 0))
    );

    // Clojure: `;` comments, char literals `\(` as strings, top-level `list_lit` defun.
    let clj = ";; note (\n(defn f [x]\n  (let [ch \\(]\n    (inc x)))\n";
    let (text, tree) = parse(Some(Lang::Clojure), clj);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Clojure));
    assert_eq!(s.context_at(at(clj, "note", 0)), Context::Comment);
    assert_eq!(
        s.forward_sexp(at(clj, "[ch", 0), 1),
        Ok(at(clj, "[ch", 0) + "[ch \\(]".len())
    );
    assert_eq!(
        s.beginning_of_defun(at(clj, "inc x", 0), 1),
        Some(at(clj, "(defn f", 0))
    );

    // Erlang: `%` comments, `$(` char literal as string, `<<...>>` binary list, `fun_decl` defun.
    let erl = "% note (\nf(X) ->\n    <<X, $(>>.\n";
    let (text, tree) = parse(Some(Lang::Erlang), erl);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Erlang));
    assert_eq!(s.context_at(at(erl, "note", 0)), Context::Comment);
    assert_eq!(
        s.forward_sexp(at(erl, "<<X", 0), 1),
        Ok(at(erl, "<<X", 0) + "<<X, $(>>".len())
    );
    assert_eq!(
        s.beginning_of_defun(at(erl, "<<X", 0), 1),
        Some(at(erl, "f(X)", 0))
    );

    // Gleam: `///` doc comments, `<<...>>` bit_string list, `fn` defun.
    let glm = "/// doc (\npub fn f(x) {\n  <<x:8>>\n}\n";
    let (text, tree) = parse(Some(Lang::Gleam), glm);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Gleam));
    assert_eq!(s.context_at(at(glm, "doc", 0)), Context::Comment);
    assert_eq!(
        s.forward_sexp(at(glm, "<<x:8>>", 0), 1),
        Ok(at(glm, "<<x:8>>", 0) + "<<x:8>>".len())
    );
    assert_eq!(
        s.beginning_of_defun(at(glm, "<<x:8>>", 0), 1),
        Some(at(glm, "pub fn f", 0))
    );
}

// No built-in tree-sitter structure oracle modes in the pinned Emacs for
// Fish, Nushell, Odin, GLSL, WGSL, CUE, or Rego.
#[test]
fn shell_systems_config_structure() {
    // Fish: `#` comments, strings, command substitution as code, `function` defun.
    let fish = "# note (\nfunction f\n    echo \"hi $(pwd)\"\nend\n";
    let (text, tree) = parse(Some(Lang::Fish), fish);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Fish));
    assert_eq!(s.context_at(at(fish, "note", 0)), Context::Comment);
    assert_eq!(s.context_at(at(fish, "hi ", 0)), Context::String);
    assert_eq!(s.context_at(at(fish, "pwd", 0)), Context::Code);
    assert_eq!(
        s.beginning_of_defun(at(fish, "echo", 0), 1),
        Some(at(fish, "function f", 0))
    );

    // Nushell: `#` comments, interpolated strings, `def` defun.
    let nu = "# note (\ndef f [x] {\n    $\"hi ($x)\"\n}\n";
    let (text, tree) = parse(Some(Lang::Nu), nu);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Nu));
    assert_eq!(s.context_at(at(nu, "note", 0)), Context::Comment);
    assert_eq!(s.context_at(at(nu, "hi ", 0)), Context::String);
    assert_eq!(s.context_at(at(nu, "$x", 0)), Context::Code);
    assert_eq!(
        s.beginning_of_defun(at(nu, "$x", 0), 1),
        Some(at(nu, "def f", 0))
    );

    // Odin: `/* */` comments, `proc` defun, brace list.
    let odin = "/* note ( */\npackage main\nf :: proc() {\n\tx := 1\n}\n";
    let (text, tree) = parse(Some(Lang::Odin), odin);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Odin));
    assert_eq!(s.context_at(at(odin, "note", 0)), Context::Comment);
    assert_eq!(
        s.beginning_of_defun(at(odin, "x := 1", 0), 1),
        Some(at(odin, "f :: proc", 0))
    );

    // GLSL: `//` comments, `function_definition` defun, parens list.
    let glsl = "// note (\nvoid main() {\n    vec4 p = vec4(1.0);\n}\n";
    let (text, tree) = parse(Some(Lang::Glsl), glsl);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Glsl));
    assert_eq!(s.context_at(at(glsl, "note", 0)), Context::Comment);
    assert_eq!(
        s.beginning_of_defun(at(glsl, "vec4 p", 0), 1),
        Some(at(glsl, "void main", 0))
    );

    // WGSL: `/* */` comments, `fn` defun, `vec4<f32>` template list.
    let wgsl = "/* note ( */\nfn main() {\n    let x = vec4<f32>(1.0);\n}\n";
    let (text, tree) = parse(Some(Lang::Wgsl), wgsl);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Wgsl));
    assert_eq!(s.context_at(at(wgsl, "note", 0)), Context::Comment);
    assert_eq!(
        s.beginning_of_defun(at(wgsl, "let x", 0), 1),
        Some(at(wgsl, "fn main", 0))
    );

    // CUE: `//` comments, `\(x)` interpolation as code, `#Def` defun.
    let cue = "// note (\n#App: {\n\tmsg: \"hi \\(name)\"\n}\n";
    let (text, tree) = parse(Some(Lang::Cue), cue);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Cue));
    assert_eq!(s.context_at(at(cue, "note", 0)), Context::Comment);
    assert_eq!(s.context_at(at(cue, "hi ", 0)), Context::String);
    assert_eq!(s.context_at(at(cue, "name", 0)), Context::Code);
    assert_eq!(
        s.beginning_of_defun(at(cue, "msg:", 0), 1),
        Some(at(cue, "#App:", 0))
    );

    // Rego: `#` comments, interpolated strings, `rule` defun.
    let rego = "# note (\npackage authz\nallow if {\n\tmsg := $\"hi {user}\"\n}\n";
    let (text, tree) = parse(Some(Lang::Rego), rego);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Rego));
    assert_eq!(s.context_at(at(rego, "note", 0)), Context::Comment);
    assert_eq!(s.context_at(at(rego, "hi ", 0)), Context::String);
    assert_eq!(s.context_at(at(rego, "user", 0)), Context::Code);
    assert_eq!(
        s.beginning_of_defun(at(rego, "msg :=", 0), 1),
        Some(at(rego, "allow if", 0))
    );
}
