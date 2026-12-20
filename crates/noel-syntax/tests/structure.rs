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
use std::time::Duration;

use noel_syntax::{Context, Lang, Structure, SyntaxState};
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

/// Commands not compared for a sample, and why.
const SKIP: &[(&str, &[&str], &str)] = &[(
    "text-unbalanced.txt",
    &["md"],
    "with no defun (a bracket in column 0), Emacs's mark-defun marks \
         the first sexp; noel marks nothing",
)];

const BRACKET_IN_STRING: &str = "a bracket in a string or comment with no \
    partner there: Emacs scans out of the string and matches it with a \
    bracket elsewhere; noel matches brackets within one string or comment";

const YAML_COMMENTS: &str = "yaml-ts-mode doesn't skip comments (its \
    parse-sexp-ignore-comments is nil) and scans their text as code; noel \
    skips comments everywhere";

/// toml.toml's first line is a comment with an unclosed `[`.
const TOML_COMMENTS: &str = "toml-ts-mode scans a comment's text as code, \
    as yaml-ts-mode does, so the `[` in the first line's comment is an \
    unclosed bracket around the rest; noel skips comments everywhere";

const BASH_OPENER: &str = "between the `$` and the bracket of `$(` or \
    `${`, bash-ts-mode moves as if before the expansion; noel as if \
    inside it, as in a token";

/// go.go's line 14 holds `]` in a raw string.
const GO_RAW_STRING: &str = "go-ts-mode's syntax table gives a raw string's \
    backquotes no string syntax, so the character scan its commands fall \
    back to takes the `]` in one for code; noel knows it's in a string";

/// java.java's lines 22 and 23 hold a text block.
const JAVA_TEXT_BLOCK: &str = "java-ts-mode's syntax table knows no text \
    blocks: its character scan takes the opening `\"\"\"` for an empty \
    string and a quote, so a text block's text is a string to it and the \
    closing `\"\"\"` ends that and holds another empty string; noel knows \
    the text block is one string";

/// cmake.cmake's line 5 holds a bracket argument, `[[c d]]`.
const CMAKE_BRACKET_ARGUMENT: &str = "cmake-ts-mode's syntax table knows \
    no bracket arguments: its character scan takes `[[c d]]` for two \
    lists, one in the other; noel knows the bracket argument is one string";

/// lua.lua's line 3 holds a long string, `[[long string]]`.
const LUA_LONG_STRING: &str = "lua-ts-mode's syntax table knows no long \
    brackets: its character scan takes `[[long string]]` for two lists, one \
    in the other; noel knows the long string is one string";

/// lua.lua's lines 4 and 5 hold a comment in long brackets.
const LUA_LONG_COMMENT: &str = "lua-ts-mode's syntax table ends a `--[[` \
    comment with its line, and its character scan takes the comment's \
    second line for code; noel knows the comment goes on to its `]]`";

const DEVIATIONS: &[Deviation] = &[
    dev(
        "python.py",
        &["md"],
        140,
        144,
        "in the indentation of a method's line, python-ts-mode's mark-defun \
         marks the method with the comment above; noel marks the class \
         around it",
    ),
    dev(
        "c.c",
        &["fl-1", "dl-1"],
        19,
        20,
        "after an #include's file name, c-ts-mode moves back as if the \
         include line, not the name's string, were the list; noel moves \
         over the string",
    ),
    dev(
        "bash.sh",
        &["fs1", "fs-1", "fs2", "fs-2", "fl1", "fl-1", "dl-1"],
        50,
        50,
        BASH_OPENER,
    ),
    dev(
        "bash.sh",
        &["fs1", "fs-1", "fs2", "fs-2", "fl1", "fl-1", "dl-1"],
        58,
        58,
        BASH_OPENER,
    ),
    dev("toml.toml", &["ul-1", "ul-2"], 1, 74, TOML_COMMENTS),
    dev(
        "toml.toml",
        &["fs1", "fs2", "fs-1", "fs-2", "fl1", "fl-1", "dl1"],
        1,
        21,
        TOML_COMMENTS,
    ),
    dev(
        "toml.toml",
        &["bod1", "bod2", "md"],
        73,
        73,
        "at the end of the buffer's last inline table, toml-ts-mode's \
         beginning-of-defun goes to the table around it, and mark-defun \
         marks that; noel goes to the inline table's start, and marks it",
    ),
    dev("go.go", &["ul1"], 1, 251, GO_RAW_STRING),
    dev(
        "go.go",
        &[
            "fs1", "fs-1", "fs2", "fs-2", "dl-1", "ul-1", "ul-2", "paren",
        ],
        240,
        266,
        GO_RAW_STRING,
    ),
    dev("go.go", &["paren"], 193, 193, BRACKET_IN_STRING),
    dev("go.go", &["paren"], 216, 216, BRACKET_IN_STRING),
    dev("go.go", &["paren", "blink"], 245, 245, BRACKET_IN_STRING),
    dev("rust.rs", &["paren"], 231, 231, BRACKET_IN_STRING),
    dev("rust.rs", &["paren"], 284, 284, BRACKET_IN_STRING),
    dev("rust.rs", &["paren"], 364, 364, BRACKET_IN_STRING),
    dev("python.py", &["paren"], 62, 62, BRACKET_IN_STRING),
    dev(
        "python.py",
        &["paren", "blink"],
        189,
        189,
        BRACKET_IN_STRING,
    ),
    dev("c.c", &["paren", "blink"], 196, 196, BRACKET_IN_STRING),
    dev("cpp.cpp", &["paren"], 463, 463, BRACKET_IN_STRING),
    dev(
        "cmake.cmake",
        &["fl1", "fl-1", "dl1", "dl-1", "paren", "blink"],
        90,
        121,
        CMAKE_BRACKET_ARGUMENT,
    ),
    dev(
        "lua.lua",
        &[
            "fl1", "fl-1", "dl1", "dl-1", "ul1", "ul-1", "ul-2", "paren", "blink",
        ],
        94,
        122,
        LUA_LONG_STRING,
    ),
    dev(
        "lua.lua",
        &[
            "fs1", "fs-1", "fs2", "fs-2", "fl1", "fl-1", "dl1", "dl-1", "ul-1", "ul-2", "paren",
        ],
        149,
        186,
        LUA_LONG_COMMENT,
    ),
    dev("java.java", &["paren"], 247, 247, BRACKET_IN_STRING),
    dev("java.java", &["paren"], 440, 440, BRACKET_IN_STRING),
    dev(
        "java.java",
        &[
            "fs1", "fs2", "fs-1", "fs-2", "ul-1", "ul1", "paren", "blink",
        ],
        446,
        509,
        JAVA_TEXT_BLOCK,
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
        &["bod1", "bod2", "dl-1", "fl-1", "eod-1"],
        72,
        73,
        "at the end of the buffer's last key, yaml-ts-mode finds no list \
         or defun before point; noel finds that key's",
    ),
    dev("yaml.yaml", &["fs1", "fs2"], 1, 1, YAML_COMMENTS),
    dev(
        "yaml.yaml",
        &["fs-1", "fs-2", "dl-1"],
        13,
        34,
        YAML_COMMENTS,
    ),
    dev(
        "html.html",
        &["blink"],
        16,
        16,
        "sgml-syntax-propertize-function gives <!DOCTYPE html> comment-fence \
         syntax in html-ts-mode (unlike mhtml-ts-mode); noel pairs its angle \
         brackets consistently in both HTML modes",
    ),
    dev(
        "html.html",
        &["dl-1"],
        30,
        31,
        "sgml-syntax-propertize-function gives <!DOCTYPE html> comment-fence \
         syntax in html-ts-mode (unlike mhtml-ts-mode); noel steps back into \
         its closing `>` as a bracket",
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
fn run(s: &Structure, cmd: &str, pos: usize) -> String {
    let at = |p: usize| (s.text.char_index(p) + 1).to_string();
    let len = s.text.len();
    let motion = |r: Result<usize, noel_syntax::ScanError>| match r {
        Ok(p) => at(p),
        Err(e) => e.message,
    };
    let defun = |r: Option<usize>, edge: usize| match r {
        Some(p) => at(p),
        None => at(edge),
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
            Some(r) => format!("{},{}", at(r.start), at(r.end)),
            None => "-".to_string(),
        },
        "paren" => match s.paren_match(pos) {
            None => "-".to_string(),
            Some(m) => {
                let (tb, te) = match m.there {
                    Some(r) => (at(r.start), at(r.end)),
                    None => ("_".to_string(), "_".to_string()),
                };
                let mismatch = if m.mismatch { "1" } else { "_" };
                let here = format!("{},{}", at(m.here.start), at(m.here.end));
                format!("{here},{tb},{te},{mismatch}")
            }
        },
        "blink" => match s.matching_open(pos) {
            None => "-".to_string(),
            Some(m) => {
                let open = m.there.map_or("_".to_string(), |r| at(r.start));
                let mismatch = if m.mismatch { ",1" } else { "" };
                format!("{open}{mismatch}")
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
fn in_delimiter(s: &Structure, state: Option<&SyntaxState>, pos: usize) -> bool {
    let Some(state) = state else {
        return false;
    };
    if s.context_at(pos) != Context::Code {
        return false;
    }
    let check_tree = |tree: &tree_sitter::Tree| {
        let mut n = tree.root_node().descendant_for_byte_range(pos, pos);
        while let Some(node) = n {
            let k = node.kind();
            let atom = k.contains("comment")
                || k.contains("string")
                || k.ends_with("char_literal")
                || k == "quoted_attribute_value";
            if atom && node.start_byte() < pos && pos < node.end_byte() {
                return true;
            }
            n = node.parent();
        }
        false
    };
    if state.tree().is_some_and(check_tree) {
        return true;
    }
    if let Some(m) = state.mhtml_trees()
        && (m.js.as_ref().is_some_and(check_tree) || m.css.as_ref().is_some_and(check_tree))
    {
        return true;
    }
    false
}

fn check(file: &str, lang: Option<Lang>) {
    let source = std::fs::read_to_string(format!("{DIR}{file}")).unwrap();
    let text = Text::from_str(&source);
    let state = lang.map(|l| {
        let mut st = SyntaxState::new(l);
        st.update(&text, Duration::from_secs(10));
        st
    });
    let s = Structure::new(&text, state.as_ref().and_then(|st| st.tree()), lang)
        .with_mhtml(state.as_ref().and_then(|st| st.mhtml_trees()));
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
            if in_delimiter(&s, state.as_ref(), pos) {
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
            let got = run(&s, cmd, pos);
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
fn cpp() {
    check("cpp.cpp", Some(Lang::Cpp));
}

#[test]
fn java() {
    check("java.java", Some(Lang::Java));
}

#[test]
fn cmake() {
    check("cmake.cmake", Some(Lang::Cmake));
}

#[test]
fn lua() {
    check("lua.lua", Some(Lang::Lua));
}

#[test]
fn csharp() {
    check("csharp.cs", Some(Lang::CSharp));
}

#[test]
fn css() {
    check("css.css", Some(Lang::Css));
}

#[test]
fn html() {
    check("html.html", Some(Lang::Html));
}

#[test]
fn mhtml() {
    check("mhtml.html", Some(Lang::Mhtml));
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
fn ruby() {
    check("ruby.rb", Some(Lang::Ruby));
}

#[test]
fn php() {
    check("php.php", Some(Lang::Php));
}

#[test]
fn elixir() {
    check("elixir.ex", Some(Lang::Elixir));
}

#[test]
fn heex() {
    check("heex.heex", Some(Lang::Heex));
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
        ("cpp.cpp", Lang::Cpp),
        ("cmake.cmake", Lang::Cmake),
        ("lua.lua", Lang::Lua),
        ("csharp.cs", Lang::CSharp),
        ("css.css", Lang::Css),
        ("html.html", Lang::Html),
        ("mhtml.html", Lang::Mhtml),
        ("go.go", Lang::Go),
        ("go-unbalanced.go", Lang::Go),
        ("java.java", Lang::Java),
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
        if let noel_syntax::Detected::Lang(l) = noel_syntax::detect(&path, &source) {
            sources.push((source, l));
        }
    }
    for (source, lang) in sources {
        let text = Text::from_str(&source);
        let mut st = SyntaxState::new(lang);
        st.update(&text, Duration::from_secs(10));
        let s = Structure::new(&text, st.tree(), Some(lang)).with_mhtml(st.mhtml_trees());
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

// Random keys, seed 4095870999. The oracle records motion in short
// examples. This regression checks noel's native stack usage when a
// prefix argument produces tens of thousands of nested expressions.
#[test]
fn list_search_crosses_deep_javascript_in_both_directions() {
    let src = format!("[];\n{}x;\n[];", "!".repeat(37_000));
    let text = Text::from_str(&src);
    let mut state = SyntaxState::new(Lang::JavaScript);
    state.update(&text, Duration::from_secs(10));
    assert!(state.is_current());
    let s = Structure::new(&text, state.tree(), Some(Lang::JavaScript));
    assert_eq!(s.forward_list(2, 1).unwrap(), src.len() - 1);
    assert_eq!(s.forward_list(src.len() - 3, -1).unwrap(), 0);
}

// Seek past unrelated declarations, including over whitespace and
// comments. The ordinary oracle samples have too few siblings for this
// path, so use the same entry points on a wider syntax tree.
#[test]
fn bracket_feedback_on_a_wide_tree() {
    let item = "// a comment with )\nfunc sum() { f(a + b) }\n\n";
    let text = Text::from_str(&item.repeat(512));
    let mut state = SyntaxState::new(Lang::Go);
    state.update(&text, Duration::from_secs(10));
    assert!(state.is_current());
    let s = Structure::new(&text, state.tree(), Some(Lang::Go));
    for i in [0, 255, 511] {
        let base = i * item.len();
        let start = base + item.rfind('(').unwrap();
        let end = base + item.rfind(')').unwrap() + 1;
        assert_eq!(s.matching_open(end).unwrap().there, Some(start..start + 1));
        assert_eq!(s.forward_sexp(start, 1).unwrap(), end);
        assert_eq!(s.forward_sexp(end, -1).unwrap(), start);
    }
}
