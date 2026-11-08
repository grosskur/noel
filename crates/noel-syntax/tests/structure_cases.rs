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
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Python));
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
    // typescript-mode has a template string as one string, so C-M-u from
    // `${a(|b)}` goes to `(`, then `{`, then the backquote, as here; but
    // down-list there says it doesn't work in strings, where noel, which
    // knows `${}` holds code, moves.
    let src = "const s = `x ${a(b, [c])} y`;\n";
    let (text, tree) = parse(Some(Lang::TypeScript), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::TypeScript));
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
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::Python));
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
    // The function body is still one list.
    let brace = at(src, "{", 0);
    assert_eq!(s.forward_sexp(brace, 1), Ok(src.len() - 1));
    assert_eq!(s.up_list(a, -1), Ok(brace));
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
fn typescript_defuns() {
    // typescript-mode only knows `function` declarations as defuns (and
    // its defun commands fail in batch Emacs); typescript-ts-mode has
    // classes, methods, functions and `const`s. Its mark-defun marks
    // these same regions; its beginning- and end-of-defun move by its own
    // rules, where noel uses Emacs's end-of-defun.
    let src = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/structure/typescript.ts"
    ))
    .unwrap();
    let (text, tree) = parse(Some(Lang::TypeScript), &src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::TypeScript));
    let line = |n: usize| text.line_start(n - 1);
    // Inside greet: its line; again, the constructor's; then the class.
    let greet = at(&src, "return `", 0);
    assert_eq!(s.beginning_of_defun(greet, 1), Some(line(9)));
    assert_eq!(s.beginning_of_defun(greet, 2), Some(line(5)));
    assert_eq!(s.beginning_of_defun(greet, 3), Some(line(2)));
    assert_eq!(s.beginning_of_defun(greet, 4), None);
    // The interface isn't a defun.
    assert_eq!(s.beginning_of_defun(line(9), -1), Some(line(18)));
    assert_eq!(s.end_of_defun(greet, 1), Some(line(12)));
    assert_eq!(s.end_of_defun(line(18), 1), Some(line(22)));
    // mark-defun, as typescript-ts-mode marks: the class with its
    // comment; between methods, the next one with the blank line; on the
    // interface, the next defun.
    assert_eq!(s.defun_range(5), Some(0..line(13)));
    assert_eq!(s.defun_range(line(8)), Some(line(8)..line(12)));
    assert_eq!(s.defun_range(line(12)), Some(0..line(13)));
    assert_eq!(s.defun_range(line(15)), Some(line(17)..line(22)));
    // A `const` inside a function isn't a defun (typescript-ts-mode marks
    // it alone), or C-M-a would stop at each one.
    assert_eq!(s.defun_range(line(19) + 4), Some(line(17)..line(22)));
}

#[test]
fn javascript_top_level_consts_are_defuns() {
    let src = "const f = (x) => {\n  const y = x;\n  return y;\n};\n\nclass A {\n  m() {}\n}\n";
    let (text, tree) = parse(Some(Lang::JavaScript), src);
    let s = Structure::new(&text, tree.as_ref(), Some(Lang::JavaScript));
    let y = at(src, "return", 0);
    assert_eq!(s.beginning_of_defun(y, 1), Some(0));
    assert_eq!(s.end_of_defun(y, 1), Some(at(src, "\n\n", 0) + 1));
    assert_eq!(s.beginning_of_defun(0, -1), Some(at(src, "class", 0)));
    assert_eq!(s.beginning_of_defun(0, -2), Some(at(src, "  m()", 0)));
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
        assert_eq!(s.defun_range(0), None);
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
