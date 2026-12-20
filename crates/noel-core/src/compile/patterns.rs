//! Messages in compilation output (design §18).
//!
//! A [`Parser`] reads output a line at a time and finds what the oracle Emacs's
//! `compilation-mode` finds there: error messages with their file, line and
//! column, `make`'s directory changes, and the faces each line shows. Its
//! rules are those of Emacs's `compilation-error-regexp-alist` that match
//! the output of the author's tools (`gnu`, `gmake`, `gcc-include`,
//! `gcc-nested-notes`, `clang-include`, `bash`, `gcov-called-line`,
//! `rust`, `rust-panic`, `ruff`, the `ansible-*` rules,
//! `typescript-tsc-plain` and `typescript-tsc-pretty`), plus noel's own rules
//! for `go-test`, `scala3`, `sbt`, `dart-analyze`, and `nix`. They are written
//! from Emacs's behavior and checked against it by the fixtures in
//! `tests/compile/`, recorded by `just compile-oracle`. Emacs's other rules,
//! for other tools, are left out.
//!
//! `rust`, `ruff` and `gcc-nested-notes` match two lines, a message's
//! header and the location under it, as one message. As the parser reads a
//! line at a time, it finds them on the second line, and revises the first
//! ([`Line::revise`]).
//!
//! Positions are byte offsets in the line. Line and column numbers are kept
//! as the tool wrote them; [`Message`] says how Emacs uses them.

use std::ops::Range;

use smallvec::SmallVec;

/// How serious a message is. Emacs numbers these 2, 1 and 0 (a message's
/// TYPE); `next-error` skips messages below `compilation-skip-threshold`,
/// which is 1, so it skips info messages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Info,
    Warning,
    /// Anything a rule doesn't say is less.
    #[default]
    Error,
}

impl Severity {
    /// Emacs's number for the severity: 2 for an error, 1 for a warning and
    /// 0 for info.
    pub fn level(self) -> u8 {
        match self {
            Severity::Info => 0,
            Severity::Warning => 1,
            Severity::Error => 2,
        }
    }

    /// The face of a message's file name.
    pub fn face(self) -> &'static str {
        match self {
            Severity::Info => "compilation-info",
            Severity::Warning => "compilation-warning",
            Severity::Error => "compilation-error",
        }
    }
}

/// An error message: where it points and how serious it is.
///
/// Emacs keeps the numbers as written and converts them only when jumping
/// to the message. Columns are 1-based (`compilation-first-column`) and
/// count screen columns with a tab stop every 8 columns
/// (`compilation-error-screen-columns`), except in Go buffers, where
/// go-mode makes them count characters. A message without a column goes to
/// the first non-blank character of its line, and one without a line goes
/// to line 1. An end column here is as written, inclusive; Emacs stores it
/// plus one. With an end line but no end column, the end is the end of that
/// line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// The rule that matched, by its Emacs name (`gnu`, `rustc`), or
    /// `go-test` for noel's own.
    pub rule: &'static str,
    pub severity: Severity,
    /// The part of the line that links to the location, where Emacs puts
    /// the `compilation-message` property.
    pub range: Range<usize>,
    /// The file name as written. A message whose rule names no file
    /// (`rustc-refs`) is in the previous message's file; `None` if there is
    /// none, Emacs's `*unknown*`.
    pub file: Option<String>,
    /// The directory a relative `file` is in, as `make` wrote it in an
    /// Entering directory message, or `None`. Emacs looks for the file there
    /// first, then in the directories entered before it.
    pub dir: Option<String>,
    pub line: Option<usize>,
    pub column: Option<usize>,
    pub end_line: Option<usize>,
    pub end_column: Option<usize>,
    /// The message began on an earlier line, which [`Line::revise`] gives
    /// it to: this is the rest of the one message, not another.
    pub continues: bool,
}

/// The faces and message an earlier line gets once a rule matching two
/// lines finds its second: the line `back` lines before this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    pub back: usize,
    /// The message's start, on that line, the rest of it being the
    /// continuing message on this one.
    pub message: Message,
    /// All of that line's faces, which replace those it had.
    pub spans: Vec<(Range<usize>, FaceList)>,
}

/// A `make` message that it entered or left a directory, such as
/// `make[1]: Entering directory '/src/lib'`. Relative file names after an
/// Entering message are in its directory, until the matching Leaving one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directory {
    /// Entering rather than leaving.
    pub enter: bool,
    /// The directory, as written.
    pub dir: String,
    /// Where the directory name is in the line.
    pub range: Range<usize>,
}

/// Faces of a run of text, the first taking precedence where they differ,
/// as in an Emacs face list.
pub type FaceList = SmallVec<[&'static str; 2]>;

/// What compilation mode finds in one line of output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// The messages, in order. There is rarely more than one.
    pub messages: Vec<Message>,
    pub directory: Option<Directory>,
    /// The faces of the line, as sorted runs that don't overlap. Text not
    /// in a run has no face.
    pub spans: Vec<(Range<usize>, FaceList)>,
    /// What an earlier line becomes, with the start of a message this line
    /// ends.
    pub revise: Option<Revision>,
}

/// Reads compilation output a line at a time. It keeps what Emacs knows
/// from earlier lines: the directories `make` has entered, the previous
/// message's file, and the last line that wasn't empty, with the empty
/// ones after it, for the rules that match two lines.
#[derive(Clone, Debug, Default)]
pub struct Parser {
    dirs: Vec<String>,
    last_file: Option<(Option<String>, Option<String>)>,
    prev: Option<(String, Paint)>,
    blanks: usize,
}

impl Parser {
    pub fn new() -> Parser {
        Parser::default()
    }

    /// The directories `make` is in, innermost last.
    pub fn directories(&self) -> &[String] {
        &self.dirs
    }

    /// Parses the next line of output, without its newline.
    pub fn line(&mut self, text: &str) -> Line {
        let mut paint = Paint::default();
        // A message without a file is in the file of the one before it,
        // on an earlier line.
        let prev_file = self.last_file.clone().unwrap_or_default();
        // Directory messages are found before error messages, which can't
        // overlap them.
        let directory = directory_change(text);
        let mut claimed: Vec<Range<usize>> = Vec::new();
        if let Some(d) = &directory {
            let face = if d.enter {
                "font-lock-function-name-face"
            } else {
                "font-lock-builtin-face"
            };
            paint.put(d.range.clone(), face);
            claimed.push(d.range.clone());
            if d.enter {
                self.dirs.push(d.dir.clone());
            } else {
                self.dirs.pop();
            }
            // A directory message is a message without a file.
            self.last_file = Some((None, None));
        }

        let mut messages = Vec::new();
        let mut revise = None;
        for &(rule, finder) in RULES {
            let mut from = 0;
            while from <= text.len() {
                let (hit, head) = match finder {
                    Rule::Plain(f) => (f(text, from), None),
                    Rule::Next(f) => match &self.prev {
                        Some((prev, _)) if from == 0 && revise.is_none() => {
                            match f(prev, self.blanks, text) {
                                Some((hit, head)) => (Some(hit), Some(head)),
                                None => (None, None),
                            }
                        }
                        _ => (None, None),
                    },
                };
                let Some(hit) = hit else { break };
                // Rules are tried in order, and a match that overlaps an
                // earlier one's message is dropped.
                from = hit.whole.end.max(from + 1);
                if claimed
                    .iter()
                    .any(|r| r.start < hit.whole.end && hit.whole.start < r.end)
                {
                    continue;
                }
                let (file, dir) = match &hit.file {
                    _ if hit.unknown_file => (None, None),
                    Some(r) => {
                        let file = text[r.clone()].to_string();
                        let dir = if is_absolute(&file) {
                            None
                        } else {
                            self.dirs.last().cloned()
                        };
                        (Some(file), dir)
                    }
                    None => prev_file.clone(),
                };
                if hit.file.is_some() && is_shell(file.as_deref(), dir.as_deref()) {
                    continue;
                }
                claimed.push(hit.link.clone());
                if let Some(r) = &hit.file {
                    paint.put(r.clone(), hit.severity.face());
                }
                for (r, face) in [
                    (&hit.line, "compilation-line-number"),
                    (&hit.end_line, "compilation-line-number"),
                    (&hit.col, "compilation-column-number"),
                    (&hit.end_col, "compilation-column-number"),
                ] {
                    if let Some(r) = r {
                        paint.put(r.clone(), face);
                    }
                }
                for (r, face) in &hit.extra {
                    paint.put(r.clone(), face);
                }
                // `compilation-message-face`.
                paint.append(hit.link.clone(), "underline");
                let num = |r: &Option<Range<usize>>| r.as_ref().map(|r| number(&text[r.clone()]));
                let message = Message {
                    rule,
                    severity: hit.severity,
                    range: hit.link.clone(),
                    file,
                    dir,
                    line: num(&hit.line),
                    column: num(&hit.col),
                    end_line: num(&hit.end_line),
                    end_column: num(&hit.end_col),
                    continues: head.is_some(),
                };
                if let (Some(head), Some((prev, prev_paint))) = (head, &self.prev) {
                    // The message starts on the earlier line, all of which
                    // it covers, in its faces over the ones there.
                    let mut paint = prev_paint.clone();
                    for (r, face) in &head.faces {
                        paint.put(r.clone(), face);
                    }
                    paint.append(0..prev.len(), "underline");
                    revise = Some(Revision {
                        back: self.blanks + 1,
                        message: Message {
                            range: 0..prev.len(),
                            continues: false,
                            ..message.clone()
                        },
                        spans: paint.runs(),
                    });
                }
                messages.push(message);
            }
        }
        // Rules run one after another over the whole line, so messages
        // come out in rule order; put them in line order.
        messages.sort_by_key(|m| m.range.start);
        if let Some(m) = messages.last() {
            self.last_file = Some((m.file.clone(), m.dir.clone()));
        }

        if keywords(text, &mut paint) {
            // The footer `M-x compile` writes is never a message.
            messages.clear();
            revise = None;
        }
        let spans = paint.runs();
        if text.is_empty() {
            self.blanks += 1;
        } else {
            self.prev = Some((text.to_string(), paint));
            self.blanks = 0;
        }
        Line {
            messages,
            directory,
            spans,
            revise,
        }
    }
}

/// A line of `go test` output that says which package the test messages
/// before it are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoTestLine<'a> {
    /// A package's result: `ok  \tPKG\t0.01s`, `FAIL\tPKG\t0.01s`, `FAIL\tPKG
    /// [build failed]` or `?   \tPKG\t[no test files]`. `go test` prints a
    /// package's output when the package is done, so the `go-test` messages
    /// since the previous result line are about this package, and their
    /// files are in its directory (design §18). `passed` is `None` for a
    /// package without tests.
    Package { path: &'a str, passed: Option<bool> },
    /// `--- FAIL: TestName (0.00s)`, indented for a subtest.
    Fail { test: &'a str },
}

/// Recognizes the `go test` lines that place test messages.
pub fn go_test_line(line: &str) -> Option<GoTestLine<'_>> {
    for (prefix, passed) in [
        ("ok  \t", Some(true)),
        ("FAIL\t", Some(false)),
        ("?   \t", None),
    ] {
        if let Some(rest) = line.strip_prefix(prefix) {
            let path = &rest[..rest.find(['\t', ' ']).unwrap_or(rest.len())];
            return (!path.is_empty()).then_some(GoTestLine::Package { path, passed });
        }
    }
    let rest = line.trim_start_matches(' ').strip_prefix("--- FAIL: ")?;
    let test = &rest[..rest.find(' ').unwrap_or(rest.len())];
    (!test.is_empty()).then_some(GoTestLine::Fail { test })
}

/// One match of a rule: the whole match, the link, and the parts that
/// give the location.
#[derive(Clone, Debug, Default)]
struct Hit {
    whole: Range<usize>,
    link: Range<usize>,
    file: Option<Range<usize>>,
    line: Option<Range<usize>>,
    col: Option<Range<usize>>,
    end_line: Option<Range<usize>>,
    end_col: Option<Range<usize>>,
    severity: Severity,
    /// Other faces the rule gives parts of the match, in order.
    extra: SmallVec<[(Range<usize>, &'static str); 3]>,
    /// The rule names no file and isn't in the previous message's:
    /// Emacs's `*unknown*`.
    unknown_file: bool,
}

/// A rule finds its first match that starts at or after a position.
type Finder = fn(&str, usize) -> Option<Hit>;

/// The first line of a message a rule matches on two lines: where the
/// message is on it (all of it), and the faces it puts there.
struct Head {
    faces: SmallVec<[(Range<usize>, &'static str); 1]>,
}

/// A rule that matches two lines, given the last line that wasn't empty,
/// the empty lines since, and this line, which ends the message.
type NextFinder = fn(&str, usize, &str) -> Option<(Hit, Head)>;

#[derive(Clone, Copy)]
enum Rule {
    Plain(Finder),
    Next(NextFinder),
}

/// The rules in the order Emacs tries them. A match that overlaps an
/// earlier rule's message is dropped. rust-mode puts its rules first;
/// `typescript-tsc-pretty` comes before `gnu` here, though it is last in
/// Emacs, where `gnu` takes its lines and loses the column.
static RULES: &[(&str, Rule)] = &[
    ("ada", Rule::Plain(ada)),
    ("gradle-kotlin", Rule::Plain(gradle_kotlin)),
    ("gradle-kotlin-legacy", Rule::Plain(gradle_kotlin_legacy)),
    ("scala3", Rule::Plain(scala3)),
    ("sbt", Rule::Plain(sbt)),
    ("dart-analyze", Rule::Plain(dart_analyze)),
    ("nix", Rule::Plain(nix)),
    ("typst-header", Rule::Next(typst_header)),
    ("typst", Rule::Plain(typst)),
    ("gleam-header", Rule::Next(gleam_header)),
    ("gleam", Rule::Plain(gleam)),
    ("wgsl-header", Rule::Next(wgsl_header)),
    ("wgsl", Rule::Plain(wgsl)),
    ("odin", Rule::Plain(odin)),
    ("fish", Rule::Plain(fish)),
    ("nu", Rule::Plain(nu)),
    ("glslang", Rule::Plain(glslang)),
    ("cue", Rule::Plain(cue)),
    ("ocaml", Rule::Plain(ocaml)),
    ("clojure", Rule::Plain(clojure)),
    ("prisma", Rule::Plain(prisma)),
    ("sass", Rule::Plain(sass)),
    ("astro-check", Rule::Plain(astro_check)),
    ("ansible-fatal", Rule::Plain(ansible_fatal)),
    ("ansible-error", Rule::Plain(ansible_error)),
    ("ansible-warning", Rule::Plain(ansible_warning)),
    ("ansible-included", Rule::Plain(ansible_included)),
    ("ansible-origin", Rule::Plain(ansible_origin)),
    ("go-test", Rule::Plain(go_test)),
    ("bash", Rule::Plain(bash)),
    ("clang-include", Rule::Plain(clang_include)),
    ("gcc-include", Rule::Plain(gcc_include)),
    ("rust-panic", Rule::Plain(rust_panic)),
    ("rust", Rule::Next(rust)),
    ("ruff", Rule::Next(ruff)),
    ("gmake", Rule::Plain(gmake)),
    ("gcc-nested-notes", Rule::Next(gcc_nested_notes)),
    ("typescript-tsc-pretty", Rule::Plain(tsc_pretty)),
    ("gnu", Rule::Plain(gnu)),
    ("gcov-called-line", Rule::Plain(gcov_called_line)),
    ("typescript-tsc-plain", Rule::Plain(tsc_plain)),
];

fn digits(b: &[u8], i: usize) -> usize {
    let mut j = i;
    while j < b.len() && b[j].is_ascii_digit() {
        j += 1;
    }
    j
}

/// A digit run starting at `i`, if there is one.
fn number_at(b: &[u8], i: usize) -> Option<Range<usize>> {
    let j = digits(b, i);
    (j > i).then_some(i..j)
}

fn number(s: &str) -> usize {
    s.bytes().fold(0usize, |n, d| {
        n.saturating_mul(10).saturating_add((d - b'0') as usize)
    })
}

fn char_at(t: &str, i: usize) -> Option<char> {
    t.get(i..)?.chars().next()
}

fn is_absolute(file: &str) -> bool {
    file.starts_with('/') || file == "~" || file.starts_with("~/")
}

/// Whether a message's file is a shell (`/bin/sh: 1: foo: not found`),
/// which Emacs's `compilation-transform-file-match-alist` drops. A relative
/// name counts as in its directory, if it has one.
fn is_shell(file: Option<&str>, dir: Option<&str>) -> bool {
    let Some(file) = file else { return false };
    let full = match dir {
        Some(d) if !is_absolute(file) => format!("{}/{file}", d.trim_end_matches('/')),
        _ => file.to_string(),
    };
    let Some(i) = full.rfind("/bin/") else {
        return false;
    };
    let name = &full[i + 5..];
    name.ends_with("sh") && name.bytes().all(|c| c.is_ascii_lowercase())
}

/// `FILE:LINE:COL` with the longest file that leaves a line and column,
/// starting at `s`: the location in rust-mode's rules.
fn rust_location(t: &str, s: usize) -> Option<(Range<usize>, Range<usize>, Range<usize>)> {
    let b = t.as_bytes();
    let mut end = t.len();
    while let Some(i) = t.get(s..end)?.rfind(':') {
        let i = i + s;
        if i > s
            && let Some((line, col)) = colon_line_col(b, i)
        {
            return Some((s..i, line, col));
        }
        end = i;
    }
    None
}

/// `:LINE:COL` at `i`.
fn colon_line_col(b: &[u8], i: usize) -> Option<(Range<usize>, Range<usize>)> {
    let line = number_at(b, i + 1)?;
    if b.get(line.end) != Some(&b':') {
        return None;
    }
    let col = number_at(b, line.end + 1)?;
    Some((line, col))
}

/// `ada`: ` at FILE:LINE` ending a line, where FILE has no blank, from
/// `warning: ` before it if there is one, which makes it a warning. It
/// takes the frames of a Rust backtrace, `   at ./src/main.rs:8:5`, with
/// `./src/main.rs:8` as the file and 5 as the line.
fn ada(t: &str, from: usize) -> Option<Hit> {
    let b = t.as_bytes();
    let colon = t.rfind(':')?;
    let line = colon + 1..t.len();
    if line.is_empty() || !b[line.clone()].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let file_start = t[..colon].rfind(' ').map(|i| i + 1)?;
    if file_start >= colon || file_start < from + 4 || &t[file_start - 4..file_start] != " at " {
        return None;
    }
    let at = file_start - 4;
    let (start, severity) = match t[from..at].find("warning: ") {
        Some(w) => (from + w, Severity::Warning),
        None => (at, Severity::Error),
    };
    Some(Hit {
        whole: start..t.len(),
        link: start..t.len(),
        file: Some(file_start..colon),
        line: Some(line),
        severity,
        ..Hit::default()
    })
}

/// `gradle-kotlin` (Kotlin 1.8+): `e: file:///path/Foo.kt:12:5 message`
/// (with `w:` warning, `i:`/`v:` info, `e:` error).
fn gradle_kotlin(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let b = t.as_bytes();
    let severity = match b.first()? {
        b'w' => Severity::Warning,
        b'i' | b'v' => Severity::Info,
        b'e' => Severity::Error,
        _ => return None,
    };
    if !t[1..].starts_with(": file://") {
        return None;
    }
    let file_start = 10;
    let file_end = gradle_kotlin_file_end(t, file_start)?;
    let (line, col) = colon_line_col(b, file_end)?;
    if b.get(col.end) != Some(&b' ') {
        return None;
    }
    let end = col.end + 1;
    Some(Hit {
        whole: 0..end,
        link: 0..end,
        file: Some(file_start..file_end),
        line: Some(line),
        col: Some(col),
        severity,
        ..Hit::default()
    })
}

/// `gradle-kotlin-legacy` (before Kotlin 1.8):
/// `e: /path/Foo.kt: (12, 5): message`.
fn gradle_kotlin_legacy(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let b = t.as_bytes();
    let severity = match b.first()? {
        b'w' => Severity::Warning,
        b'i' | b'v' => Severity::Info,
        b'e' => Severity::Error,
        _ => return None,
    };
    if !t[1..].starts_with(": ") {
        return None;
    }
    let file_start = 3;
    let file_end = gradle_kotlin_file_end(t, file_start)?;
    if !t[file_end..].starts_with(": (") {
        return None;
    }
    let line = number_at(b, file_end + 3)?;
    if !t[line.end..].starts_with(", ") {
        return None;
    }
    let col = number_at(b, line.end + 2)?;
    if !t[col.end..].starts_with("): ") {
        return None;
    }
    let end = col.end + 3;
    Some(Hit {
        whole: 0..end,
        link: 0..end,
        file: Some(file_start..file_end),
        line: Some(line),
        col: Some(col),
        severity,
        ..Hit::default()
    })
}

/// End of the file group in `gradle-kotlin` and `gradle-kotlin-legacy`:
/// an optional Windows drive prefix (`C:`) followed by one or more
/// characters other than `:` or `\n`.
fn gradle_kotlin_file_end(t: &str, start: usize) -> Option<usize> {
    let b = t.as_bytes();
    let mut i = start;
    if b.get(i).is_some_and(u8::is_ascii_alphabetic) && b.get(i + 1) == Some(&b':') {
        i += 2;
    }
    let body = i;
    while i < b.len() && b[i] != b':' && b[i] != b'\n' {
        i += 1;
    }
    (i > body).then_some(i)
}

/// Optional sbt level prefix (`[error] `, `[warn] `, `[info] `).
fn sbt_prefix(t: &str) -> Option<(usize, Severity)> {
    if t.starts_with("[error] ") {
        Some((8, Severity::Error))
    } else if t.starts_with("[warn] ") {
        Some((7, Severity::Warning))
    } else if t.starts_with("[info] ") {
        Some((7, Severity::Info))
    } else {
        None
    }
}

/// noel's `scala3`: Scala 3 `scalac` / `scala-cli` (and sbt-prefixed) header:
/// `-- [E006] Not Found Error: src/Main.scala:12:5 -----` or
/// `[warn] -- Warning: src/Main.scala:4:12 -----`.
fn scala3(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let mut i = sbt_prefix(t).map_or(0, |(len, _)| len);
    if !t[i..].starts_with("-- ") {
        return None;
    }
    i += 3;
    let sep = t[i..].find(": ")?;
    let header = &t[i..i + sep];
    let severity = if header.ends_with("Warning") {
        Severity::Warning
    } else if header.ends_with("Error") {
        Severity::Error
    } else {
        return None;
    };
    let file_start = i + sep + 2;
    let file_end = gradle_kotlin_file_end(t, file_start)?;
    if t[file_start..file_end].contains([' ', '\t']) {
        return None;
    }
    let b = t.as_bytes();
    let line = number_at(b, file_end + 1)?;
    let (col, end) = if b.get(line.end) == Some(&b':')
        && let Some(c) = number_at(b, line.end + 1)
    {
        let e = c.end;
        (Some(c), e)
    } else {
        (None, line.end)
    };
    let tail = &t[end..];
    if !tail.is_empty() && !tail.starts_with(" -") {
        return None;
    }
    Some(Hit {
        whole: 0..end,
        link: file_start..end,
        file: Some(file_start..file_end),
        line: Some(line),
        col,
        severity,
        ..Hit::default()
    })
}

/// noel's `sbt`: `[error] /src/Main.scala:12:5: message` or
/// `[warn] /src/Main.scala:4: message`.
fn sbt(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let (file_start, severity) = sbt_prefix(t)?;
    let file_end = gradle_kotlin_file_end(t, file_start)?;
    let file = &t[file_start..file_end];
    if file.contains([' ', '\t']) || !file.contains('.') {
        return None;
    }
    let b = t.as_bytes();
    let line = number_at(b, file_end + 1)?;
    let (col, after) = if b.get(line.end) == Some(&b':')
        && let Some(c) = number_at(b, line.end + 1)
    {
        let e = c.end;
        (Some(c), e)
    } else {
        (None, line.end)
    };
    if b.get(after) != Some(&b':') || !matches!(b.get(after + 1), None | Some(b' ')) {
        return None;
    }
    let end = after + 1;
    Some(Hit {
        whole: 0..end,
        link: 0..end,
        file: Some(file_start..file_end),
        line: Some(line),
        col,
        severity,
        ..Hit::default()
    })
}

/// noel's `dart-analyze`: Dart 3 bullet format
/// (`  error • message • lib/main.dart:12:5 • code`) and dash format
/// (`  error - lib/main.dart:12:5 - message - code`).
fn dart_analyze(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let s = t.len() - t.trim_start_matches(' ').len();
    let rest = &t[s..];
    let (level_len, severity) = if rest.starts_with("error") {
        (5, Severity::Error)
    } else if rest.starts_with("warning") {
        (7, Severity::Warning)
    } else if rest.starts_with("info") {
        (4, Severity::Info)
    } else {
        return None;
    };
    let after_level = s + level_len;
    let (file_start, sep) = if let Some(after_bullet) = t[after_level..].strip_prefix(" • ") {
        let msg_end = after_bullet.find(" • ")?;
        (after_level + " • ".len() + msg_end + " • ".len(), " • ")
    } else if t[after_level..].starts_with(" - ") {
        (after_level + 3, " - ")
    } else {
        return None;
    };
    let file_end = gradle_kotlin_file_end(t, file_start)?;
    let file = &t[file_start..file_end];
    if file.contains([' ', '\t']) || !file.ends_with(".dart") {
        return None;
    }
    let (line, col) = colon_line_col(t.as_bytes(), file_end)?;
    let tail = &t[col.end..];
    if !tail.is_empty() && !tail.starts_with(sep) {
        return None;
    }
    Some(Hit {
        whole: s..col.end,
        link: file_start..col.end,
        file: Some(file_start..file_end),
        line: Some(line),
        col: Some(col),
        severity,
        ..Hit::default()
    })
}

/// noel's `nix`: Nix 2.x diagnostic location lines such as
/// `       at /src/flake.nix:12:5:`.
fn nix(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let s = t.len() - t.trim_start_matches(' ').len();
    if s == 0 || !t[s..].starts_with("at ") {
        return None;
    }
    let file_start = s + 3;
    let file_end = gradle_kotlin_file_end(t, file_start)?;
    let file = &t[file_start..file_end];
    if file.contains([' ', '\t']) || !file.ends_with(".nix") {
        return None;
    }
    let b = t.as_bytes();
    let line = number_at(b, file_end + 1)?;
    let (col, mut end) = if b.get(line.end) == Some(&b':')
        && let Some(c) = number_at(b, line.end + 1)
    {
        let e = c.end;
        (Some(c), e)
    } else {
        (None, line.end)
    };
    if b.get(end) == Some(&b':') {
        end += 1;
    }
    if end != t.len() {
        return None;
    }
    Some(Hit {
        whole: s..end,
        link: file_start..end,
        file: Some(file_start..file_end),
        line: Some(line),
        col,
        severity: Severity::Error,
        ..Hit::default()
    })
}

struct BoxLoc {
    start: usize,
    file: Range<usize>,
    line: Range<usize>,
    col: Option<Range<usize>>,
    end: usize,
}

/// Shared matcher for box-drawn `  ┌─ path/to/file.<ext>:LINE:COL` location lines
/// (used by Typst and Gleam).
fn box_location(t: &str, ext: &str) -> Option<BoxLoc> {
    let start = t.len() - t.trim_start_matches(' ').len();
    let rest = t[start..].strip_prefix("┌─ ")?;
    let file_start = start + "┌─ ".len();
    let file_end = gradle_kotlin_file_end(t, file_start)?;
    let file = &t[file_start..file_end];
    if file.contains([' ', '\t']) || !file.ends_with(ext) {
        return None;
    }
    let b = t.as_bytes();
    let line = number_at(b, file_end + 1)?;
    let (col, end) = if b.get(line.end) == Some(&b':')
        && let Some(c) = number_at(b, line.end + 1)
    {
        let e = c.end;
        (Some(c), e)
    } else {
        (None, line.end)
    };
    if end != t.len() || rest.is_empty() {
        return None;
    }
    Some(BoxLoc {
        start,
        file: file_start..file_end,
        line,
        col,
        end,
    })
}

fn box_header(prev: &str, blanks: usize, t: &str, ext: &str) -> Option<(Hit, Head)> {
    if blanks > 0 {
        return None;
    }
    let (severity, prefix_len) = if prev.starts_with("error:") {
        (Severity::Error, 5)
    } else if prev.starts_with("warning:") {
        (Severity::Warning, 7)
    } else {
        return None;
    };
    let loc = box_location(t, ext)?;
    let mut faces = SmallVec::new();
    faces.push((0..prefix_len, severity.face()));
    Some((
        Hit {
            whole: loc.start..loc.end,
            link: loc.file.start..loc.end,
            file: Some(loc.file),
            line: Some(loc.line),
            col: loc.col,
            severity,
            ..Hit::default()
        },
        Head { faces },
    ))
}

/// noel's `typst-header`: `error: ...` or `warning: ...` followed by
/// `  ┌─ file.typ:12:5`.
fn typst_header(prev: &str, blanks: usize, t: &str) -> Option<(Hit, Head)> {
    box_header(prev, blanks, t, ".typ")
}

/// noel's `typst`: standalone `  ┌─ file.typ:12:5` secondary spans.
fn typst(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let loc = box_location(t, ".typ")?;
    Some(Hit {
        whole: loc.start..loc.end,
        link: loc.file.start..loc.end,
        file: Some(loc.file),
        line: Some(loc.line),
        col: loc.col,
        severity: Severity::Error,
        ..Hit::default()
    })
}

/// noel's `gleam-header`: `error: ...` or `warning: ...` followed by
/// `  ┌─ src/main.gleam:12:5`.
fn gleam_header(prev: &str, blanks: usize, t: &str) -> Option<(Hit, Head)> {
    box_header(prev, blanks, t, ".gleam")
}

/// noel's `gleam`: standalone `  ┌─ src/main.gleam:12:5` spans.
fn gleam(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let loc = box_location(t, ".gleam")?;
    Some(Hit {
        whole: loc.start..loc.end,
        link: loc.file.start..loc.end,
        file: Some(loc.file),
        line: Some(loc.line),
        col: loc.col,
        severity: Severity::Error,
        ..Hit::default()
    })
}

/// noel's `wgsl-header`: `error: ...` or `warning: ...` followed by
/// `  ┌─ shader.wgsl:12:5` (naga / wgpu).
fn wgsl_header(prev: &str, blanks: usize, t: &str) -> Option<(Hit, Head)> {
    box_header(prev, blanks, t, ".wgsl")
}

/// noel's `wgsl`: standalone `  ┌─ shader.wgsl:12:5` spans.
fn wgsl(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let loc = box_location(t, ".wgsl")?;
    Some(Hit {
        whole: loc.start..loc.end,
        link: loc.file.start..loc.end,
        file: Some(loc.file),
        line: Some(loc.line),
        col: loc.col,
        severity: Severity::Error,
        ..Hit::default()
    })
}

/// noel's `odin`: `src/main.odin(12:5) Error: ...` or `Warning: ...`.
fn odin(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let open = t.find('(')?;
    let file = &t[..open];
    if file.is_empty() || file.contains([' ', '\t']) || !file.ends_with(".odin") {
        return None;
    }
    let b = t.as_bytes();
    let line = number_at(b, open + 1)?;
    if b.get(line.end) != Some(&b':') {
        return None;
    }
    let col = number_at(b, line.end + 1)?;
    if b.get(col.end) != Some(&b')') {
        return None;
    }
    let after = &t[col.end + 1..];
    let rest = after.strip_prefix(' ')?;
    let severity = if rest.starts_with("Error:") || rest.starts_with("Syntax Error:") {
        Severity::Error
    } else if rest.starts_with("Warning:") {
        Severity::Warning
    } else {
        return None;
    };
    let end = col.end + 1;
    Some(Hit {
        whole: 0..end,
        link: 0..end,
        file: Some(0..open),
        line: Some(line),
        col: Some(col),
        severity,
        ..Hit::default()
    })
}

/// noel's `fish`: `config.fish (line 12): Expected end`.
fn fish(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let marker = " (line ";
    let idx = t.find(marker)?;
    let file = &t[..idx];
    if file.is_empty() || file.contains([' ', '\t']) || !file.ends_with(".fish") {
        return None;
    }
    let line = number_at(t.as_bytes(), idx + marker.len())?;
    if !t[line.end..].starts_with("):") {
        return None;
    }
    let end = line.end + 2;
    Some(Hit {
        whole: 0..end,
        link: 0..end,
        file: Some(0..idx),
        line: Some(line),
        severity: Severity::Error,
        ..Hit::default()
    })
}

/// noel's `nu`: Nushell miette location lines ` ╭─[env.nu:12:5]`.
fn nu(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let marker = "╭─[";
    let start = t.find(marker)?;
    if !t[..start].bytes().all(|b| b == b' ') {
        return None;
    }
    let file_start = start + marker.len();
    let file_end = gradle_kotlin_file_end(t, file_start)?;
    let file = &t[file_start..file_end];
    if file.contains([' ', '\t']) || !file.ends_with(".nu") {
        return None;
    }
    let b = t.as_bytes();
    let line = number_at(b, file_end + 1)?;
    let (col, end_pos) = if b.get(line.end) == Some(&b':')
        && let Some(c) = number_at(b, line.end + 1)
    {
        let e = c.end;
        (Some(c), e)
    } else {
        (None, line.end)
    };
    if t[end_pos..].strip_prefix(']') != Some("") {
        return None;
    }
    Some(Hit {
        whole: start..end_pos + 1,
        link: file_start..end_pos,
        file: Some(file_start..file_end),
        line: Some(line),
        col,
        severity: Severity::Error,
        ..Hit::default()
    })
}

/// noel's `glslang`: `ERROR: shader.frag:12: ...` or `WARNING: shader.frag:4: ...`.
fn glslang(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let (severity, rest) = if let Some(r) = t.strip_prefix("ERROR: ") {
        (Severity::Error, r)
    } else {
        (Severity::Warning, t.strip_prefix("WARNING: ")?)
    };
    let file_start = t.len() - rest.len();
    let file_end = gradle_kotlin_file_end(t, file_start)?;
    let file = &t[file_start..file_end];
    if file.contains([' ', '\t'])
        || !(file.ends_with(".glsl")
            || file.ends_with(".vert")
            || file.ends_with(".frag")
            || file.ends_with(".geom")
            || file.ends_with(".tesc")
            || file.ends_with(".tese")
            || file.ends_with(".comp"))
    {
        return None;
    }
    let line = number_at(t.as_bytes(), file_end + 1)?;
    if !t[line.end..].starts_with(':') {
        return None;
    }
    let end = line.end + 1;
    Some(Hit {
        whole: 0..end,
        link: file_start..end,
        file: Some(file_start..file_end),
        line: Some(line),
        severity,
        ..Hit::default()
    })
}

/// noel's `cue`: `    ./schema.cue:12:5` indented location lines from `cue vet`/`eval`.
fn cue(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let s = t.len() - t.trim_start_matches(' ').len();
    if s == 0 {
        return None;
    }
    let file_end = gradle_kotlin_file_end(t, s)?;
    let file = &t[s..file_end];
    if file.contains([' ', '\t']) || !file.ends_with(".cue") {
        return None;
    }
    let b = t.as_bytes();
    let line = number_at(b, file_end + 1)?;
    let (col, end) = if b.get(line.end) == Some(&b':')
        && let Some(c) = number_at(b, line.end + 1)
    {
        let e = c.end;
        (Some(c), e)
    } else {
        (None, line.end)
    };
    if end != t.len() {
        return None;
    }
    Some(Hit {
        whole: s..end,
        link: s..end,
        file: Some(s..file_end),
        line: Some(line),
        col,
        severity: Severity::Error,
        ..Hit::default()
    })
}

/// noel's `ocaml`: `File "src/parser.ml", line 12, characters 4-10:` or
/// `File "src/parser.mli", lines 12-15, characters 4-10:`.
fn ocaml(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let s = t.len() - t.trim_start_matches([' ', '\t']).len();
    let rest = t[s..].strip_prefix("File \"")?;
    let file_start = s + "File \"".len();
    let close_quote = rest.find('"')?;
    let file_end = file_start + close_quote;
    let file = &t[file_start..file_end];
    if file.is_empty() || file.contains(['\n', '\t']) {
        return None;
    }
    let after_quote = &t[file_end + 1..];
    let after_line_kw = after_quote
        .strip_prefix(", line ")
        .or_else(|| after_quote.strip_prefix(", lines "))?;
    let line_start = t.len() - after_line_kw.len();
    let b = t.as_bytes();
    let line = number_at(b, line_start)?;
    let (end_line, after_lines) = if b.get(line.end) == Some(&b'-')
        && let Some(el) = number_at(b, line.end + 1)
    {
        let next = el.end;
        (Some(el), next)
    } else {
        (None, line.end)
    };
    let rest_chars = &t[after_lines..];
    let after_char_kw = rest_chars
        .strip_prefix(", characters ")
        .or_else(|| rest_chars.strip_prefix(", character "))?;
    let col_start = t.len() - after_char_kw.len();
    let col = number_at(b, col_start)?;
    let (end_col, after_cols) = if b.get(col.end) == Some(&b'-')
        && let Some(ec) = number_at(b, col.end + 1)
    {
        let next = ec.end;
        (Some(ec), next)
    } else {
        (None, col.end)
    };
    if !t[after_cols..].starts_with(':') {
        return None;
    }
    let end = after_cols + 1;
    let severity = if t[end..].trim_start().starts_with("Warning") {
        Severity::Warning
    } else {
        Severity::Error
    };
    Some(Hit {
        whole: s..end,
        link: file_start..end,
        file: Some(file_start..file_end),
        line: Some(line),
        col: Some(col),
        end_line,
        end_col,
        severity,
        ..Hit::default()
    })
}

/// noel's `clojure`: Clojure compiler/runtime error locations such as
/// `Syntax error compiling at (src/demo/core.clj:12:5).` or
/// `Execution error (...) at demo.core/f (src/demo/core.clj:12).`.
fn clojure(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let open = t.rfind('(')?;
    let inner = t[open + 1..]
        .strip_suffix(").")
        .or_else(|| t[open + 1..].strip_suffix(')'))?;
    let file_start = open + 1;
    let file_end = gradle_kotlin_file_end(t, file_start)?;
    let file = &t[file_start..file_end];
    if file.contains([' ', '\t', '(', ')'])
        || !(file.ends_with(".clj")
            || file.ends_with(".cljs")
            || file.ends_with(".cljc")
            || file.ends_with(".edn")
            || file.ends_with(".bb"))
    {
        return None;
    }
    let b = t.as_bytes();
    let line = number_at(b, file_end + 1)?;
    let (col, end_pos) = if b.get(line.end) == Some(&b':')
        && let Some(c) = number_at(b, line.end + 1)
    {
        let e = c.end;
        (Some(c), e)
    } else {
        (None, line.end)
    };
    if end_pos != file_start + inner.len() {
        return None;
    }
    let severity = if t.starts_with("WARNING:") || t.starts_with("Warning:") {
        Severity::Warning
    } else {
        Severity::Error
    };
    Some(Hit {
        whole: file_start..end_pos,
        link: file_start..end_pos,
        file: Some(file_start..file_end),
        line: Some(line),
        col,
        severity,
        ..Hit::default()
    })
}

/// noel's `prisma`: Prisma schema validation location lines such as
/// `  -->  prisma/schema.prisma:14`.
fn prisma(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let s = t.len() - t.trim_start_matches(' ').len();
    if s == 0 {
        return None;
    }
    let after = t[s..].strip_prefix("-->  ")?;
    let file_start = t.len() - after.len();
    let file_end = gradle_kotlin_file_end(t, file_start)?;
    let file = &t[file_start..file_end];
    if file.contains([' ', '\t']) || !file.ends_with(".prisma") {
        return None;
    }
    let b = t.as_bytes();
    let line = number_at(b, file_end + 1)?;
    let (col, end) = if b.get(line.end) == Some(&b':')
        && let Some(c) = number_at(b, line.end + 1)
    {
        let e = c.end;
        (Some(c), e)
    } else {
        (None, line.end)
    };
    if end != t.len() {
        return None;
    }
    Some(Hit {
        whole: s..end,
        link: file_start..end,
        file: Some(file_start..file_end),
        line: Some(line),
        col,
        severity: Severity::Error,
        ..Hit::default()
    })
}

/// noel's `sass`: Dart Sass stack/location lines such as
/// `  src/theme.scss 4:10  root stylesheet`.
fn sass(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let s = t.len() - t.trim_start_matches(' ').len();
    if s < 2 {
        return None;
    }
    let rest = &t[s..];
    let sp = rest.find(' ')?;
    let file_start = s;
    let file_end = s + sp;
    let file = &t[file_start..file_end];
    if !(file.ends_with(".scss") || file.ends_with(".sass")) {
        return None;
    }
    let b = t.as_bytes();
    let line = number_at(b, file_end + 1)?;
    if b.get(line.end) != Some(&b':') {
        return None;
    }
    let col = number_at(b, line.end + 1)?;
    if !t[col.end..].starts_with("  ") {
        return None;
    }
    Some(Hit {
        whole: s..col.end,
        link: file_start..col.end,
        file: Some(file_start..file_end),
        line: Some(line),
        col: Some(col),
        severity: Severity::Error,
        ..Hit::default()
    })
}

/// noel's `astro-check`: `src/pages/index.astro:12:5 - error ts(2322): ...`,
/// `warning ts(6133): ...`, or `hint ts(80001): ...`.
fn astro_check(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let file_end = gradle_kotlin_file_end(t, 0)?;
    let file = &t[..file_end];
    if file.contains([' ', '\t']) || !file.ends_with(".astro") {
        return None;
    }
    let (line, col) = colon_line_col(t.as_bytes(), file_end)?;
    let rest = t[col.end..].strip_prefix(" - ")?;
    let (severity, after_level) = if let Some(r) = rest.strip_prefix("error ") {
        (Severity::Error, r)
    } else if let Some(r) = rest.strip_prefix("warning ") {
        (Severity::Warning, r)
    } else {
        (Severity::Info, rest.strip_prefix("hint ")?)
    };
    let after_ts = after_level.strip_prefix("ts(")?;
    let num_end = digits(after_ts.as_bytes(), 0);
    if num_end == 0 || !after_ts[num_end..].starts_with("):") {
        return None;
    }
    let end = t.len() - after_ts.len() + num_end + 2;
    Some(Hit {
        whole: 0..end,
        link: 0..end,
        file: Some(0..file_end),
        line: Some(line),
        col: Some(col),
        severity,
        ..Hit::default()
    })
}

/// `ansible-fatal`: `fatal: [host]: FAILED! => {...}`, up to the last
/// `: FAILED!`, an error in no file.
fn ansible_fatal(t: &str, from: usize) -> Option<Hit> {
    if from > 0 || !t.starts_with("fatal: ") {
        return None;
    }
    let q = t.rfind(": FAILED!").filter(|&q| q >= 7)?;
    Some(no_file(0..q + 9, Severity::Error))
}

/// `ansible-error`: `[ERROR]:`.
fn ansible_error(t: &str, from: usize) -> Option<Hit> {
    (from == 0 && t.starts_with("[ERROR]:")).then(|| no_file(0..8, Severity::Error))
}

/// `ansible-warning`: `[WARNING]:` or `[DEPRECATION WARNING]:`.
fn ansible_warning(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    ["[WARNING]:", "[DEPRECATION WARNING]:"]
        .iter()
        .find(|w| t.starts_with(**w))
        .map(|w| no_file(0..w.len(), Severity::Warning))
}

/// A message in no file, all in its severity's face.
fn no_file(r: Range<usize>, severity: Severity) -> Hit {
    let mut extra = SmallVec::new();
    extra.push((r.clone(), severity.face()));
    Hit {
        whole: r.clone(),
        link: r,
        severity,
        extra,
        unknown_file: true,
        ..Hit::default()
    }
}

/// The run of non-blank characters at `s`.
fn word_at(t: &str, s: usize) -> Range<usize> {
    let n = t[s..]
        .find(|c: char| c.is_whitespace())
        .unwrap_or(t.len() - s);
    s..s + n
}

/// `ansible-included`: `included: FILE for host`, linking the file.
fn ansible_included(t: &str, from: usize) -> Option<Hit> {
    if from > 0 || !t.starts_with("included: ") {
        return None;
    }
    let file = word_at(t, 10);
    if file.is_empty() {
        return None;
    }
    Some(Hit {
        whole: 0..file.end,
        link: file.clone(),
        file: Some(file),
        severity: Severity::Info,
        ..Hit::default()
    })
}

/// `ansible-origin`: `Origin: FILE:LINE:COL`, linking the file, which is
/// as long as it can be.
fn ansible_origin(t: &str, from: usize) -> Option<Hit> {
    if from > 0 || !t.starts_with("Origin: ") {
        return None;
    }
    let word = word_at(t, 8);
    let b = t.as_bytes();
    let mut end = word.end;
    while let Some(i) = t[word.start..end].rfind(':').map(|i| i + word.start) {
        if i > word.start
            && let Some((line, col)) = colon_line_col(b, i)
        {
            return Some(Hit {
                whole: 0..col.end,
                link: word.start..i,
                file: Some(word.start..i),
                line: Some(line),
                col: Some(col),
                severity: Severity::Info,
                ..Hit::default()
            });
        }
        end = i;
    }
    None
}

/// `rust-panic`: `thread 'main' (1234) panicked at src/main.rs:2:5:`,
/// maybe indented by 4, with `panicked` in the error face.
fn rust_panic(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let s = if t.starts_with("    thread '") { 4 } else { 0 };
    let name = s + t[s..].strip_prefix("thread '").map(|_| 8)?;
    let b = t.as_bytes();
    let loc_end = t.len().checked_sub(1).filter(|&e| b[e] == b':')?;
    let mut search = t.len();
    while let Some(p) = t[name..search].rfind("panicked at ").map(|p| p + name) {
        search = p;
        let before = &t[name..p];
        // `NAME' ` or `NAME' (ID) `.
        let name_end = match before.strip_suffix(") ") {
            Some(rest) => {
                let open = rest.rfind("' (")?;
                let id = &rest[open + 3..];
                if id.is_empty() || !id.bytes().all(|c| c.is_ascii_digit()) {
                    before.strip_suffix("' ").map(|r| r.len())
                } else {
                    Some(open)
                }
            }
            None => before.strip_suffix("' ").map(|r| r.len()),
        };
        if name_end.is_none_or(|n| n == 0) {
            continue;
        }
        let at = p + 12;
        let Some((file, line, col)) = rust_location(&t[..loc_end], at) else {
            continue;
        };
        if col.end != loc_end || file.is_empty() {
            continue;
        }
        let mut extra = SmallVec::new();
        extra.push((p..p + 8, "compilation-error"));
        return Some(Hit {
            whole: 0..t.len(),
            link: 0..t.len(),
            file: Some(file),
            line: Some(line),
            col: Some(col),
            severity: Severity::Error,
            extra,
            ..Hit::default()
        });
    }
    None
}

/// `rust`: a rustc message's first line, `error[E0308]: ...`,
/// `warning: ...` or `note: ...`, with its location on the next, `  -->
/// src/lib.rs:9:18`. The word is in its severity's face.
fn rust(prev: &str, blanks: usize, t: &str) -> Option<(Hit, Head)> {
    if blanks > 0 {
        return None;
    }
    let (kw, severity) = [
        ("error", Severity::Error),
        ("warning", Severity::Warning),
        ("note", Severity::Info),
    ]
    .into_iter()
    .find(|(k, _)| prev.starts_with(k))?;
    let b = prev.as_bytes();
    let mut i = kw.len();
    if b.get(i) == Some(&b'[') {
        let mut j = i + 1;
        while j < b.len() && (b[j].is_ascii_digit() || b[j].is_ascii_uppercase()) {
            j += 1;
        }
        if j > i + 1 && b.get(j) == Some(&b']') {
            i = j + 1;
        }
    }
    if b.get(i) != Some(&b':') {
        return None;
    }
    let spaces = t.len() - t.trim_start_matches(' ').len();
    if spaces == 0 || !t[spaces..].starts_with("--> ") {
        return None;
    }
    let (file, line, col) = rust_location(t, spaces + 4)?;
    let mut faces = SmallVec::new();
    faces.push((0..kw.len(), severity.face()));
    Some((
        Hit {
            whole: 0..col.end,
            link: 0..col.end,
            file: Some(file),
            line: Some(line),
            col: Some(col),
            severity,
            ..Hit::default()
        },
        Head { faces },
    ))
}

/// `ruff`: a ruff message's first line, `F401 [*] ...` or
/// `invalid-syntax: ...`, with its location on the next, ending it,
/// ` --> pkg/app.py:1:8`. An error.
fn ruff(prev: &str, blanks: usize, t: &str) -> Option<(Hit, Head)> {
    if blanks > 0 {
        return None;
    }
    let b = prev.as_bytes();
    let upper = b.iter().take_while(|c| c.is_ascii_uppercase()).count();
    let digits = b[upper..].iter().take_while(|c| c.is_ascii_digit()).count();
    let code = if upper > 0 && digits > 0 {
        upper + digits
    } else {
        let name = b
            .iter()
            .take_while(|&&c| c.is_ascii_digit() || c.is_ascii_lowercase() || c == b'-')
            .count();
        if name == 0 || b.get(name) != Some(&b':') {
            return None;
        }
        name + 1
    };
    if b.get(code) != Some(&b' ')
        || b.get(code + 1).is_none_or(|&c| c == b' ')
        || b.len() < code + 3
    {
        return None;
    }
    let spaces = t.len() - t.trim_start_matches(' ').len();
    let s = spaces + t[spaces..].strip_prefix("--> ").map(|_| 4)?;
    let tb = t.as_bytes();
    let q = t.rfind(':')?;
    let p = t[..q].rfind(':')?;
    let nonzero_digits = |r: Range<usize>| {
        !r.is_empty() && tb[r.start] != b'0' && tb[r.clone()].iter().all(|c| c.is_ascii_digit())
    };
    if p <= s || !nonzero_digits(p + 1..q) || !nonzero_digits(q + 1..t.len()) {
        return None;
    }
    Some((
        Hit {
            whole: 0..t.len(),
            link: 0..t.len(),
            file: Some(s..p),
            line: Some(p + 1..q),
            col: Some(q + 1..t.len()),
            severity: Severity::Error,
            ..Hit::default()
        },
        Head {
            faces: SmallVec::new(),
        },
    ))
}

/// `gcc-nested-notes`: a bullet of GCC's nested diagnostics, `  • note`
/// (or `*`), indented by pairs of spaces, with its location on the next
/// line that isn't empty, two columns further in: `    demo.cc:13:6:`.
/// Info.
fn gcc_nested_notes(prev: &str, _blanks: usize, t: &str) -> Option<(Hit, Head)> {
    let indent = prev.len() - prev.trim_start_matches(' ').len();
    if indent < 2 || !indent.is_multiple_of(2) {
        return None;
    }
    let mut rest = prev[indent..].chars();
    if !matches!(rest.next(), Some('*' | '•')) || !rest.next().is_some_and(char::is_whitespace) {
        return None;
    }
    let s = indent + 2;
    if t.len() <= s || !t.as_bytes()[..s].iter().all(|&c| c == b' ') {
        return None;
    }
    let (file, line, col) = nested_note_location(t, s)?;
    Some((
        Hit {
            whole: 0..col.end + 1,
            link: 0..col.end + 1,
            file: Some(file),
            line: Some(line),
            col: Some(col),
            severity: Severity::Info,
            ..Hit::default()
        },
        Head {
            faces: SmallVec::new(),
        },
    ))
}

/// The shortest `FILE:LINE:COL:` at `s` whose file starts with no blank
/// or digit (or with digits and something else), and has no colon before a
/// blank or blank before `/` or `-`, as in GCC's nested notes.
fn nested_note_location(t: &str, s: usize) -> Option<(Range<usize>, Range<usize>, Range<usize>)> {
    let b = t.as_bytes();
    let mut i = s;
    match *b.get(i)? {
        b' ' | b'\t' => return None,
        c if c.is_ascii_digit() => {
            i = digits(b, i);
            let c = t[i..].chars().next()?;
            i += c.len_utf8();
        }
        _ => i += t[i..].chars().next()?.len_utf8(),
    }
    while i < b.len() {
        match b[i] {
            b':' => {
                if let Some((line, col)) = colon_line_col(b, i)
                    && b.get(col.end) == Some(&b':')
                {
                    return Some((s..i, line, col));
                }
                if b.get(i + 1).is_none_or(|&c| c == b' ') {
                    return None;
                }
                i += 1;
            }
            b' ' => {
                if b.get(i + 1).is_none_or(|&c| c == b'/' || c == b'-') {
                    return None;
                }
                i += 1;
            }
            _ => i += t[i..].chars().next()?.len_utf8(),
        }
    }
    None
}

/// Whitespace in compilation mode's syntax table.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

/// noel's `go-test`: a test message, `    calc_test.go:7: got 4, want 3`,
/// indented by 4 spaces per level of subtest. Its file is in the directory
/// of the package [`go_test_line`] names after it. Emacs has no rule for
/// these; its `cucumber` rule takes the ones indented by 8 or more, with the
/// spaces after the sixth as part of the file name.
fn go_test(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let s = t.len() - t.trim_start_matches(' ').len();
    if s < 4 || !s.is_multiple_of(4) {
        return None;
    }
    let colon = s + t[s..].find(':')?;
    let file = &t[s..colon];
    if !file.ends_with(".go") || file.len() < 4 || file.contains([' ', '\t']) {
        return None;
    }
    let b = t.as_bytes();
    let line = number_at(b, colon + 1)?;
    if b.get(line.end) != Some(&b':') || !matches!(b.get(line.end + 1), None | Some(b' ')) {
        return None;
    }
    Some(Hit {
        whole: s..line.end + 1,
        link: s..line.end + 1,
        file: Some(s..colon),
        line: Some(line),
        ..Hit::default()
    })
}

/// `bash`: `./build.sh: line 3: foo: command not found`.
fn bash(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let colon = t.find([':', ' ', '\t'])?;
    if colon == 0 || !t[colon..].starts_with(": line ") {
        return None;
    }
    let b = t.as_bytes();
    let line = number_at(b, colon + 7)?;
    if b.get(line.end) != Some(&b':') {
        return None;
    }
    Some(Hit {
        whole: 0..line.end + 1,
        link: 0..line.end + 1,
        file: Some(0..colon),
        line: Some(line),
        ..Hit::default()
    })
}

/// `gcov-called-line`: a line of gcov's output, `    12:   34:  code`, the
/// number of calls and the line number, in the previous message's file.
/// It also takes times like `12:30:45` at the start of a line.
fn gcov_called_line(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let b = t.as_bytes();
    let calls = number_at(b, t.len() - t.trim_start_matches(' ').len())?;
    if b.get(calls.end) != Some(&b':') {
        return None;
    }
    let p = calls.end + 1;
    let line = number_at(b, p + t[p..].len() - t[p..].trim_start_matches(' ').len())?;
    if b.get(line.end) != Some(&b':') {
        return None;
    }
    Some(Hit {
        whole: 0..t.len(),
        link: 0..t.len(),
        line: Some(line.clone()),
        severity: Severity::Info,
        extra: SmallVec::from_iter([
            (0..t.len(), "default"),
            (calls, "compilation-info"),
            (line, "compilation-line-number"),
        ]),
        ..Hit::default()
    })
}

/// `clang-include`: `In file included from main.c:1:`, one level of
/// includes.
fn clang_include(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let s = t.strip_prefix("In file included from ").map(|_| 22)?;
    let colon = s + t[s..].find(':')?;
    let line = number_at(t.as_bytes(), colon + 1)?;
    if colon == s || &t[line.end..] != ":" {
        return None;
    }
    Some(Hit {
        whole: 0..t.len(),
        link: 0..t.len(),
        file: Some(s..colon),
        line: Some(line),
        severity: Severity::Info,
        ..Hit::default()
    })
}

/// The end of the next part of a file name at `i` in `gnu` and
/// `gcc-include`: any character but a newline, space or colon; a space not
/// followed by `-` or `/`; or a colon not followed by a space.
fn file_part(t: &str, i: usize) -> Option<usize> {
    match char_at(t, i)? {
        '\n' => None,
        ' ' => match char_at(t, i + 1)? {
            '-' | '/' | '\n' => None,
            c => Some(i + 1 + c.len_utf8()),
        },
        ':' => match char_at(t, i + 1)? {
            ' ' | '\n' => None,
            c => Some(i + 1 + c.len_utf8()),
        },
        c => Some(i + c.len_utf8()),
    }
}

/// `gcc-include`: `In file included from ../lib/util.h:4,` and the
/// `                 from main.c:1:` lines after it: info if the location
/// ends the line or is followed by `,` or `:`, else an error.
fn gcc_include(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let lead = ["In file included ", "                 ", "\t"]
        .into_iter()
        .find(|p| t.starts_with(p))?;
    let s = lead.len() + t[lead.len()..].strip_prefix("from ").map(|_| 5)?;
    let b = t.as_bytes();
    // Digits, then something else, then the shortest rest.
    let d = digits(b, s);
    let mut e = match char_at(t, d)? {
        '\n' => return None,
        c => d + c.len_utf8(),
    };
    loop {
        if b.get(e) == Some(&b':')
            && let Some(line) = number_at(b, e + 1)
        {
            let mut end = line.end;
            let mut col = None;
            if b.get(end) == Some(&b':')
                && let Some(c) = number_at(b, end + 1)
            {
                end = c.end;
                col = Some(c);
            }
            let severity = match b.get(end) {
                None => Severity::Info,
                Some(b':' | b',') => {
                    end += 1;
                    Severity::Info
                }
                Some(_) => Severity::Error,
            };
            return Some(Hit {
                whole: 0..end,
                link: 0..end,
                file: Some(s..e),
                line: Some(line),
                col,
                severity,
                ..Hit::default()
            });
        }
        e = file_part(t, e)?;
    }
}

/// `gmake`: `make[1]: *** [Makefile:7: main.o] Error 1`, an info message
/// pointing at the Makefile's rule.
fn gmake(t: &str, from: usize) -> Option<Hit> {
    let b = t.as_bytes();
    let close = t.rfind(']')?;
    let mut at = from;
    while let Some(i) = t.get(at..)?.find(": *** [") {
        let s = at + i + 7;
        at = at + i + 1;
        // The shortest file followed by `:LINE: ` and at least one character
        // before the last `]`.
        let mut f = s + char_at(t, s).map_or(1, char::len_utf8);
        while f < close {
            if b[f] == b':'
                && let Some(line) = number_at(b, f + 1)
                && t[line.end..].starts_with(": ")
                && close > line.end + 2
            {
                return Some(Hit {
                    whole: at - 1..close + 1,
                    link: s..close,
                    file: Some(s..f),
                    line: Some(line),
                    severity: Severity::Info,
                    ..Hit::default()
                });
            }
            f += char_at(t, f).map_or(1, char::len_utf8);
        }
    }
    None
}

/// The start of a TypeScript file name: anything but a space, tab or
/// parenthesis, then anything but a parenthesis. Returns where the
/// parenthesis-free run starting at 0 ends.
fn tsc_file_end(t: &str) -> Option<usize> {
    match t.chars().next()? {
        ' ' | '\t' | '(' | ')' => None,
        _ => Some(t.find(['(', ')']).unwrap_or(t.len())),
    }
}

/// `error TS2322: ` at `i`, the end of both tsc rules.
fn tsc_code(t: &str, i: usize) -> Option<usize> {
    let rest = t.get(i..)?.strip_prefix("error ")?;
    let n = rest
        .bytes()
        .take_while(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
        .count();
    (n > 0 && rest[n..].starts_with(": ")).then_some(i + 6 + n + 2)
}

/// `typescript-tsc-pretty`: `src/a.ts:12:5 - error TS2322: `, from `tsc
/// --pretty`.
fn tsc_pretty(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let run = tsc_file_end(t)?;
    let b = t.as_bytes();
    let mut end = run;
    while let Some(i) = t[..end].rfind(':') {
        if i > 0
            && let Some((line, col)) = colon_line_col(b, i)
            && col.end <= run
            && let Some(e) = t[col.end..]
                .strip_prefix(" - ")
                .and_then(|_| tsc_code(t, col.end + 3))
        {
            return Some(Hit {
                whole: 0..e,
                link: 0..e,
                file: Some(0..i),
                line: Some(line),
                col: Some(col),
                ..Hit::default()
            });
        }
        end = i;
    }
    None
}

/// `typescript-tsc-plain`: `src/a.ts(12,5): error TS2322: `, tsc's output
/// to a pipe.
fn tsc_plain(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let paren = tsc_file_end(t)?;
    let b = t.as_bytes();
    if b.get(paren) != Some(&b'(') {
        return None;
    }
    let line = number_at(b, paren + 1)?;
    if b.get(line.end) != Some(&b',') {
        return None;
    }
    let col = number_at(b, line.end + 1)?;
    let e = tsc_code(t, col.end + t[col.end..].strip_prefix("): ").map(|_| 3)?)?;
    Some(Hit {
        whole: 0..e,
        link: 0..e,
        file: Some(0..paren),
        line: Some(line),
        col: Some(col),
        ..Hit::default()
    })
}

/// `gnu`, the GNU standard `[PROGRAM:]FILE:LINE[-ENDLINE]:[COL[-ENDCOL]:]
/// MESSAGE` and `FILE:LINE[.COL][-ENDLINE[.ENDCOL]]: MESSAGE`, which gcc,
/// Go, buildifier and many others write. The file name is the shortest
/// that works. Its severity is a warning if `warning` follows the location
/// and info if `note` or `info` does.
fn gnu(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let mut starts: SmallVec<[usize; 3]> = SmallVec::new();
    // A program name, as in `vet: x.go:1:2:`.
    let mut chars = t.char_indices();
    if let Some((_, c)) = chars.next()
        && c.is_alphabetic()
    {
        let mut n = 0;
        let mut colon = None;
        for (i, c) in chars {
            if c.is_alphanumeric() || c == '.' || c == '-' {
                n += 1;
            } else {
                if c == ':' && n > 0 {
                    colon = Some(i);
                }
                break;
            }
        }
        if let Some(i) = colon {
            if t[i + 1..].starts_with(' ') {
                starts.push(i + 2);
            }
            starts.push(i + 1);
        }
    }
    // Indentation from gcc's -fanalyzer, `    |`, or pip's two spaces,
    // then without the `|` if the name would start with a space.
    let rest = t.trim_start_matches(' ');
    if rest.len() < t.len() {
        if rest.starts_with('|') {
            starts.push(t.len() - rest.len() + 1);
        }
        starts.push(t.len() - rest.len());
    }
    starts.push(0);
    starts.into_iter().find_map(|s| gnu_from(t, s))
}

fn gnu_from(t: &str, s: usize) -> Option<Hit> {
    let b = t.as_bytes();
    // A file name doesn't start with a space, and one that starts with
    // digits has something else after them.
    let mut e = match char_at(t, s)? {
        ' ' | '\t' | '\n' => return None,
        '0'..='9' => {
            let d = digits(b, s);
            match char_at(t, d)? {
                '\n' => return None,
                c => d + c.len_utf8(),
            }
        }
        c => s + c.len_utf8(),
    };
    loop {
        if let Some(hit) = gnu_after_file(t, s, e) {
            return Some(hit);
        }
        e = file_part(t, e)?;
    }
}

/// The rest of a `gnu` match after a file name ending at `f`.
fn gnu_after_file(t: &str, s: usize, f: usize) -> Option<Hit> {
    let b = t.as_bytes();
    if b.get(f) != Some(&b':') {
        return None;
    }
    let mut p = f + 1;
    if b.get(p) == Some(&b' ') {
        p += 1;
    }
    let line = number_at(b, p)?;
    for (after, col, end_line, end_col) in gnu_ranges(b, line.end) {
        if b.get(after) != Some(&b':') {
            continue;
        }
        if let Some((end, severity)) = gnu_tail(t, after + 1) {
            return Some(Hit {
                whole: 0..end,
                link: 0..end,
                file: Some(s..f),
                line: Some(line),
                col,
                end_line,
                end_col,
                severity,
                ..Hit::default()
            });
        }
    }
    None
}

type GnuRange = (
    usize,
    Option<Range<usize>>,
    Option<Range<usize>>,
    Option<Range<usize>>,
);

/// What can follow a `gnu` line number at `l`, in the order Emacs tries
/// them: the end, a column and its own end; each with where it ends, the
/// column, the end line and the end column.
fn gnu_ranges(b: &[u8], l: usize) -> SmallVec<[GnuRange; 6]> {
    let mut v = SmallVec::new();
    match b.get(l) {
        // `-ENDLINE[.ENDCOL]`
        Some(b'-') => {
            if let Some(el) = number_at(b, l + 1) {
                if b.get(el.end) == Some(&b'.')
                    && let Some(ec) = number_at(b, el.end + 1)
                {
                    v.push((ec.end, None, Some(el.clone()), Some(ec)));
                }
                v.push((el.end, None, Some(el), None));
            }
        }
        // `.COL` or `:COL`, then `-[ENDLINE.]ENDCOL`
        Some(b'.' | b':') => {
            if let Some(col) = number_at(b, l + 1) {
                if b.get(col.end) == Some(&b'-') {
                    if let Some(el) = number_at(b, col.end + 1)
                        && b.get(el.end) == Some(&b'.')
                        && let Some(ec) = number_at(b, el.end + 1)
                    {
                        v.push((ec.end, Some(col.clone()), Some(el), Some(ec)));
                    }
                    if let Some(ec) = number_at(b, col.end + 1) {
                        v.push((ec.end, Some(col.clone()), None, Some(ec)));
                    }
                }
                v.push((col.end, Some(col), None, None));
            }
        }
        _ => {}
    }
    v.push((l, None, None, None));
    v
}

/// What must follow `FILE:LINE[...]:` in a `gnu` message, at `p`: a
/// severity word, or something that isn't the rest of a time like
/// `12:30:45`. Returns where the match ends and the severity.
fn gnu_tail(t: &str, p: usize) -> Option<(usize, Severity)> {
    let b = t.as_bytes();
    let q = p + t[p..].len() - t[p..].trim_start_matches(' ').len();
    let word = &t[q..];
    for w in [
        "FutureWarning",
        "RuntimeWarning",
        "Warning",
        "warning",
        "W:",
    ] {
        if word.starts_with(w) {
            return Some((q + w.len(), Severity::Warning));
        }
    }
    // Of words that start alike, the longest.
    for w in [
        "Informational",
        "informational",
        "Information",
        "information",
        "Info",
        "info",
        "I:",
        "instantiated from",
        "required from",
        "Note",
        "note",
    ] {
        if word.starts_with(w) {
            return Some((q + w.len(), Severity::Info));
        }
    }
    if let Some(rest) = word.strip_prefix("[ skipping ")
        && let Some(i) = rest.get(1..).and_then(|r| r.rfind(" ]"))
    {
        return Some((q + 11 + 1 + i + 2, Severity::Info));
    }
    if word.starts_with("Error") || word.starts_with("error") {
        return Some((q + 5, Severity::Error));
    }
    // An optional digit, then the end of the line or something else.
    let mut r = p;
    if b.get(r).is_some_and(u8::is_ascii_digit) {
        match char_at(t, r + 1) {
            None => return Some((r + 1, Severity::Error)),
            Some(c) if !c.is_ascii_digit() && c != '\n' => {
                return Some((r + 1 + c.len_utf8(), Severity::Error));
            }
            _ => {}
        }
    } else {
        match char_at(t, r) {
            None => return Some((r, Severity::Error)),
            Some(c) if c != '\n' => return Some((r + c.len_utf8(), Severity::Error)),
            _ => {}
        }
    }
    // Three digits.
    r = digits(b, p);
    (r >= p + 3).then_some((p + 3, Severity::Error))
}

/// Recognizes `make`'s `Entering directory 'DIR'` and `Leaving directory
/// 'DIR'`, anywhere in the line, with the quote ending it. [`Parser`] uses
/// these to keep its directories.
pub fn directory_change(t: &str) -> Option<Directory> {
    if !t.ends_with('\'') {
        return None;
    }
    let mut at = 0;
    loop {
        let rest = t.get(at..)?;
        let enter = rest.find("Entering directory ");
        let leave = rest.find("Leaving directory ");
        let (i, len, is_enter) = match (enter, leave) {
            (Some(e), Some(l)) if l < e => (l, 18, false),
            (Some(e), _) => (e, 19, true),
            (None, Some(l)) => (l, 18, false),
            (None, None) => return None,
        };
        let open = at + i + len;
        if matches!(t.as_bytes().get(open), Some(b'`' | b'\'')) && open + 1 < t.len() - 1 {
            return Some(Directory {
                enter: is_enter,
                dir: t[open + 1..t.len() - 1].to_string(),
                range: open + 1..t.len() - 1,
            });
        }
        at += i + 1;
    }
}

/// Applies compilation mode's font-lock keywords to a line: command names
/// (`make[1]:`, `gcc:`), output files of `-o`, and the footer `M-x compile`
/// writes. Returns whether the line is that footer.
fn keywords(t: &str, paint: &mut Paint) -> bool {
    // `NAME:` or `NAME[N]:` at the start of a line.
    let name = t
        .char_indices()
        .find(|&(_, c)| !(c.is_alphanumeric() || matches!(c, '_' | '/' | '.' | '+' | '-')))
        .map_or(t.len(), |(i, _)| i);
    if name > 0 {
        let b = t.as_bytes();
        let mut p = name;
        let mut level = None;
        if b.get(p) == Some(&b'[')
            && let Some(n) = number_at(b, p + 1)
            && b.get(n.end) == Some(&b']')
        {
            p = n.end + 1;
            level = Some(n);
        }
        let colon = p + t[p..].len() - t[p..].trim_start_matches([' ', '\t']).len();
        if b.get(colon) == Some(&b':') {
            paint.keyword(0..name, "font-lock-function-name-face");
            if let Some(n) = level {
                paint.keyword(n, "compilation-line-number");
            }
        }
    }
    // ` -o FILE`, ` --output=FILE` and the like.
    let mut at = 0;
    while let Some(i) = t[at..].find(" -") {
        let mut p = at + i + 2;
        at = p - 1;
        if t[p..].starts_with('-') {
            p += 1;
        }
        let Some(rest) = t[p..].strip_prefix('o') else {
            continue;
        };
        p += 1;
        let word = ["utfile", "utput"]
            .into_iter()
            .find(|w| rest.starts_with(w))
            .map_or(0, str::len);
        let mut file = None;
        for skip in [word, 0] {
            if matches!(t.as_bytes().get(p + skip), Some(b'=' | b' ')) {
                let s = p + skip + 1;
                let e = t[s..].find(is_space).map_or(t.len(), |e| e + s);
                if e > s {
                    file = Some(s..e);
                    break;
                }
            }
        }
        if let Some(f) = file {
            at = f.end;
            paint.keyword(f, "font-lock-keyword-face");
        }
    }
    // The footer: `Compilation finished at ...` and its failures.
    let Some(rest) = t.strip_prefix("Compilation ") else {
        return false;
    };
    if rest.starts_with("finished") {
        paint.clear_keywords();
        paint.keyword(12..20, "compilation-info");
        return true;
    }
    for how in [
        "exited abnormally",
        "interrupt",
        "killed",
        "terminated",
        "segmentation fault",
    ] {
        if rest.starts_with(how) {
            paint.clear_keywords();
            paint.keyword(12..12 + how.len(), "compilation-error");
            if let Some(i) = t.rfind("with code ")
                && i >= 12 + how.len()
                && let Some(n) = number_at(t.as_bytes(), i + 10)
            {
                paint.keyword(n, "compilation-error");
            }
            return true;
        }
    }
    false
}

/// Faces put on a line, in the two layers Emacs uses: `font-lock-face`,
/// which the parse sets, and `face`, which font-lock keywords set and
/// which shows instead where present. A keyword doesn't apply if any of
/// its text has a `font-lock-face` already, which font-lock counts as a
/// face (keywords without OVERRIDE).
#[derive(Clone, Debug, Default)]
struct Paint {
    ops: Vec<(Range<usize>, &'static str, bool)>,
    keywords: Vec<(Range<usize>, &'static str)>,
}

impl Paint {
    /// Sets the faces of a range to `face`.
    fn put(&mut self, r: Range<usize>, face: &'static str) {
        self.ops.push((r, face, false));
    }

    /// Adds `face` after the faces of a range.
    fn append(&mut self, r: Range<usize>, face: &'static str) {
        self.ops.push((r, face, true));
    }

    /// A keyword's face, unless part of the range has one already.
    fn keyword(&mut self, r: Range<usize>, face: &'static str) {
        if r.is_empty()
            || self
                .keywords
                .iter()
                .any(|(k, _)| k.start < r.end && r.start < k.end)
        {
            return;
        }
        self.keywords.push((r, face));
    }

    fn clear_keywords(&mut self) {
        self.keywords.clear();
    }

    fn runs(&self) -> Vec<(Range<usize>, FaceList)> {
        let keywords: Vec<&(Range<usize>, &'static str)> = self
            .keywords
            .iter()
            .filter(|(k, _)| {
                !self
                    .ops
                    .iter()
                    .any(|(r, _, _)| r.start < k.end && k.start < r.end)
            })
            .collect();
        let mut cuts: Vec<usize> = self
            .ops
            .iter()
            .map(|(r, _, _)| r)
            .chain(keywords.iter().map(|(r, _)| r))
            .flat_map(|r| [r.start, r.end])
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut out: Vec<(Range<usize>, FaceList)> = Vec::new();
        for w in cuts.windows(2) {
            let (a, z) = (w[0], w[1]);
            let inside = |r: &Range<usize>| r.start <= a && z <= r.end;
            let faces: FaceList = match keywords.iter().find(|(r, _)| inside(r)) {
                Some((_, f)) => SmallVec::from_slice(&[*f]),
                None => {
                    let mut faces = FaceList::new();
                    for (r, f, append) in &self.ops {
                        if inside(r) {
                            if !append {
                                faces.clear();
                            }
                            faces.push(f);
                        }
                    }
                    faces
                }
            };
            if faces.is_empty() {
                continue;
            }
            match out.last_mut() {
                Some((r, f)) if r.end == a && *f == faces => r.end = z,
                _ => out.push((a..z, faces)),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Line {
        Parser::new().line(line)
    }

    #[test]
    fn gnu_messages() {
        let l = parse("main.c:5:23: warning: unused");
        let m = &l.messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            ("gnu", Severity::Warning, Some("main.c"), Some(5), Some(23))
        );
        assert_eq!(m.range, 0..20);
        let m = &parse("x.go:1.2-3.4: oops").messages[0];
        assert_eq!(
            (m.line, m.column, m.end_line, m.end_column),
            (Some(1), Some(2), Some(3), Some(4))
        );
        // Times aren't gnu locations, though gcov's rule takes them, as in
        // Emacs.
        assert!(parse("at 12:30:45 started").messages.is_empty());
        let m = &parse("12:30:45 started").messages[0];
        assert_eq!((m.rule, m.severity), ("gcov-called-line", Severity::Info));
        assert!(parse("    calc.go:7 indented").messages.is_empty());
    }

    #[test]
    fn a_rust_message_is_its_header_and_location() {
        let mut p = Parser::new();
        assert!(p.line("warning: unused variable: `x`").messages.is_empty());
        // The location's line ends the message, and gives its start to the
        // header, `back` lines before, with the word in the warning face.
        let line = p.line(" --> src/lib.rs:4:9");
        let m = &line.messages[0];
        assert_eq!(
            (m.rule, m.severity, m.continues),
            ("rust", Severity::Warning, true)
        );
        assert_eq!(m.range, 0..19);
        let rev = line.revise.as_ref().unwrap();
        assert_eq!((rev.back, rev.message.range.clone()), (1, 0..29));
        assert_eq!(rev.message.file.as_deref(), Some("src/lib.rs"));
        assert_eq!(
            rev.spans[0],
            (
                0..7,
                smallvec::smallvec!["compilation-warning", "underline"]
            )
        );
        // A source line is nothing.
        assert!(p.line("4 |     let x = 5;").messages.is_empty());
        // Without a header line just before, a `-->` line isn't rust's
        // message, though gnu's takes it, `-->` and all, after pip's
        // indentation.
        let m = &p.line("  --> src/lib.rs:5:1").messages[0];
        assert_eq!((m.rule, m.file.as_deref()), ("gnu", Some("--> src/lib.rs")));
    }

    #[test]
    fn a_nested_note_finds_its_location_past_empty_lines() {
        let mut p = Parser::new();
        p.line("  • required from here");
        p.line("");
        let line = p.line("    demo.cc:17:24:");
        let m = &line.messages[0];
        assert_eq!(
            (m.rule, m.severity, m.line, m.column),
            ("gcc-nested-notes", Severity::Info, Some(17), Some(24))
        );
        assert_eq!(line.revise.as_ref().map(|r| r.back), Some(2));
    }

    #[test]
    fn directories() {
        let mut p = Parser::new();
        let l = p.line("make[1]: Entering directory '/src/lib'");
        assert_eq!(
            l.directory,
            Some(Directory {
                enter: true,
                dir: "/src/lib".into(),
                range: 29..37
            })
        );
        let m = &p.line("util.c:3:1: error: x").messages[0];
        assert_eq!(m.dir.as_deref(), Some("/src/lib"));
        p.line("make[1]: Leaving directory '/src/lib'");
        assert!(p.directories().is_empty());
    }

    #[test]
    fn go_test_lines() {
        assert_eq!(
            go_test_line("FAIL\texample.com/x/y\t0.01s"),
            Some(GoTestLine::Package {
                path: "example.com/x/y",
                passed: Some(false)
            })
        );
        assert_eq!(
            go_test_line("FAIL\texample.com/x [build failed]"),
            Some(GoTestLine::Package {
                path: "example.com/x",
                passed: Some(false)
            })
        );
        assert_eq!(
            go_test_line("?   \texample.com/z\t[no test files]"),
            Some(GoTestLine::Package {
                path: "example.com/z",
                passed: None
            })
        );
        assert_eq!(
            go_test_line("    --- FAIL: TestTable/zero (0.00s)"),
            Some(GoTestLine::Fail {
                test: "TestTable/zero"
            })
        );
        assert_eq!(go_test_line("FAIL"), None);
        let m = &parse("        calc_test.go:22: Add(0, 0) = 1").messages[0];
        assert_eq!(
            (m.rule, m.file.as_deref(), m.line, m.range.clone()),
            ("go-test", Some("calc_test.go"), Some(22), 8..24)
        );
    }

    #[test]
    fn footer_is_not_a_message() {
        let l = parse("Compilation exited abnormally with code 2 at Mon Oct 26 19:47:13");
        assert!(l.messages.is_empty());
        assert_eq!(
            l.spans,
            vec![
                (12..29, FaceList::from_slice(&["compilation-error"])),
                (40..41, FaceList::from_slice(&["compilation-error"])),
            ]
        );
    }

    #[test]
    fn nix_dart_and_scala_diagnostics() {
        // Nix 2.x `at /path/file.nix:line:col:`.
        let m = &parse("       at /src/flake.nix:12:5:").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "nix",
                Severity::Error,
                Some("/src/flake.nix"),
                Some(12),
                Some(5)
            )
        );

        // Dart 3 `dart analyze` bullet format and classic dash format.
        let m =
            &parse("  error • Undefined name 'foo' • lib/main.dart:12:5 • undefined_identifier")
                .messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "dart-analyze",
                Severity::Error,
                Some("lib/main.dart"),
                Some(12),
                Some(5),
            )
        );
        let m = &parse("warning - lib/main.dart:4:12 - Unused import. - unused_import").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "dart-analyze",
                Severity::Warning,
                Some("lib/main.dart"),
                Some(4),
                Some(12),
            )
        );
        let m = &parse("   info • Prefer const • lib/main.dart:8:3 • prefer_const").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "dart-analyze",
                Severity::Info,
                Some("lib/main.dart"),
                Some(8),
                Some(3),
            )
        );

        // Scala 3 `scalac` / `scala-cli`, sbt-prefixed Scala 3, and sbt Scala 2.
        let m = &parse("-- [E006] Not Found Error: src/Main.scala:12:5 --------------------")
            .messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "scala3",
                Severity::Error,
                Some("src/Main.scala"),
                Some(12),
                Some(5)
            )
        );
        let m = &parse("[warn] -- Deprecation Warning: src/Main.scala:4:12 ----------------")
            .messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "scala3",
                Severity::Warning,
                Some("src/Main.scala"),
                Some(4),
                Some(12),
            )
        );
        let m = &parse("[error] /src/app/Main.scala:12:5: not found: value foo").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "sbt",
                Severity::Error,
                Some("/src/app/Main.scala"),
                Some(12),
                Some(5),
            )
        );
        let m = &parse("[warn] src/Main.scala:4: unused import").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "sbt",
                Severity::Warning,
                Some("src/Main.scala"),
                Some(4),
                None
            )
        );
        // Plain sbt info timestamps are not file locations.
        assert!(parse("[info] 12:30:45 done").messages.is_empty());
    }

    #[test]
    fn web_data_docs_diagnostics() {
        // Typst CLI error + warning with `┌─ file.typ:line:col`, and standalone span.
        let mut p = Parser::new();
        assert!(p.line("error: unknown variable: foo").messages.is_empty());
        let line = p.line("  ┌─ docs/main.typ:12:5");
        let m = &line.messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "typst-header",
                Severity::Error,
                Some("docs/main.typ"),
                Some(12),
                Some(5),
            )
        );
        assert_eq!(line.revise.as_ref().map(|r| r.back), Some(1));

        assert!(p.line("warning: heading is empty").messages.is_empty());
        let line = p.line("  ┌─ docs/main.typ:4:1");
        let m = &line.messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "typst-header",
                Severity::Warning,
                Some("docs/main.typ"),
                Some(4),
                Some(1),
            )
        );

        let m = &parse("  ┌─ docs/extra.typ:7:3").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "typst",
                Severity::Error,
                Some("docs/extra.typ"),
                Some(7),
                Some(3),
            )
        );

        // Prisma schema validation `  -->  prisma/schema.prisma:14`.
        let m = &parse("  -->  prisma/schema.prisma:14").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "prisma",
                Severity::Error,
                Some("prisma/schema.prisma"),
                Some(14),
                None,
            )
        );

        // Dart Sass CLI `  src/theme.scss 4:10  root stylesheet`.
        let m = &parse("  src/theme.scss 4:10  root stylesheet").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "sass",
                Severity::Error,
                Some("src/theme.scss"),
                Some(4),
                Some(10),
            )
        );

        // LaTeX `-file-line-error` and `xmllint` match via `gnu`; `astro check` matches via `typescript-tsc-pretty`.
        let m = &parse("./paper.tex:42: Undefined control sequence.").messages[0];
        assert_eq!(
            (m.rule, m.file.as_deref(), m.line),
            ("gnu", Some("./paper.tex"), Some(42))
        );
        let m = &parse("pom.xml:12: parser error : Opening and ending tag mismatch").messages[0];
        assert_eq!(
            (m.rule, m.file.as_deref(), m.line),
            ("gnu", Some("pom.xml"), Some(12))
        );
        let m = &parse("src/pages/index.astro:12:5 - error ts(2322): Type 'number' is not assignable to type 'string'.").messages[0];
        assert_eq!(
            (m.file.as_deref(), m.line, m.column),
            (Some("src/pages/index.astro"), Some(12), Some(5))
        );
    }

    #[test]
    fn functional_beam_diagnostics() {
        // Gleam CLI error + warning with `  ┌─ src/main.gleam:line:col`, and standalone span.
        let mut p = Parser::new();
        assert!(p.line("error: Unknown variable").messages.is_empty());
        let line = p.line("  ┌─ src/main.gleam:12:5");
        let m = &line.messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "gleam-header",
                Severity::Error,
                Some("src/main.gleam"),
                Some(12),
                Some(5),
            )
        );
        assert!(p.line("warning: Unused variable").messages.is_empty());
        let line = p.line("  ┌─ src/main.gleam:4:7");
        let m = &line.messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "gleam-header",
                Severity::Warning,
                Some("src/main.gleam"),
                Some(4),
                Some(7),
            )
        );
        let m = &parse("  ┌─ src/extra.gleam:8:3").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "gleam",
                Severity::Error,
                Some("src/extra.gleam"),
                Some(8),
                Some(3),
            )
        );

        // OCaml `ocamlc`/`dune` locations.
        let m = &parse("File \"src/parser.ml\", line 12, characters 4-10:").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "ocaml",
                Severity::Error,
                Some("src/parser.ml"),
                Some(12),
                Some(4),
            )
        );
        let m =
            &parse("File \"src/parser.mli\", lines 3-5, characters 2-8: Warning 32:").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "ocaml",
                Severity::Warning,
                Some("src/parser.mli"),
                Some(3),
                Some(2),
            )
        );

        // Clojure compiler/runtime error locations.
        let m = &parse("Syntax error compiling at (src/demo/core.clj:12:5).").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "clojure",
                Severity::Error,
                Some("src/demo/core.clj"),
                Some(12),
                Some(5),
            )
        );
        let m = &parse("Execution error (ArityException) at demo.core/f (src/demo/core.clj:9).")
            .messages[0];
        assert_eq!(
            (m.rule, m.file.as_deref(), m.line, m.column),
            ("clojure", Some("src/demo/core.clj"), Some(9), None)
        );

        // GHC (Haskell) and erlc (Erlang) match via `gnu`.
        let m = &parse("src/Main.hs:12:5: error: [GHC-83865]").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "gnu",
                Severity::Error,
                Some("src/Main.hs"),
                Some(12),
                Some(5)
            )
        );
        let m = &parse("src/server.erl:18:5: Warning: variable 'X' is unused").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "gnu",
                Severity::Warning,
                Some("src/server.erl"),
                Some(18),
                Some(5),
            )
        );
    }

    #[test]
    fn shell_systems_config_diagnostics() {
        // Odin error & warning.
        let m = &parse("src/main.odin(12:5) Error: Undeclared name: foo").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "odin",
                Severity::Error,
                Some("src/main.odin"),
                Some(12),
                Some(5),
            )
        );
        let m = &parse("src/main.odin(4:2) Warning: Unused variable").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "odin",
                Severity::Warning,
                Some("src/main.odin"),
                Some(4),
                Some(2),
            )
        );

        // Fish `fish -n`.
        let m = &parse("config.fish (line 12): Expected end").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            ("fish", Severity::Error, Some("config.fish"), Some(12), None)
        );

        // Nushell miette `╭─[env.nu:12:5]`.
        let m = &parse(" ╭─[env.nu:12:5]").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            ("nu", Severity::Error, Some("env.nu"), Some(12), Some(5))
        );

        // glslangValidator `ERROR:` / `WARNING:`.
        let m = &parse("ERROR: src/shader.frag:12: 'foo' : undeclared identifier").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line),
            (
                "glslang",
                Severity::Error,
                Some("src/shader.frag"),
                Some(12)
            )
        );

        // WGSL naga `error:` + `  ┌─ shader.wgsl:12:5`.
        let mut p = Parser::new();
        assert!(p.line("error: no definition in scope").messages.is_empty());
        let line = p.line("  ┌─ shader.wgsl:12:5");
        let m = &line.messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "wgsl-header",
                Severity::Error,
                Some("shader.wgsl"),
                Some(12),
                Some(5),
            )
        );

        // CUE indented location `    ./schema.cue:12:5`.
        let m = &parse("    ./schema.cue:12:5").messages[0];
        assert_eq!(
            (m.rule, m.severity, m.file.as_deref(), m.line, m.column),
            (
                "cue",
                Severity::Error,
                Some("./schema.cue"),
                Some(12),
                Some(5),
            )
        );

        // Rego `opa check` matches via `gnu`.
        let m = &parse("policy.rego:8: rego_parse_error: unexpected eof").messages[0];
        assert_eq!(
            (m.rule, m.file.as_deref(), m.line),
            ("gnu", Some("policy.rego"), Some(8))
        );
    }
}
