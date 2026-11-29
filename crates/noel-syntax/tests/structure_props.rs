//! Property tests for the structure primitives: on balanced text, moving
//! forward over a sexp and back over one returns to its start, and the
//! other way round.

use noel_syntax::{Context, Lang, Structure};
use noel_text::Text;
use proptest::prelude::*;

/// Balanced text-mode text: words, punctuation, blanks and brackets.
fn text_mode() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        "[a-z]{1,3}('[a-z])?",
        "[ \n]{1,2}",
        "[,.;:!?\"]",
        Just("-".to_string()),
    ];
    let item = leaf.prop_recursive(4, 40, 6, |inner| {
        (
            prop::collection::vec(inner, 0..6),
            prop::sample::select(vec![("(", ")"), ("[", "]"), ("{", "}")]),
        )
            .prop_map(|(items, (o, c))| format!("{o}{}{c}", items.concat()))
    });
    prop::collection::vec(item, 1..5).prop_map(|v| v.concat())
}

/// JSON values, with brackets and quotes in strings.
fn json() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        "-?[0-9]{1,3}",
        Just("true".to_string()),
        Just("null".to_string()),
        "\"([a-z ()\\[\\]{}]|\\\\\")*\"",
    ];
    leaf.prop_recursive(4, 40, 5, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(|v| format!("[{}]", v.join(", "))),
            prop::collection::vec(("[a-z]{1,3}", inner), 0..4).prop_map(|v| {
                let members: Vec<String> = v
                    .into_iter()
                    .map(|(k, x)| format!("\"{k}\": {x}"))
                    .collect();
                format!("{{\n  {}\n}}", members.join(",\n  "))
            }),
        ]
    })
}

/// Go expressions: calls, indexing, composite literals, strings.
fn go() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        "[a-z]{1,3}",
        "[0-9]{1,2}",
        "\"([a-z ()\\[\\]{}])*\"",
        "'[(){}]'",
    ];
    let expr = leaf.prop_recursive(4, 30, 4, |inner| {
        prop_oneof![
            ("[a-z]{1,2}", prop::collection::vec(inner.clone(), 0..4))
                .prop_map(|(f, args)| format!("{f}({})", args.join(", "))),
            ("[a-z]{1,2}", inner.clone()).prop_map(|(a, i)| format!("{a}[{i}]")),
            prop::collection::vec(inner.clone(), 0..3)
                .prop_map(|v| format!("[]int{{{}}}", v.join(", "))),
            (inner.clone(), inner).prop_map(|(a, b)| format!("({a} + {b}) // c(\n")),
        ]
    });
    prop::collection::vec(expr, 1..4).prop_map(|es| {
        let body: Vec<String> = es.into_iter().map(|e| format!("\t_ = {e}\n")).collect();
        format!("package p\n\nfunc f() {{\n{}}}\n", body.concat())
    })
}

/// Check the round trips from every position in code.
fn round_trips(src: &str, lang: Option<Lang>) -> Result<(), TestCaseError> {
    let text = Text::from_str(src);
    let tree = lang.map(|l| {
        let mut p = tree_sitter::Parser::new();
        p.set_language(&l.grammar()).unwrap();
        p.parse(src, None).unwrap()
    });
    if tree.as_ref().is_some_and(|t| t.root_node().has_error()) {
        return Ok(());
    }
    let s = Structure::new(&text, tree.as_ref(), lang);
    let positions = src.char_indices().map(|(i, _)| i).chain([src.len()]);
    for p in positions {
        if s.context_at(p) != Context::Code {
            continue;
        }
        // Forward to the end of a sexp, back to its start (before `p` if
        // `p` was inside a symbol), and forward to the same end; unless
        // there was no sexp before the end of the text.
        if let Ok(q) = s.forward_sexp(p, 1) {
            let r = s.forward_sexp(q, -1).ok();
            if r.and_then(|r| s.forward_sexp(r, 1).ok()) == Some(q) {
                prop_assert!(r.unwrap() < q, "{src:?}: back from {q} to {r:?}");
            } else {
                prop_assert_eq!(q, src.len(), "{:?}: forward from {}", src, p);
            }
        }
        // At the end of a Go statement's line, which the statement list
        // holds though no child of it does, treesit doesn't look inside
        // the statement for a list to step back over, and the step goes
        // by characters: from after `a[a()]` to the `[`, where no list
        // starts, so the way forward from there is another
        // (tests/oracle/cases/motion-sexp-go-line-end.case).
        let line_end = lang == Some(Lang::Go) && src[p..].starts_with('\n');
        if !line_end && let Ok(r) = s.forward_sexp(p, -1) {
            let q = s.forward_sexp(r, 1).ok();
            if q.and_then(|q| s.forward_sexp(q, -1).ok()) == Some(r) {
                prop_assert!(r < q.unwrap(), "{src:?}: forward from {r} to {q:?}");
            } else {
                prop_assert_eq!(r, 0, "{:?}: back from {}", src, p);
            }
        }
        // A list forward and back, too.
        if let Ok(q) = s.forward_list(p, 1)
            && let Ok(r) = s.forward_list(q, -1)
            && r >= p
            && q != src.len()
        {
            prop_assert_eq!(s.forward_list(r, 1), Ok(q), "{:?} list from {}", src, r);
        }
    }
    Ok(())
}

/// Run every primitive from every position: on any text, however broken
/// its tree, none may panic.
fn no_panics(src: &str, lang: Option<Lang>) {
    let text = Text::from_str(src);
    let tree = lang.map(|l| {
        let mut p = tree_sitter::Parser::new();
        p.set_language(&l.grammar()).unwrap();
        p.parse(src, None).unwrap()
    });
    let s = Structure::new(&text, tree.as_ref(), lang);
    let positions = src.char_indices().map(|(i, _)| i).chain([src.len()]);
    for p in positions {
        for n in [-2, -1, 1, 2] {
            let _ = s.forward_sexp(p, n);
            let _ = s.forward_list(p, n);
            let _ = s.up_list(p, n);
            let _ = s.down_list(p, n);
            let _ = s.beginning_of_defun(p, n);
            let _ = s.end_of_defun(p, n);
        }
        let _ = s.defun_range(p);
        let _ = s.paren_match(p);
        let _ = s.matching_open(p);
        let _ = s.context_at(p);
        let _ = s.node_path(p);
        if p < src.len() {
            let _ = s.blink_context(p);
        }
    }
}

/// Code-like text with unbalanced brackets, open strings and comments.
fn broken() -> impl Strategy<Value = String> {
    "([a-z]{1,3}|[ \n\t]|[(){}\\[\\]<>]|[\"'`]|//|/\\*|\\*/|#|\\$\\{|\\\\|é|,|;|=){0,40}"
}

proptest! {
    #[test]
    fn broken_text_never_panics(
        src in broken(),
        lang in prop::sample::select(vec![
            None,
            Some(Lang::Go),
            Some(Lang::Rust),
            Some(Lang::TypeScript),
            Some(Lang::Python),
            Some(Lang::C),
            Some(Lang::Bash),
            Some(Lang::Yaml),
            Some(Lang::Json),
        ]),
    ) {
        no_panics(&src, lang);
    }

    #[test]
    fn text_mode_round_trips(src in text_mode()) {
        round_trips(&src, None)?;
    }

    #[test]
    fn json_round_trips(src in json()) {
        round_trips(&src, Some(Lang::Json))?;
    }

    #[test]
    fn go_round_trips(src in go()) {
        round_trips(&src, Some(Lang::Go))?;
    }
}
