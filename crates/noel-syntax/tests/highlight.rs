//! Highlighting of the samples in `tests/highlight/samples`: snapshots,
//! and agreement with the faces the author's Emacs modes give them
//! (`tests/highlight/emacs`, recorded by `just highlight-dumps`).
//!
//! `cargo test -p noel-syntax --test highlight -- --ignored --nocapture`
//! prints the agreement per language and the commonest differences.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use noel_syntax::{Lang, SyntaxState, color_swatches, highlight};
use noel_text::Text;

const SAMPLES: &[(&str, Lang)] = &[
    ("cache.go", Lang::Go),
    ("queue.ts", Lang::TypeScript),
    ("TaskList.tsx", Lang::Tsx),
    ("router.js", Lang::JavaScript),
    ("app.toml", Lang::Toml),
    ("build.sh", Lang::Bash),
    ("shapes.c", Lang::C),
    ("scheduler.cpp", Lang::Cpp),
    ("Inventory.java", Lang::Java),
    ("CMakeLists.txt", Lang::Cmake),
    ("tally.lua", Lang::Lua),
    ("Roster.cs", Lang::CSharp),
    ("theme.css", Lang::Css),
    ("app.html", Lang::Mhtml),
    ("list.heex", Lang::Heex),
    ("view.php", Lang::Php),
    ("counter.ex", Lang::Elixir),
    ("tally.rb", Lang::Ruby),
    ("go.work", Lang::GoWork),
    ("points.py", Lang::Python),
    ("ring.rs", Lang::Rust),
    ("deploy.yaml", Lang::Yaml),
    ("fixture.json", Lang::Json),
    ("schema.sql", Lang::Sql),
    ("inventory.proto", Lang::Proto),
    ("main.tf", Lang::Terraform),
    ("BUILD.bazel", Lang::Starlark),
    ("notes.md", Lang::Markdown),
    ("fences.md", Lang::Markdown),
];

/// The lowest agreement each sample may have, in percent, so tuning
/// doesn't regress unnoticed.
const FLOORS: &[(&str, f64)] = &[
    ("cache.go", 100.0),
    ("queue.ts", 100.0),
    ("TaskList.tsx", 100.0),
    ("router.js", 100.0),
    ("app.toml", 100.0),
    ("build.sh", 100.0),
    ("shapes.c", 100.0),
    ("scheduler.cpp", 100.0),
    ("Inventory.java", 100.0),
    ("CMakeLists.txt", 100.0),
    ("tally.lua", 100.0),
    // csharp-ts-mode learns which field has a method's return type by
    // asking whether a query that names its `type` field is valid, and
    // the tree-sitter library the oracle links says it is, for a field
    // a method never has. So the mode names the wrong field, and a
    // return type that is a name or a generic name has no face in the
    // dump; noel gives it the type's.
    ("Roster.cs", 99.0),
    ("theme.css", 100.0),
    ("app.html", 100.0),
    ("list.heex", 100.0),
    ("view.php", 100.0),
    ("counter.ex", 100.0),
    ("tally.rb", 100.0),
    ("go.work", 100.0),
    ("points.py", 100.0),
    ("ring.rs", 100.0),
    ("deploy.yaml", 100.0),
    ("fixture.json", 100.0),
    ("schema.sql", 93.0),
    ("inventory.proto", 100.0),
    ("main.tf", 98.0),
    ("BUILD.bazel", 99.0),
    ("notes.md", 100.0),
    ("fences.md", 100.0),
];

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/highlight")
}

fn sample(name: &str) -> String {
    std::fs::read_to_string(dir().join("samples").join(name)).unwrap()
}

fn parsed(lang: Lang, src: &str) -> (Text, SyntaxState) {
    let text = Text::from_str(src);
    let mut state = SyntaxState::new(lang);
    state.update(&text, Duration::from_secs(10));
    assert!(state.is_current());
    (text, state)
}

/// noel's face for every character of `src`.
fn noel_faces(lang: Lang, src: &str) -> Vec<Option<&'static str>> {
    let (text, state) = parsed(lang, src);
    let spans = highlight(&state, &text, 0..text.len());
    // Sorted, not overlapping, not empty, and on character boundaries.
    let mut end = 0;
    for s in &spans {
        assert!(end <= s.range.start && s.range.start < s.range.end, "{s:?}");
        assert!(src.is_char_boundary(s.range.start) && src.is_char_boundary(s.range.end));
        end = s.range.end;
    }
    // Highlighting part of the text gives the same faces there.
    let mid = text.line_start(text.line_count() / 2);
    let part = highlight(&state, &text, mid..text.len());
    let tail: Vec<_> = spans
        .iter()
        .filter(|s| s.range.end > mid)
        .map(|s| noel_syntax::Span {
            range: s.range.start.max(mid)..s.range.end,
            face: s.face,
            under: s.under.clone(),
        })
        .collect();
    assert_eq!(part, tail);
    let mut by_byte = vec![None; src.len()];
    for span in spans {
        for f in &mut by_byte[span.range] {
            *f = Some(span.face);
        }
    }
    src.char_indices().map(|(i, _)| by_byte[i]).collect()
}

/// What noel shows every character of `src` in: its face, or for a CSS
/// color the color, named as `emacs-faces.el` names Emacs's
/// (`swatch #3b82f6`). The foreground on it isn't Emacs's to compare
/// with, which batch Emacs picks for the nearest of eight colors.
fn noel_looks(lang: Lang, src: &str) -> Vec<Option<String>> {
    let (text, state) = parsed(lang, src);
    let swatches = color_swatches(&state, &text, 0..text.len());
    // As the faces are: in order, apart, and the same for a part.
    let mut end = 0;
    for s in &swatches {
        assert!(end <= s.range.start && s.range.start < s.range.end, "{s:?}");
        end = s.range.end;
    }
    let mid = text.line_start(text.line_count() / 2);
    let tail: Vec<_> = swatches
        .iter()
        .filter(|s| s.range.end > mid)
        .map(|s| noel_syntax::Swatch {
            range: s.range.start.max(mid)..s.range.end,
            ..s.clone()
        })
        .collect();
    assert_eq!(color_swatches(&state, &text, mid..text.len()), tail);
    let mut by_byte = vec![None; src.len()];
    for s in swatches {
        let (r, g, b) = s.bg;
        assert_eq!(s.fg, noel_syntax::css_colors::readable_foreground(s.bg));
        by_byte[s.range].fill(Some(format!("swatch #{r:02x}{g:02x}{b:02x}")));
    }
    noel_faces(lang, src)
        .into_iter()
        .zip(src.char_indices())
        .map(|(face, (i, _))| by_byte[i].take().or(face.map(str::to_string)))
        .collect()
}

struct Dump {
    faces: Vec<Option<String>>,
    aliases: HashMap<String, String>,
    invisible: HashSet<String>,
}

impl Dump {
    fn load(name: &str, chars: usize) -> Dump {
        Self::load_in(&dir(), name, chars)
    }

    fn load_in(root: &std::path::Path, name: &str, chars: usize) -> Dump {
        let path = root.join("emacs").join(format!("{name}.json"));
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut faces = vec![None; chars];
        for run in json["faces"].as_array().unwrap() {
            let start = run[0].as_u64().unwrap() as usize;
            let end = run[1].as_u64().unwrap() as usize;
            let face = run[2].as_str().unwrap();
            for f in &mut faces[start..end.min(chars)] {
                *f = Some(face.to_string());
            }
        }
        let aliases = json["aliases"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
            .collect();
        let invisible = json["invisible"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        Dump {
            faces,
            aliases,
            invisible,
        }
    }

    /// The face as it looks: aliases resolved, and none for a face with
    /// no attributes.
    fn look<'a>(&'a self, face: Option<&'a str>) -> &'a str {
        let Some(face) = face else {
            return "-";
        };
        let face = self.aliases.get(face).map_or(face, String::as_str);
        if self.invisible.contains(face) {
            "-"
        } else {
            face
        }
    }
}

/// For Markdown, the face of each character of `src` that is in a tag
/// if all of `src` is read as HTML: `"-"` for none.
///
/// markdown-ts-mode gives its `html_block`s and inline tags to an HTML
/// parser, and once Emacs has the HTML grammar there is another that
/// reads the whole buffer, so a `<` anywhere starts a tag: the
/// `<Duration, Error>` of a Rust fence has a tag's name and an
/// attribute's faces, C's `<stdio.h>` loses its string's, and an
/// autolink's `https` is a tag's name. noel has HTML only where Markdown
/// does (design §15.1), and where Emacs's face is the stray parser's and
/// noel's is not, the character isn't counted.
fn stray_html(lang: Lang, src: &str) -> Option<Vec<Option<&'static str>>> {
    if lang != Lang::Markdown {
        return None;
    }
    let (_, state) = parsed(Lang::Html, src);
    let mut in_tag = vec![false; src.len()];
    let mut stack = vec![state.tree().unwrap().root_node()];
    while let Some(n) = stack.pop() {
        if n.kind().ends_with("_tag") {
            in_tag[n.byte_range()].fill(true);
        } else {
            stack.extend(n.children(&mut n.walk()));
        }
    }
    let faces = noel_faces(Lang::Html, src);
    Some(
        src.char_indices()
            .zip(faces)
            .map(|((i, _), face)| in_tag[i].then_some(face.unwrap_or("-")))
            .collect(),
    )
}

struct Agreement {
    chars: usize,
    same: usize,
    /// (Emacs face, noel face) to the count and an example.
    diffs: BTreeMap<(String, String), (usize, String)>,
}

fn agreement(name: &str, lang: Lang) -> Agreement {
    agreement_in(&dir(), name, lang)
}

fn agreement_in(root: &std::path::Path, name: &str, lang: Lang) -> Agreement {
    let src = std::fs::read_to_string(root.join("samples").join(name)).unwrap();
    let chars: Vec<char> = src.chars().collect();
    let ours = noel_looks(lang, &src);
    let dump = Dump::load_in(root, name, chars.len());
    let mut a = Agreement {
        chars: 0,
        same: 0,
        diffs: BTreeMap::new(),
    };
    let stray = stray_html(lang, &src);
    for (i, c) in chars.iter().enumerate() {
        if c.is_whitespace() {
            continue;
        }
        let emacs = dump.look(dump.faces[i].as_deref());
        let noel = dump.look(ours[i].as_deref());
        if emacs != noel && stray.as_ref().is_some_and(|html| html[i] == Some(emacs)) {
            continue;
        }
        a.chars += 1;
        if emacs == noel {
            a.same += 1;
            continue;
        }
        let e = a
            .diffs
            .entry((emacs.to_string(), noel.to_string()))
            .or_insert((0, String::new()));
        if e.0 == 0 {
            // The word around the first difference.
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            let start = (0..i)
                .rev()
                .take_while(|&j| is_word(chars[j]))
                .last()
                .unwrap_or(i);
            let end = (i..chars.len())
                .find(|&j| !is_word(chars[j]))
                .unwrap_or(i + 1)
                .max(i + 1);
            let line = src[..src.char_indices().nth(i).unwrap().0]
                .matches('\n')
                .count()
                + 1;
            e.1 = format!("{}:{line}", chars[start..end].iter().collect::<String>());
        }
        e.0 += 1;
    }
    a
}

fn percent(a: &Agreement) -> f64 {
    100.0 * a.same as f64 / a.chars as f64
}

#[test]
#[ignore = "a report for tuning queries: run with --ignored --nocapture"]
fn emacs_agreement_report() {
    let mut total = (0, 0);
    for &(name, lang) in SAMPLES {
        let a = agreement(name, lang);
        total.0 += a.same;
        total.1 += a.chars;
        println!(
            "{name:<16} {:>6.1}%  ({} of {} characters)",
            percent(&a),
            a.same,
            a.chars
        );
        let mut diffs: Vec<_> = a.diffs.iter().collect();
        diffs.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
        for ((emacs, noel), (n, example)) in diffs.iter().take(12) {
            println!("    {n:>5}  emacs {emacs:<34} noel {noel:<30} {example}");
        }
    }
    println!(
        "{:<16} {:>6.1}%",
        "all",
        100.0 * total.0 as f64 / total.1 as f64
    );
    // HIGHLIGHT_SAMPLE=cache.go shows each line that differs, with
    // Emacs's faces (E) and noel's (G) under it.
    if let Ok(name) = std::env::var("HIGHLIGHT_SAMPLE") {
        let &(_, lang) = SAMPLES.iter().find(|(n, _)| *n == name).unwrap();
        print!("{}", side_by_side(&name, lang));
    }
}

fn side_by_side(name: &str, lang: Lang) -> String {
    let src = sample(name);
    let ours = noel_looks(lang, &src);
    let dump = Dump::load(name, ours.len());
    let letter = |face: &str| match face {
        "-" => ' ',
        f => LETTERS.iter().find(|(n, _)| *n == f).map_or('?', |l| l.1),
    };
    let mut out = String::new();
    let mut i = 0;
    for (n, line) in src.lines().enumerate() {
        let (mut e, mut g) = (String::new(), String::new());
        for c in line.chars() {
            let tab = |m| if c == '\t' { '\t' } else { m };
            e.push(tab(letter(dump.look(dump.faces[i].as_deref()))));
            g.push(tab(letter(dump.look(ours[i].as_deref()))));
            i += 1;
        }
        i += 1;
        if e != g {
            out.push_str(&format!(
                "{:>4}  {line}\n   E  {}\n   G  {}\n",
                n + 1,
                e.trim_end(),
                g.trim_end()
            ));
        }
    }
    out
}

#[test]
fn emacs_agreement_does_not_regress() {
    for &(name, floor) in FLOORS {
        let &(_, lang) = SAMPLES.iter().find(|(n, _)| *n == name).unwrap();
        let p = percent(&agreement(name, lang));
        assert!(p >= floor, "{name}: {p:.1}% agreement, below {floor}%");
    }
}

/// One letter per face, for snapshots.
const LETTERS: &[(&str, char)] = &[
    ("font-lock-builtin-face", 'b'),
    ("font-lock-comment-face", 'c'),
    ("font-lock-constant-face", 'C'),
    ("font-lock-doc-face", 'd'),
    ("font-lock-escape-face", 'e'),
    ("font-lock-function-name-face", 'f'),
    ("font-lock-keyword-face", 'k'),
    ("font-lock-number-face", 'n'),
    ("font-lock-preprocessor-face", 'p'),
    ("font-lock-regexp-face", 'r'),
    ("font-lock-string-face", 's'),
    ("font-lock-type-face", 't'),
    ("font-lock-variable-name-face", 'v'),
    // The faces of Emacs's tree-sitter modes.
    ("font-lock-bracket-face", 'B'),
    ("font-lock-comment-delimiter-face", 'x'),
    ("font-lock-delimiter-face", 'D'),
    ("font-lock-doc-markup-face", 'm'),
    ("font-lock-function-call-face", 'F'),
    ("font-lock-misc-punctuation-face", 'M'),
    ("font-lock-negation-char-face", 'N'),
    ("font-lock-operator-face", 'o'),
    ("font-lock-property-name-face", 'y'),
    ("font-lock-property-use-face", 'Y'),
    ("font-lock-punctuation-face", 'P'),
    ("font-lock-variable-use-face", 'V'),
    ("font-lock-warning-face", 'w'),
];

/// Each line of the sample, followed by a line of face letters under it
/// if any of it has a face.
fn render(name: &str, lang: Lang) -> String {
    let src = sample(name);
    let faces = noel_faces(lang, &src);
    let mut out = String::from("legend:");
    for (face, letter) in LETTERS {
        out.push_str(&format!(
            " {letter}={}",
            face.trim_start_matches("font-lock-")
        ));
    }
    out.push('\n');
    let mut faces = faces.into_iter();
    for line in src.split_inclusive('\n') {
        let mut marks = String::new();
        for c in line.chars() {
            let face = faces.next().unwrap();
            marks.push(match (c, face) {
                ('\n', _) => '\n',
                ('\t', _) => '\t',
                (_, None) => ' ',
                (_, Some(f)) => LETTERS.iter().find(|(n, _)| *n == f).map_or('?', |l| l.1),
            });
        }
        out.push_str(line);
        if !line.ends_with('\n') {
            out.push('\n');
        }
        if marks.trim().is_empty() {
            continue;
        }
        out.push_str(marks.trim_end());
        out.push('\n');
    }
    out
}

macro_rules! snapshot {
    ($test:ident, $name:literal, $lang:expr) => {
        #[test]
        fn $test() {
            insta::assert_snapshot!(render($name, $lang));
        }
    };
}

snapshot!(go, "cache.go", Lang::Go);
snapshot!(typescript, "queue.ts", Lang::TypeScript);
snapshot!(tsx, "TaskList.tsx", Lang::Tsx);
snapshot!(javascript, "router.js", Lang::JavaScript);
snapshot!(toml, "app.toml", Lang::Toml);
snapshot!(bash, "build.sh", Lang::Bash);
snapshot!(c, "shapes.c", Lang::C);
snapshot!(cpp, "scheduler.cpp", Lang::Cpp);
snapshot!(java, "Inventory.java", Lang::Java);
snapshot!(cmake, "CMakeLists.txt", Lang::Cmake);
snapshot!(lua, "tally.lua", Lang::Lua);
snapshot!(heex, "list.heex", Lang::Heex);
snapshot!(php, "view.php", Lang::Php);
snapshot!(elixir, "counter.ex", Lang::Elixir);
snapshot!(ruby, "tally.rb", Lang::Ruby);
snapshot!(csharp, "Roster.cs", Lang::CSharp);
snapshot!(python, "points.py", Lang::Python);
snapshot!(rust, "ring.rs", Lang::Rust);
snapshot!(yaml, "deploy.yaml", Lang::Yaml);
snapshot!(json, "fixture.json", Lang::Json);
snapshot!(sql, "schema.sql", Lang::Sql);
snapshot!(proto, "inventory.proto", Lang::Proto);
snapshot!(terraform, "main.tf", Lang::Terraform);
snapshot!(starlark, "BUILD.bazel", Lang::Starlark);
// The vendored grammars, which the author's Emacs doesn't highlight to
// compare with.
snapshot!(dockerfile, "Dockerfile", Lang::Dockerfile);
snapshot!(gomod, "go.mod", Lang::GoMod);
snapshot!(gowork, "go.work", Lang::GoWork);
snapshot!(just, "justfile", Lang::Just);
snapshot!(textproto, "fleet.textproto", Lang::TextProto);
snapshot!(query, "captures.scm", Lang::Query);
snapshot!(zig, "ledger.zig", Lang::Zig);
snapshot!(kotlin, "Ledger.kt", Lang::Kotlin);
snapshot!(kotlin_vendored, "Routes.kt", Lang::Kotlin);
snapshot!(swift, "Router.swift", Lang::Swift);

/// Looking for a JSDoc comment's `/**` doesn't cut a character wider than
/// a byte in half.
#[test]
fn a_comment_starting_with_wide_text_is_highlighted() {
    let faces = noel_faces(Lang::JavaScript, "//é\nlet x = 1;\n");
    assert!(faces[..3].iter().all(Option::is_some), "{faces:?}");
}

/// A screen of a hundred thousand brackets in a row is highlighted in
/// time. The parser makes an error of them with each for a child, where
/// tree-sitter's query cursor takes time by the square of their number,
/// so the query is run from each child on the screen by itself. The
/// random keys of `just fuzz` type such text, with a number before `{`.
#[test]
fn a_very_deep_tree_is_highlighted_in_time() {
    for (lang, head, bracket) in [
        (Lang::Go, "package main\n\nfunc main() {\n\tx := 1\n", "{"),
        (Lang::Cmake, "project(p)\nset(S a.c)\nf", "("),
        (Lang::CSharp, "class A\n{\n    int x = 1;\n", "{"),
        (Lang::Swift, "class A {\n    let x = 1\n", "{"),
    ] {
        let src = format!("{head}{}\n", bracket.repeat(100_000));
        let text = Text::from_str(&src);
        let mut state = SyntaxState::new(lang);
        state.update(&text, Duration::from_secs(60));
        assert!(state.is_current(), "{lang:?}");
        let started = std::time::Instant::now();
        // What a window shows: the first lines, and the brackets' end.
        let top = highlight(&state, &text, 0..head.len() + 2000);
        highlight(&state, &text, text.len() - 2000..text.len());
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{lang:?}: {:?}",
            started.elapsed()
        );
        // The code before the brackets has its faces all the same.
        assert!(top.iter().any(|s| s.range.end <= head.len()), "{lang:?}");
    }
}

#[path = "indent/common.rs"]
mod indent;

/// For an external corpus with the same samples/ and emacs/ layout as
/// tests/highlight. Use an absolute path in NOEL_MODE_CORPUS. Record each
/// samples/FILE as emacs/FILE.json with tests/highlight/emacs-faces.el.
/// Compare indentation with the project's own, using spaces.
#[test]
#[ignore = "set NOEL_MODE_CORPUS to a directory of files and face recordings"]
fn mode_corpus() {
    let Some(root) = std::env::var_os("NOEL_MODE_CORPUS").map(PathBuf::from) else {
        return;
    };
    let mut counts = BTreeMap::new();
    let mut differences = BTreeMap::new();
    for entry in std::fs::read_dir(root.join("samples")).unwrap() {
        let path = entry.unwrap().path();
        let src = std::fs::read_to_string(&path).unwrap();
        let noel_syntax::Detected::Lang(lang) = noel_syntax::detect(&path, &src) else {
            continue;
        };
        let name = path.file_name().unwrap().to_str().unwrap();
        let faces = agreement_in(&root, name, lang);
        for (faces, (n, _)) in faces.diffs {
            *differences.entry((lang, faces)).or_insert(0) += n;
        }
        let lines =
            indent::reindent_with(lang, &src, &noel_syntax::IndentOptions::new(lang, 8), false);
        let entry = counts.entry(lang.info().name).or_insert([0usize; 5]);
        entry[0] += 1;
        entry[1] += faces.same;
        entry[2] += faces.chars;
        entry[3] += lines.unchanged;
        entry[4] += lines.lines;
    }
    assert!(!counts.is_empty());
    let mut ranked: Vec<_> = differences.into_iter().collect();
    ranked.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    for ((lang, (emacs, noel)), n) in ranked.iter().take(16) {
        println!("{lang:?} {n} {emacs} -> {noel}");
    }
    for (name, [files, same, chars, unchanged, lines]) in counts {
        println!(
            "{name} {files} files, {same}/{chars} characters with the same face, {unchanged}/{lines} lines unchanged"
        );
    }
}

// These grammars have no built-in Emacs modes. Check the same regions
// both in files and through Markdown's parser with a nonzero byte offset.
#[test]
fn template_languages_and_fences() {
    for (lang, src, checks) in [
        (
            Lang::Erb,
            "<div title=\"é <%= @title %>!\"><%# private %></div>\n<script>let x = <%= @number %>;</script>\n",
            [
                ("div", "font-lock-function-name-face"),
                ("@title", "font-lock-variable-use-face"),
                ("!", "font-lock-string-face"),
                ("private", "font-lock-comment-face"),
                ("@number", "font-lock-variable-use-face"),
            ],
        ),
        (
            Lang::Heex,
            "<script>function greet() { return 123; }</script>\n<style>p { color: red; }</style>\n",
            [
                ("function", "font-lock-keyword-face"),
                ("greet", "font-lock-function-name-face"),
                ("return", "font-lock-keyword-face"),
                ("123", "font-lock-number-face"),
                ("color", "css-property"),
            ],
        ),
        (
            Lang::Vue,
            "<template><p v-if=\"count > 123\">{{ item.name }}</p></template>\n<script setup lang=\"ts\">const value: number = 5</script>\n<style>p { color: red; }</style>\n",
            [
                ("v-if", "font-lock-keyword-face"),
                ("123", "font-lock-number-face"),
                ("item", "font-lock-variable-use-face"),
                ("number", "font-lock-type-face"),
                ("color", "css-property"),
            ],
        ),
        (
            Lang::Svelte,
            "<script lang='ts'>let count: number = 4;</script>\n{#if count > 123}<p>{item.name}</p>{:else}<p>empty</p>{/if}\n",
            [
                ("let", "font-lock-keyword-face"),
                ("number", "font-lock-type-face"),
                ("#if", "font-lock-keyword-face"),
                ("123", "font-lock-number-face"),
                ("item", "font-lock-variable-use-face"),
            ],
        ),
    ] {
        let fenced = format!("Préface\n\n```{}\n{src}```\n", lang.info().name);
        for (mode, code) in [(lang, src), (Lang::Markdown, fenced.as_str())] {
            let faces = noel_faces(mode, code);
            for (word, want) in checks {
                let byte = code.find(word).unwrap();
                assert_eq!(
                    faces[code[..byte].chars().count()],
                    Some(want),
                    "{mode:?} {word} in {code}"
                );
            }
        }
    }
}

/// For languages without a counterpart in the pinned Emacs. Run on
/// external sources to check ranges and incremental edits, then report
/// indentation against the files' own whitespace.
#[test]
#[ignore = "set NOEL_SOURCE_CORPUS to a directory of source files"]
fn source_corpus() {
    let Some(root) = std::env::var_os("NOEL_SOURCE_CORPUS") else {
        return;
    };
    let mut totals = BTreeMap::new();
    for file in std::fs::read_dir(root).unwrap() {
        let path = file.unwrap().path();
        let src = std::fs::read_to_string(&path).unwrap();
        let noel_syntax::Detected::Lang(lang) = noel_syntax::detect(&path, &src) else {
            continue;
        };
        if !matches!(
            lang,
            Lang::Vue
                | Lang::Svelte
                | Lang::Erb
                | Lang::Nix
                | Lang::Dart
                | Lang::Scala
                | Lang::Xml
                | Lang::Graphql
                | Lang::Scss
                | Lang::Astro
                | Lang::Prisma
                | Lang::Latex
                | Lang::Typst
                | Lang::Haskell
                | Lang::Ocaml
                | Lang::OcamlInterface
                | Lang::Clojure
                | Lang::Erlang
                | Lang::Gleam
                | Lang::Fish
                | Lang::Nu
                | Lang::Odin
                | Lang::Glsl
                | Lang::Wgsl
                | Lang::Cue
                | Lang::Rego
        ) {
            continue;
        }
        noel_faces(lang, &src);
        let (mut text, mut state) = parsed(lang, &src);
        let original = highlight(&state, &text, 0..text.len());
        let pos = text.line_start(text.line_count() / 2);
        text.replace(pos..pos, "é\n").unwrap();
        state.update(&text, Duration::from_secs(10));
        text.replace(pos..pos + 3, "").unwrap();
        state.update(&text, Duration::from_secs(10));
        assert_eq!(
            original,
            highlight(&state, &text, 0..text.len()),
            "{}",
            path.display()
        );
        let mut opts = noel_syntax::IndentOptions::new(lang, 2);
        opts.js_offset = 2;
        opts.css_offset = 2;
        let summary = totals.entry(lang.info().name).or_insert([0; 3]);
        summary[0] += 1;
        for (line, s) in src
            .lines()
            .enumerate()
            .filter(|(_, s)| !s.trim().is_empty())
        {
            let indent = noel_syntax::indent_line_in_region(
                lang,
                state.tree().unwrap(),
                state.mhtml_trees(),
                &text,
                line,
                &opts,
                noel_syntax::Batch::Moved(&[]),
            );
            let mut column = 0;
            for c in s.chars().take_while(|c| c.is_whitespace()) {
                column = if c == '\t' {
                    column + 2 - column % 2
                } else {
                    column + 1
                };
            }
            if !matches!(indent, noel_syntax::Indentation::Column(n) if n!=column) {
                summary[1] += 1;
            }
            summary[2] += 1;
        }
    }
    assert!(!totals.is_empty());
    for (lang, [files, kept, lines]) in totals {
        println!("{lang}: {files} files, {kept}/{lines} lines unchanged");
    }
}

// No built-in oracle modes for these languages. In particular, the
// interpolation should show code faces even inside a Markdown fence.
#[test]
fn nix_dart_and_scala_interpolation() {
    for (lang, src, checks) in [
        (
            Lang::Nix,
            "let greet = user: \"Hi ${user}!\"; in greet \"you\"\n",
            [
                ("let", "font-lock-keyword-face"),
                ("greet", "font-lock-function-name-face"),
                ("Hi", "font-lock-string-face"),
                ("user}", "font-lock-variable-use-face"),
            ],
        ),
        (
            Lang::Dart,
            "class App { String greet(String user) => 'Hi ${user}!'; }\n",
            [
                ("App", "font-lock-type-face"),
                ("greet", "font-lock-function-name-face"),
                ("Hi", "font-lock-string-face"),
                ("user}", "font-lock-variable-use-face"),
            ],
        ),
        (
            Lang::Scala,
            "object App { def greet(user: String) = s\"Hi ${user}!\" }\n",
            [
                ("App", "font-lock-type-face"),
                ("greet", "font-lock-function-name-face"),
                ("Hi", "font-lock-string-face"),
                ("user}", "font-lock-variable-use-face"),
            ],
        ),
    ] {
        let fenced = format!("Préface\n\n```{}\n{src}```\n", lang.info().name);
        for (mode, code) in [(lang, src), (Lang::Markdown, fenced.as_str())] {
            let faces = noel_faces(mode, code);
            for (word, want) in checks {
                let byte = code.find(word).unwrap();
                assert_eq!(
                    faces[code[..byte].chars().count()],
                    Some(want),
                    "{mode:?} {word} in {code}"
                );
            }
        }
    }
}

#[test]
fn nix_dart_and_scala_highlight_details() {
    fn face_at<'a>(src: &str, faces: &[Option<&'a str>], needle: &str) -> Option<&'a str> {
        let byte = src.find(needle).unwrap();
        faces[src[..byte].chars().count()]
    }

    // Nix: dotted function call, dollar escape in indented string, builtins,
    // and inherit attribute names.
    let nix = "{ lib }: let inherit (lib) mkIf; in lib.optionalString true ''$$foo''\n";
    let faces = noel_faces(Lang::Nix, nix);
    assert_eq!(
        face_at(nix, &faces, "mkIf"),
        Some("font-lock-variable-name-face")
    );
    assert_eq!(
        face_at(nix, &faces, "optionalString"),
        Some("font-lock-function-call-face")
    );
    assert_eq!(
        face_at(nix, &faces, "true"),
        Some("font-lock-constant-face")
    );

    // Dart: block doc comments, soft `await` identifier vs `await` keyword,
    // typedef, and enum entries.
    let dart = "/** Doc */\ntypedef Cb = void Function();\nenum Color { red }\nint syncFn() { final await = 1; return await; }\nFuture<int> asyncFn(Future<int> x) async => await x;\n";
    let faces = noel_faces(Lang::Dart, dart);
    assert_eq!(
        face_at(dart, &faces, "/** Doc */"),
        Some("font-lock-doc-face")
    );
    assert_eq!(face_at(dart, &faces, "Cb"), Some("font-lock-type-face"));
    assert_eq!(
        face_at(dart, &faces, "red"),
        Some("font-lock-constant-face")
    );
    assert_eq!(
        face_at(dart, &faces, "await ="),
        Some("font-lock-variable-name-face")
    );
    assert_eq!(
        face_at(dart, &faces, "await x"),
        Some("font-lock-keyword-face")
    );

    // Scala: ScalaDoc vs empty `/**/`, `null`, soft `extension` keyword vs
    // identifier, `end` marker, soft modifiers, and Scala CLI `//> using`.
    let scala = "//> using scala 3.3\n/** Doc */\nval x = /**/ null\nval extension = \".scala\"\nopaque type Id = Int\nextension (s: String)\n  def bang = s + \"!\"\nend extension\n";
    let faces = noel_faces(Lang::Scala, scala);
    assert_eq!(
        face_at(scala, &faces, "/** Doc */"),
        Some("font-lock-doc-face")
    );
    assert_eq!(
        face_at(scala, &faces, "/**/"),
        Some("font-lock-comment-face")
    );
    assert_eq!(
        face_at(scala, &faces, "null"),
        Some("font-lock-constant-face")
    );
    assert_eq!(
        face_at(scala, &faces, "extension ="),
        Some("font-lock-variable-name-face")
    );
    assert_eq!(
        face_at(scala, &faces, "extension (s"),
        Some("font-lock-keyword-face")
    );
    assert_eq!(
        face_at(scala, &faces, "opaque"),
        Some("font-lock-keyword-face")
    );
    assert_eq!(
        face_at(scala, &faces, "end extension"),
        Some("font-lock-keyword-face")
    );
}

// No built-in tree-sitter oracle modes in the pinned Emacs for XML, GraphQL,
// SCSS, Astro, Prisma, LaTeX, or Typst. Check direct and fenced highlighting,
// embedded Astro languages, and key grammar constructs.
#[test]
fn web_data_docs_highlighting_and_fences() {
    fn face_at<'a>(src: &str, faces: &[Option<&'a str>], needle: &str) -> Option<&'a str> {
        let byte = src.find(needle).unwrap();
        faces[src[..byte].chars().count()]
    }

    type Case<'a> = (Lang, &'a str, &'a str, &'a [(&'a str, &'a str)]);
    let cases: &[Case<'_>] = &[
        (
            Lang::Xml,
            "xml",
            "<?xml version=\"1.0\"?>\n<!-- note -->\n<svg viewBox=\"0 0 10 10\"><path d=\"M0 0\"/></svg>\n",
            &[
                ("<!-- note -->", "font-lock-comment-face"),
                ("svg", "font-lock-function-name-face"),
                ("viewBox", "font-lock-variable-name-face"),
                ("\"0 0 10 10\"", "font-lock-string-face"),
            ],
        ),
        (
            Lang::Graphql,
            "graphql",
            "\"\"\"Account doc\"\"\"\ntype User @entity {\n  id: ID!\n}\nquery GetUser($id: ID!) { user(id: $id) { id } }\n",
            &[
                ("\"\"\"Account doc\"\"\"", "font-lock-doc-face"),
                ("type", "font-lock-keyword-face"),
                ("User", "font-lock-type-face"),
                ("@entity", "font-lock-preprocessor-face"),
                ("GetUser", "font-lock-function-name-face"),
                ("$id", "font-lock-variable-name-face"),
            ],
        ),
        (
            Lang::Scss,
            "scss",
            "// theme\n@use \"sass:math\";\n$accent: #09f !default;\n@mixin btn($bg) { .btn { color: $bg; } }\n",
            &[
                ("// theme", "font-lock-comment-face"),
                ("@use", "font-lock-builtin-face"),
                ("$accent", "font-lock-variable-name-face"),
                ("!default", "font-lock-builtin-face"),
                ("btn(", "font-lock-function-name-face"),
                ("color", "css-property"),
            ],
        ),
        (
            Lang::Astro,
            "astro",
            "---\nconst title: string = \"Hi\";\n---\n<main client:load><h1>{title}</h1></main>\n<style lang=\"scss\">$c: red; h1 { color: $c; }</style>\n",
            &[
                ("---", "font-lock-preprocessor-face"),
                ("const", "font-lock-keyword-face"),
                ("string", "font-lock-type-face"),
                ("main", "font-lock-function-name-face"),
                ("client:load", "font-lock-builtin-face"),
                ("$c", "font-lock-variable-name-face"),
            ],
        ),
        (
            Lang::Prisma,
            "prisma",
            "// dev note\n/// Account doc\nmodel User {\n  id Int @id @default(autoincrement())\n  email String?\n  @@index([email])\n}\n",
            &[
                ("// dev note", "font-lock-comment-face"),
                ("/// Account doc", "font-lock-doc-face"),
                ("model", "font-lock-keyword-face"),
                ("User", "font-lock-type-face"),
                ("email", "font-lock-property-name-face"),
                ("String", "font-lock-type-face"),
                ("@id", "font-lock-preprocessor-face"),
                ("@@index", "font-lock-preprocessor-face"),
            ],
        ),
        (
            Lang::Latex,
            "latex",
            "% intro\n\\documentclass{article}\n\\section{Overview}\n\\begin{equation}\\label{eq:e}\n  E = mc^2\n\\end{equation}\n",
            &[
                ("% intro", "font-lock-comment-face"),
                ("\\documentclass", "font-lock-preprocessor-face"),
                ("\\section", "font-lock-keyword-face"),
                ("{Overview}", "markdown-ts-heading-2"),
                ("equation", "font-lock-type-face"),
                ("\\label", "font-lock-builtin-face"),
                ("eq:e", "font-lock-constant-face"),
            ],
        ),
        (
            Lang::Typst,
            "typst",
            "// doc\n= Heading\n#let greet(name) = \"Hi\"\n*bold* and $x + 1$ <intro>\n",
            &[
                ("// doc", "font-lock-comment-face"),
                ("Heading", "markdown-ts-heading-1"),
                ("let", "font-lock-keyword-face"),
                ("greet", "font-lock-function-name-face"),
                ("\"Hi\"", "font-lock-string-face"),
                ("*bold*", "markdown-ts-bold"),
                ("<intro>", "font-lock-constant-face"),
            ],
        ),
        (
            Lang::Haskell,
            "haskell",
            "{-# LANGUAGE OverloadedStrings #-}\n-- | Doc\nmodule Main where\ndata Color = Red | Blue\ngreet :: String -> String\ngreet x = \"Hi\"\n",
            &[
                (
                    "{-# LANGUAGE OverloadedStrings #-}",
                    "font-lock-preprocessor-face",
                ),
                ("-- | Doc", "font-lock-doc-face"),
                ("module", "font-lock-keyword-face"),
                ("Color", "font-lock-type-face"),
                ("Red", "font-lock-constant-face"),
                ("greet ::", "font-lock-function-name-face"),
                ("\"Hi\"", "font-lock-string-face"),
            ],
        ),
        (
            Lang::Ocaml,
            "ocaml",
            "(** Doc *)\ntype color = Red | Blue\nlet greet name = \"Hi \" ^ name\n",
            &[
                ("(** Doc *)", "font-lock-doc-face"),
                ("type", "font-lock-keyword-face"),
                ("color", "font-lock-type-face"),
                ("Red", "font-lock-constant-face"),
                ("greet", "font-lock-function-name-face"),
                ("\"Hi \"", "font-lock-string-face"),
            ],
        ),
        (
            Lang::OcamlInterface,
            "mli",
            "(* sig *)\ntype t\nval greet : string -> string\n",
            &[
                ("(* sig *)", "font-lock-comment-face"),
                ("val", "font-lock-keyword-face"),
                ("greet", "font-lock-function-name-face"),
                ("string", "font-lock-type-face"),
            ],
        ),
        (
            Lang::Clojure,
            "clojure",
            ";; note\n(ns demo.core)\n(defn greet \"Says hi\" [x] (str :ok x))\n",
            &[
                (";; note", "font-lock-comment-face"),
                ("ns", "font-lock-keyword-face"),
                ("demo.core", "font-lock-type-face"),
                ("defn", "font-lock-keyword-face"),
                ("greet", "font-lock-function-name-face"),
                ("\"Says hi\"", "font-lock-doc-face"),
                (":ok", "font-lock-constant-face"),
            ],
        ),
        (
            Lang::Erlang,
            "erlang",
            "%% doc\n-module(demo).\n-record(user, {name}).\n-define(MAX, 10).\ngreet(X) -> {ok, X}.\n",
            &[
                ("%% doc", "font-lock-doc-face"),
                ("demo", "font-lock-type-face"),
                ("user", "font-lock-type-face"),
                ("MAX", "font-lock-preprocessor-face"),
                ("greet", "font-lock-function-name-face"),
                ("ok", "font-lock-constant-face"),
            ],
        ),
        (
            Lang::Gleam,
            "gleam",
            "/// Doc\npub type Color { Red }\npub fn greet(x: Color) -> String { \"hi\" }\n",
            &[
                ("/// Doc", "font-lock-doc-face"),
                ("pub", "font-lock-keyword-face"),
                ("Color", "font-lock-type-face"),
                ("Red", "font-lock-constant-face"),
                ("greet", "font-lock-function-name-face"),
                ("\"hi\"", "font-lock-string-face"),
            ],
        ),
        (
            Lang::Fish,
            "fish",
            "# note\nfunction greet\n    echo \"hi $argv\"\nend\n",
            &[
                ("# note", "font-lock-comment-face"),
                ("function", "font-lock-keyword-face"),
                ("greet", "font-lock-function-name-face"),
                ("echo", "font-lock-function-call-face"),
                ("$argv", "font-lock-variable-name-face"),
                ("end", "font-lock-keyword-face"),
            ],
        ),
        (
            Lang::Nu,
            "nu",
            "# note\ndef greet [name: string] {\n    $\"hi ($name)\"\n}\n",
            &[
                ("# note", "font-lock-comment-face"),
                ("def", "font-lock-keyword-face"),
                ("greet", "font-lock-function-name-face"),
                ("string", "font-lock-type-face"),
                ("$name", "font-lock-variable-name-face"),
            ],
        ),
        (
            Lang::Odin,
            "odin",
            "package main\n// note\nPoint :: struct { x: int }\nmain :: proc() -> int { return 1 }\n",
            &[
                ("package", "font-lock-keyword-face"),
                ("// note", "font-lock-comment-face"),
                ("Point", "font-lock-type-face"),
                ("struct", "font-lock-keyword-face"),
                ("main ::", "font-lock-function-name-face"),
                ("proc", "font-lock-keyword-face"),
                ("return", "font-lock-keyword-face"),
            ],
        ),
        (
            Lang::Glsl,
            "glsl",
            "#version 450\n// shader\nuniform mat4 mvp;\nvoid main() { gl_Position = vec4(1.0); }\n",
            &[
                ("#version", "font-lock-preprocessor-face"),
                ("// shader", "font-lock-comment-face"),
                ("uniform", "font-lock-keyword-face"),
                ("mat4", "font-lock-type-face"),
                ("main", "font-lock-function-name-face"),
                ("gl_Position", "font-lock-builtin-face"),
            ],
        ),
        (
            Lang::Wgsl,
            "wgsl",
            "// shader\nstruct Vertex { @location(0) pos: vec3<f32> }\n@vertex fn vs_main(v: Vertex) -> @builtin(position) vec4<f32> { return vec4(v.pos, 1.0); }\n",
            &[
                ("// shader", "font-lock-comment-face"),
                ("struct", "font-lock-keyword-face"),
                ("Vertex", "font-lock-type-face"),
                ("@vertex", "font-lock-preprocessor-face"),
                ("vs_main", "font-lock-function-name-face"),
                ("return", "font-lock-keyword-face"),
            ],
        ),
        (
            Lang::Cue,
            "cue",
            "// schema\npackage cfg\n#Server: {\n\thost: string | *\"localhost\"\n\tport: int & >0\n}\n",
            &[
                ("// schema", "font-lock-comment-face"),
                ("package", "font-lock-keyword-face"),
                ("#Server", "font-lock-type-face"),
                ("host", "font-lock-property-name-face"),
                ("string", "font-lock-type-face"),
                ("\"localhost\"", "font-lock-string-face"),
            ],
        ),
        (
            Lang::Rego,
            "rego",
            "# policy\npackage authz\ndefault allow := false\nallow if {\n\tinput.user == \"admin\"\n}\n",
            &[
                ("# policy", "font-lock-comment-face"),
                ("package", "font-lock-keyword-face"),
                ("default", "font-lock-keyword-face"),
                ("allow :=", "font-lock-function-name-face"),
                ("false", "font-lock-constant-face"),
                ("if", "font-lock-keyword-face"),
                ("\"admin\"", "font-lock-string-face"),
            ],
        ),
    ];

    for &(lang, fence, src, checks) in cases {
        let fenced = format!("Intro\n\n```{fence}\n{src}```\n");
        for (mode, code) in [(lang, src), (Lang::Markdown, fenced.as_str())] {
            let faces = noel_faces(mode, code);
            for &(needle, want) in checks {
                assert_eq!(
                    face_at(code, &faces, needle),
                    Some(want),
                    "{mode:?} {needle:?} in {code}"
                );
            }
        }
    }
}
