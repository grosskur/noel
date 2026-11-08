//! The structure primitives against the oracle Emacs.
//!
//! `tests/structure/record.el` ran each sexp, list, defun and paren command
//! from every position of each sample in the Emacs mode the author uses
//! for its language, and recorded the results in `SAMPLE.expected`. These
//! tests run the same commands on the noel primitives and compare,
//! except where noel differs on purpose: `SKIP`, `DEVIATIONS` and the
//! rules in `check` say where, and why.

use std::collections::HashMap;
use std::fmt::Write as _;

use noel_syntax::{Context, Lang, Structure};
use noel_text::Text;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/structure/");

struct Recording {
    results: HashMap<String, Vec<String>>,
    errors: HashMap<String, String>,
}

fn read_recording(file: &str) -> Recording {
    let path = format!("{DIR}{file}.expected");
    let data = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut results = HashMap::new();
    let mut errors = HashMap::new();
    for line in data.lines() {
        if line.starts_with(";;") {
            continue;
        }
        let (key, value) = line.split_once('\t').expect("a tab");
        if key.starts_with('e') && key[1..].chars().all(|c| c.is_ascii_digit()) {
            errors.insert(key.to_string(), value.to_string());
        } else {
            results.insert(
                key.to_string(),
                value.split(' ').map(str::to_string).collect(),
            );
        }
    }
    Recording { results, errors }
}

const DEFUN_CMDS: &[&str] = &["bod1", "bod2", "bod-1", "eod1", "eod2", "eod-1", "md"];

/// Commands not compared for a sample, and why.
const SKIP: &[(&str, &[&str], &str)] = &[
    (
        "typescript.ts",
        DEFUN_CMDS,
        "typescript-mode's defun commands only know `function` \
         declarations, and fail on this sample; noel's defuns follow \
         typescript-ts-mode: classes, methods, interfaces, top-level \
         declarations",
    ),
    (
        "javascript.js",
        DEFUN_CMDS,
        "js-mode's defun commands only know `function` declarations; \
         noel's follow js-ts-mode and include classes and methods",
    ),
    (
        "bash.sh",
        DEFUN_CMDS,
        "sh-mode has no defuns but lines starting with `(`; noel's are \
         shell functions",
    ),
    (
        "toml.toml",
        &["eod1", "eod2", "eod-1", "md"],
        "conf-toml-mode's defun is a `[` in column 0 and ends with the \
         matching `]`, so C-M-e goes to the end of a table's header; \
         noel's defuns are whole tables",
    ),
    (
        "json.json",
        &["md"],
        "JSON has no defuns, so noel marks nothing; js-json-mode marks \
         the object starting in column 0",
    ),
    (
        "yaml.yaml",
        &["eod1", "eod2", "eod-1", "md"],
        "YAML has no defuns; without one, Emacs's end-of-defun and \
         mark-defun use the sexps after the buffer's start",
    ),
    (
        "text-unbalanced.txt",
        &["md"],
        "with no defun (a bracket in column 0), Emacs's mark-defun marks \
         the first sexp; noel marks nothing",
    ),
    (
        "go-unbalanced.go",
        &["eod1", "eod2", "eod-1", "md"],
        "go-mode's end-of-defun counts braces and fails with \"End of \
         buffer\" when they don't balance; noel ends a defun where the \
         tree does",
    ),
];

const BRACKET_IN_STRING: &str = "a bracket in a string or comment with no \
    partner there: Emacs scans out of the string and matches it with a \
    bracket elsewhere; noel matches brackets within one string or comment";

const RUST_KEYWORD: &str = "rust-mode's regexp finds a defun's line only \
    once point is past its keyword (`fn`, `pub fn`); noel counts it from \
    the defun's first character, as go-mode and python-mode do";

const NESTED_MARK: &str = "on nested defuns (methods in an impl or class), \
    rust-mode's and python-mode's mark-defun mark the outer defun or the \
    wrong one; noel marks the innermost defun around point, or on a blank \
    or comment line the next one, with its comment lines";

const DEVIATIONS: &[Deviation] = &[
    dev("go.go", &["paren"], 193, 193, BRACKET_IN_STRING),
    dev("go.go", &["paren"], 216, 216, BRACKET_IN_STRING),
    dev("go.go", &["paren", "blink"], 245, 245, BRACKET_IN_STRING),
    dev("rust.rs", &["paren"], 231, 231, BRACKET_IN_STRING),
    dev("rust.rs", &["paren", "blink"], 284, 284, BRACKET_IN_STRING),
    dev("rust.rs", &["paren", "blink"], 364, 364, BRACKET_IN_STRING),
    dev("python.py", &["paren"], 62, 62, BRACKET_IN_STRING),
    dev(
        "python.py",
        &["paren", "blink"],
        189,
        189,
        BRACKET_IN_STRING,
    ),
    dev("c.c", &["paren", "blink"], 196, 196, BRACKET_IN_STRING),
    dev(
        "go.go",
        &["md"],
        16,
        67,
        "go-mode's beginning-of-defun, finding no func before point, stops \
         at the end of the code line before, and mark-defun starts there",
    ),
    dev("rust.rs", &["bod1", "bod2"], 47, 51, RUST_KEYWORD),
    dev("rust.rs", &["bod1", "bod2"], 89, 91, RUST_KEYWORD),
    dev("rust.rs", &["bod1", "bod2"], 125, 125, RUST_KEYWORD),
    dev("rust.rs", &["bod1", "bod2"], 188, 192, RUST_KEYWORD),
    dev("rust.rs", &["bod1", "bod2"], 295, 295, RUST_KEYWORD),
    dev("rust.rs", &["md"], 87, 192, NESTED_MARK),
    dev("rust.rs", &["md"], 291, 292, NESTED_MARK),
    dev("python.py", &["md"], 103, 104, NESTED_MARK),
    dev("python.py", &["md"], 118, 139, NESTED_MARK),
    dev(
        "python.py",
        &["bod1", "bod2"],
        212,
        233,
        "python-mode's beginning-of-defun skips defuns nested deeper than \
         point's (the method, from the next top-level def); noel goes to \
         the previous defun, nested or not, as rust-mode does",
    ),
    dev(
        "c.c",
        &["eod1", "eod-1"],
        93,
        94,
        "CC Mode's end-of-defun takes point right after a defun's end, or \
         at the start of the next line, as after the defun",
    ),
    dev(
        "c.c",
        &["eod1", "eod-1"],
        122,
        123,
        "CC Mode's end-of-defun takes point right after a defun's end as \
         after the defun",
    ),
    dev(
        "c.c",
        &["eod-1"],
        211,
        211,
        "CC Mode's end-of-defun takes point right after a defun's end as \
         after the defun",
    ),
    dev(
        "c.c",
        &["md"],
        1,
        19,
        "c-mark-function marks an #include line as a declaration",
    ),
    dev(
        "c.c",
        &["md"],
        109,
        120,
        "c-mark-function fails inside a struct's braces with \"Cannot find \
         any declaration\"",
    ),
    dev(
        "c.c",
        &["md"],
        211,
        211,
        "c-mark-function fails after the last defun with \"Cannot find any \
         declaration\"; noel marks the last defun, as mark-defun does",
    ),
    dev(
        "text.txt",
        &["md"],
        1,
        6,
        "before the first defun (a bracket in column 0), Emacs's mark-defun \
         marks the first sexp; noel marks the next defun",
    ),
    dev(
        "yaml.yaml",
        &["fs1", "fs2"],
        1,
        1,
        "yaml-mode doesn't skip comments (its parse-sexp-ignore-comments is \
         nil) and scans their text as code; noel skips comments everywhere",
    ),
    dev(
        "yaml.yaml",
        &["fs-1", "fs-2", "dl-1"],
        13,
        34,
        "yaml-mode doesn't skip comments (its parse-sexp-ignore-comments is \
         nil) and scans their text as code; noel skips comments everywhere",
    ),
];

/// A place where noel differs from the recording on purpose: the sample,
/// the command, the Emacs positions it starts from (inclusive), and why.
struct Deviation {
    file: &'static str,
    cmds: &'static [&'static str],
    from: usize,
    to: usize,
    #[allow(dead_code)]
    why: &'static str,
}

const fn dev(
    file: &'static str,
    cmds: &'static [&'static str],
    from: usize,
    to: usize,
    why: &'static str,
) -> Deviation {
    Deviation {
        file,
        cmds,
        from,
        to,
        why,
    }
}

/// Run `cmd` at byte position `pos` and format the result as record.el
/// does. The flag says the defun primitive found no defun, and the result
/// is the buffer's edge, where the caller goes then.
fn run(s: &Structure, cmd: &str, pos: usize) -> (String, bool) {
    let at = |p: usize| (s.text.char_index(p) + 1).to_string();
    let len = s.text.len();
    let motion = |r: Result<usize, noel_syntax::ScanError>| match r {
        Ok(p) => (at(p), false),
        Err(e) => (e.message, false),
    };
    let defun = |r: Option<usize>, edge: usize| match r {
        Some(p) => (at(p), false),
        None => (at(edge), true),
    };
    match cmd {
        "fs1" => motion(s.forward_sexp(pos, 1)),
        "fs-1" => motion(s.forward_sexp(pos, -1)),
        "fs2" => motion(s.forward_sexp(pos, 2)),
        "fs-2" => motion(s.forward_sexp(pos, -2)),
        "fl1" => motion(s.forward_list(pos, 1)),
        "fl-1" => motion(s.forward_list(pos, -1)),
        "ul-1" => motion(s.up_list(pos, -1)),
        "ul-2" => motion(s.up_list(pos, -2)),
        "ul1" => motion(s.up_list(pos, 1)),
        "dl1" => motion(s.down_list(pos, 1)),
        "dl-1" => motion(s.down_list(pos, -1)),
        "bod1" => defun(s.beginning_of_defun(pos, 1), 0),
        "bod2" => defun(s.beginning_of_defun(pos, 2), 0),
        "bod-1" => defun(s.beginning_of_defun(pos, -1), len),
        "eod1" => defun(s.end_of_defun(pos, 1), len),
        "eod2" => defun(s.end_of_defun(pos, 2), len),
        "eod-1" => defun(s.end_of_defun(pos, -1), 0),
        "md" => match s.defun_range(pos) {
            Some(r) => (format!("{},{}", at(r.start), at(r.end)), false),
            None => ("-".to_string(), false),
        },
        "paren" => match s.paren_match(pos) {
            None => ("-".to_string(), false),
            Some(m) => {
                let (tb, te) = match m.there {
                    Some(r) => (at(r.start), at(r.end)),
                    None => ("_".to_string(), "_".to_string()),
                };
                let mismatch = if m.mismatch { "1" } else { "_" };
                let here = format!("{},{}", at(m.here.start), at(m.here.end));
                (format!("{here},{tb},{te},{mismatch}"), false)
            }
        },
        "blink" => match s.matching_open(pos) {
            None => ("-".to_string(), false),
            Some(m) => {
                let open = m.there.map_or("_".to_string(), |r| at(r.start));
                let mismatch = if m.mismatch { ",1" } else { "" };
                (format!("{open}{mismatch}"), false)
            }
        },
        _ => panic!("unknown command {cmd}"),
    }
}

/// Commands whose results inside strings and comments aren't compared:
/// Emacs scans the text there as code, noel scans it as text bounded by
/// the string's or comment's delimiters.
const CODE_ONLY: &[&str] = &["fs1", "fs-1", "fs2", "fs-2", "fl1", "fl-1"];

/// The same, for the languages that follow a tree-sitter mode, whose
/// `down-list` works in strings and comments, and scans their text as
/// code when they have no bracket.
const TREESIT_CODE_ONLY: &[&str] = &["dl1", "dl-1"];

/// Whether `pos` is in the delimiter of a string or comment: inside the
/// node but not inside its text (`r|"x"`, `/|/`). Emacs's modes and the
/// tree disagree about where those start, so nothing is compared there.
fn in_delimiter(s: &Structure, tree: Option<&tree_sitter::Tree>, pos: usize) -> bool {
    let Some(tree) = tree else {
        return false;
    };
    if s.context_at(pos) != Context::Code {
        return false;
    }
    let mut n = tree.root_node().descendant_for_byte_range(pos, pos);
    while let Some(node) = n {
        let k = node.kind();
        let atom = k.contains("comment") || k.contains("string") || k.ends_with("char_literal");
        if atom && node.start_byte() < pos && pos < node.end_byte() {
            return true;
        }
        n = node.parent();
    }
    false
}

fn check(file: &str, lang: Option<Lang>) {
    let source = std::fs::read_to_string(format!("{DIR}{file}")).unwrap();
    let text = Text::from_str(&source);
    let tree = lang.map(|l| {
        let mut p = tree_sitter::Parser::new();
        p.set_language(&l.grammar()).unwrap();
        p.parse(&source, None).unwrap()
    });
    let s = Structure::new(&text, tree.as_ref(), lang);
    let treesit = noel_syntax::things(lang).is_some();
    let rec = read_recording(file);
    let positions: Vec<usize> = source
        .char_indices()
        .map(|(i, _)| i)
        .chain([source.len()])
        .collect();
    let mut report = String::new();
    let mut keys: Vec<&String> = rec.results.keys().collect();
    keys.sort();
    for cmd in keys {
        let cmd = cmd.as_str();
        if SKIP
            .iter()
            .any(|(f, cmds, _)| *f == file && cmds.contains(&cmd))
        {
            continue;
        }
        let expected = &rec.results[cmd];
        assert_eq!(expected.len(), positions.len(), "{file} {cmd}");
        for (i, &pos) in positions.iter().enumerate() {
            let emacs_pos = i + 1;
            let code_only =
                CODE_ONLY.contains(&cmd) || (treesit && TREESIT_CODE_ONLY.contains(&cmd));
            if code_only && s.context_at(pos) != Context::Code {
                continue;
            }
            if in_delimiter(&s, tree.as_ref(), pos) {
                continue;
            }
            if DEVIATIONS.iter().any(|d| {
                d.file == file && d.cmds.contains(&cmd) && (d.from..=d.to).contains(&emacs_pos)
            }) {
                continue;
            }
            let mut want = expected[i].clone();
            if let Some(e) = rec.errors.get(&want) {
                want = e.clone();
            }
            // Tree-sitter modes' show-paren data has no mismatch flag:
            // they find no mismatch.
            if cmd == "paren" && want.split(',').count() == 4 {
                want.push_str(",_");
            }
            let (got, failed) = run(&s, cmd, pos);
            // Where there's no defun to go to, rust-mode, CC Mode and
            // text-mode go to the buffer's edge, as noel's callers do;
            // python-mode leaves point, and go-mode leaves it on the line
            // it searched from.
            if failed && matches!(lang, Some(Lang::Go | Lang::Python)) {
                continue;
            }
            if got != want {
                let bol = text.bol(pos);
                let eol = text.eol(pos);
                let context = format!(
                    "{}|{}",
                    text.slice_string(bol..pos),
                    text.slice_string(pos..eol)
                );
                writeln!(
                    report,
                    "{file} {cmd} at {emacs_pos} {context:?}: emacs {want:?}, noel {got:?}",
                )
                .unwrap();
            }
        }
    }
    assert!(report.is_empty(), "differences from Emacs:\n{report}");
}

#[test]
fn go() {
    check("go.go", Some(Lang::Go));
}

#[test]
fn go_unbalanced() {
    check("go-unbalanced.go", Some(Lang::Go));
}

#[test]
fn rust() {
    check("rust.rs", Some(Lang::Rust));
}

#[test]
fn typescript() {
    check("typescript.ts", Some(Lang::TypeScript));
}

#[test]
fn javascript() {
    check("javascript.js", Some(Lang::JavaScript));
}

#[test]
fn python() {
    check("python.py", Some(Lang::Python));
}

#[test]
fn c() {
    check("c.c", Some(Lang::C));
}

#[test]
fn json() {
    check("json.json", Some(Lang::Json));
}

#[test]
fn yaml() {
    check("yaml.yaml", Some(Lang::Yaml));
}

#[test]
fn toml() {
    check("toml.toml", Some(Lang::Toml));
}

#[test]
fn bash() {
    check("bash.sh", Some(Lang::Bash));
}

#[test]
fn text() {
    check("text.txt", None);
}

#[test]
fn text_unbalanced() {
    check("text-unbalanced.txt", None);
}

/// A heredoc's body is in a string from its first character, as Emacs's
/// string fence is the newline before it, even when that character is a
/// quote, and after a `<<-` heredoc's tabs.
#[test]
fn a_heredoc_body_is_a_string_from_its_first_character() {
    for (source, first) in [
        ("cat <<EOF\nplain\nEOF\n", "plain"),
        ("cat <<EOF\n{\"a\": 1}\nEOF\n", "{\"a\""),
        ("cat <<-EOF\n\t\"x\"\n\tEOF\n", "\"x\""),
        ("cat <<EOF\n\"q\"\nEOF\n", "\"q\""),
    ] {
        let text = Text::from_str(source);
        let mut p = tree_sitter::Parser::new();
        p.set_language(&Lang::Bash.grammar()).unwrap();
        let tree = p.parse(source, None).unwrap();
        let s = Structure::new(&text, Some(&tree), Some(Lang::Bash));
        let pos = source.find(first).unwrap();
        assert_eq!(s.context_at(pos), Context::String, "{source:?}");
        assert_eq!(s.context_at(pos + 1), Context::String, "{source:?}");
        // The `<<EOF` line is code.
        assert_eq!(s.context_at(2), Context::Code, "{source:?}");
    }
}

/// `literal_segments`, one walk of the tree, says what `context_at` does
/// at every position of the samples.
#[test]
fn literal_segments_agree_with_context_at() {
    let samples = [
        ("bash.sh", Lang::Bash),
        ("c.c", Lang::C),
        ("go.go", Lang::Go),
        ("go-unbalanced.go", Lang::Go),
        ("javascript.js", Lang::JavaScript),
        ("json.json", Lang::Json),
        ("python.py", Lang::Python),
        ("rust.rs", Lang::Rust),
        ("toml.toml", Lang::Toml),
        ("typescript.ts", Lang::TypeScript),
        ("yaml.yaml", Lang::Yaml),
    ];
    let heredocs =
        "f() {\n  cat <<EOF\n\"q\" $x ${y} $(z)\nEOF\n  cat <<-EOF\n\tx\n\tEOF\n}\n# done\n";
    let mut sources: Vec<(String, Lang)> = samples
        .iter()
        .map(|&(f, l)| (std::fs::read_to_string(format!("{DIR}{f}")).unwrap(), l))
        .collect();
    sources.push((heredocs.to_string(), Lang::Bash));
    // And the imenu samples, in more languages.
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
    let list = std::fs::read_to_string(format!("{root}tests/imenu/samples.txt")).unwrap();
    for line in list
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
    {
        let path = std::path::Path::new(root).join(line.split_whitespace().next().unwrap());
        let source = std::fs::read_to_string(&path).unwrap();
        let first = source.lines().next().unwrap_or("");
        if let noel_syntax::Detected::Lang(l) = noel_syntax::detect(&path, first) {
            sources.push((source, l));
        }
    }
    for (source, lang) in sources {
        let text = Text::from_str(&source);
        let mut p = tree_sitter::Parser::new();
        p.set_language(&lang.grammar()).unwrap();
        let tree = p.parse(&source, None).unwrap();
        let s = Structure::new(&text, Some(&tree), Some(lang));
        let segments = s.literal_segments();
        for w in segments.windows(2) {
            assert!(w[0].0.end <= w[1].0.start, "{lang:?}: {w:?}");
        }
        for pos in (0..=source.len()).filter(|&p| source.is_char_boundary(p)) {
            let found = segments
                .iter()
                .find(|(r, _)| r.contains(&pos))
                .map_or(Context::Code, |&(_, c)| c);
            assert_eq!(
                found,
                s.context_at(pos),
                "{lang:?} at {pos}: {:?}",
                &source[pos.saturating_sub(10)..pos]
            );
        }
    }
}
