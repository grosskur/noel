//! Messages in compilation output (design §18).
//!
//! A [`Parser`] reads output a line at a time and finds what the oracle Emacs's
//! `compilation-mode` finds there: error messages with their file, line and
//! column, `make`'s directory changes, and the faces each line shows. Its
//! rules are those of Emacs's `compilation-error-regexp-alist` that match
//! the output of the author's tools (`gnu`, `gmake`, `gcc-include`,
//! `clang-include`, `bash`, `gcov-called-line`, `typescript-tsc-plain` and
//! `typescript-tsc-pretty`), the rules rust-mode adds for rustc and cargo
//! output, which the author's Emacs has once a Rust file has been opened,
//! and `go-test`, noel's own rule for `go test`'s indented messages. They
//! are written from Emacs's behavior and checked against it by the fixtures
//! in `tests/compile/`, recorded by `just compile-oracle`. Emacs's other
//! rules, for other tools, are left out.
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
}

/// Reads compilation output a line at a time. It keeps what Emacs knows
/// from earlier lines: the directories `make` has entered, the severity of
/// a rustc message whose location is on a later `-->` line, and the
/// previous message's file.
#[derive(Clone, Debug, Default)]
pub struct Parser {
    dirs: Vec<String>,
    rustc: Option<Severity>,
    last_file: Option<(Option<String>, Option<String>)>,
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
        for &(rule, finder) in RULES {
            let mut from = 0;
            while from <= text.len() {
                let hit = match finder {
                    Rule::Plain(f) => f(text, from),
                    Rule::Rustc => self.rustc(text, from),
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
                messages.push(Message {
                    rule,
                    severity: hit.severity,
                    range: hit.link.clone(),
                    file,
                    dir,
                    line: num(&hit.line),
                    column: num(&hit.col),
                    end_line: num(&hit.end_line),
                    end_column: num(&hit.end_col),
                });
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
        }
        Line {
            messages,
            directory,
            spans: paint.runs(),
        }
    }

    /// rust-mode's `rustc` rule: a location on a `-->` line, whose severity
    /// is given by the `error`, `warning` or `note` line before it. Emacs
    /// matches the lines with one regexp, so its severity comes from the
    /// first such line since the previous location, and only if both lines
    /// arrive in one chunk of output. noel uses the latest such line, which
    /// is the same unless one without a location comes in between, as
    /// `warning: unused manifest key` can before an error.
    fn rustc(&mut self, t: &str, from: usize) -> Option<Hit> {
        if from > 0 {
            return None;
        }
        let mut search = 0;
        for (kw, sev) in [
            ("error", Severity::Error),
            ("warning", Severity::Warning),
            ("note", Severity::Info),
        ] {
            if let Some(rest) = t.strip_prefix(kw) {
                self.rustc = Some(sev);
                // At least one character comes between the word and `-->`.
                search = kw.len() + rest.chars().next().map_or(1, char::len_utf8);
                break;
            }
        }
        let severity = self.rustc?;
        let arrow = t.get(search..)?.find("--> ")? + search;
        let (file, line, col) = rust_location(t, arrow + 4)?;
        self.rustc = None;
        Some(Hit {
            whole: 0..col.end,
            link: file.start..col.end,
            file: Some(file),
            line: Some(line),
            col: Some(col),
            severity,
            ..Hit::default()
        })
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
}

/// A rule finds its first match that starts at or after a position.
type Finder = fn(&str, usize) -> Option<Hit>;

#[derive(Clone, Copy)]
enum Rule {
    Plain(Finder),
    /// The `rustc` rule, which needs the parser's state.
    Rustc,
}

/// The rules in the order Emacs tries them. A match that overlaps an
/// earlier rule's message is dropped. rust-mode puts its rules first;
/// `typescript-tsc-pretty` comes before `gnu` here, though it is last in
/// Emacs, where `gnu` takes its lines and loses the column.
static RULES: &[(&str, Rule)] = &[
    ("rust-dbg!", Rule::Plain(rust_dbg)),
    ("cargo", Rule::Plain(cargo)),
    ("rustc-panics", Rule::Plain(rustc_panics)),
    ("rustc-backtrace", Rule::Plain(rustc_backtrace)),
    ("rustc-colon", Rule::Plain(rustc_colon)),
    ("rustc", Rule::Rustc),
    ("rustc-refs", Rule::Plain(rustc_refs)),
    ("go-test", Rule::Plain(go_test)),
    ("bash", Rule::Plain(bash)),
    ("clang-include", Rule::Plain(clang_include)),
    ("gcc-include", Rule::Plain(gcc_include)),
    ("gmake", Rule::Plain(gmake)),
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

fn info_location(file: Range<usize>, line: Range<usize>, col: Range<usize>, whole: usize) -> Hit {
    Hit {
        whole: whole..col.end,
        link: file.start..col.end,
        file: Some(file),
        line: Some(line),
        col: Some(col),
        severity: Severity::Info,
        ..Hit::default()
    }
}

/// rust-mode's `rust-dbg!`: `[src/main.rs:6:13] x = 1`, from `dbg!`.
fn rust_dbg(t: &str, from: usize) -> Option<Hit> {
    let b = t.as_bytes();
    // The file is as long as it can be, so the location is the last
    // `:LINE:COL]` on the line.
    let mut q = None;
    let mut end = t.len();
    while let Some(i) = t[..end].rfind(':') {
        if let Some((_, col)) = colon_line_col(b, i)
            && b.get(col.end) == Some(&b']')
        {
            q = Some(i);
            break;
        }
        end = i;
    }
    let q = q?;
    let open = from + t.get(from..q)?.find('[')?;
    if open + 1 >= q {
        return None;
    }
    let (line, col) = colon_line_col(b, q)?;
    let mut hit = info_location(open + 1..q, line, col, open);
    hit.whole.end += 1;
    Some(hit)
}

/// rust-mode's `cargo`: `', src/main.rs:2`, from panics before Rust 1.73.
fn cargo(t: &str, from: usize) -> Option<Hit> {
    let b = t.as_bytes();
    let mut at = from;
    while let Some(i) = t.get(at..)?.find("', ") {
        let s = at + i + 3;
        let colon = s + t[s..].find(':')?;
        if colon > s
            && let Some(line) = number_at(b, colon + 1)
        {
            return Some(Hit {
                whole: at + i..line.end,
                link: s..line.end,
                file: Some(s..colon),
                line: Some(line),
                ..Hit::default()
            });
        }
        // Any `', ` before the colon has the same file, which failed.
        at = colon;
    }
    None
}

/// rust-mode's `rustc-panics`: `thread 'main' panicked at src/main.rs:2:5:`.
/// Rust now writes a thread id after the name, `thread 'main' (1234)
/// panicked at`, which rust-mode's rule doesn't expect, so Emacs's `gnu`
/// rule takes the line, with all of `thread ... at src/main.rs` as the file
/// name. noel accepts the id.
fn rustc_panics(t: &str, from: usize) -> Option<Hit> {
    let b = t.as_bytes();
    let mut at = from;
    while let Some(i) = t.get(at..)?.find("thread '") {
        let start = at + i;
        let name = start + 8;
        at = start + 1;
        let Some(close) = t[name..].find('\'').map(|c| c + name) else {
            continue;
        };
        if close == name {
            continue;
        }
        let mut rest = close + 1;
        if t[rest..].starts_with(" (")
            && let Some(id) = number_at(b, rest + 2)
            && b.get(id.end) == Some(&b')')
        {
            rest = id.end + 1;
        }
        let Some(s) = t[rest..].strip_prefix(" panicked at ").map(|_| rest + 13) else {
            continue;
        };
        if let Some((file, line, col)) = rust_location(t, s) {
            let mut hit = info_location(file, line, col, start);
            hit.severity = Severity::Error;
            return Some(hit);
        }
    }
    None
}

/// rust-mode's `rustc-backtrace`: `             at ./src/main.rs:8:5`.
fn rustc_backtrace(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let rest = t.trim_start_matches(' ');
    if rest.len() == t.len() {
        return None;
    }
    let s = t.len() - rest.len() + rest.strip_prefix("at ").map(|_| 3)?;
    let (file, line, col) = rust_location(t, s)?;
    Some(info_location(file, line, col, 0))
}

/// rust-mode's `rustc-colon`: `  ::: src/util.rs:5:1`, a location in
/// another file in the same message.
fn rustc_colon(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let rest = t.trim_start_matches(' ');
    let s = t.len() - rest.len() + rest.strip_prefix("::: ").map(|_| 4)?;
    let (file, line, col) = rust_location(t, s)?;
    Some(info_location(file, line, col, 0))
}

/// rust-mode's `rustc-refs`: a source line in a rustc message, `21 |     foo`,
/// in the previous message's file.
fn rustc_refs(t: &str, from: usize) -> Option<Hit> {
    if from > 0 {
        return None;
    }
    let line = number_at(t.as_bytes(), 0)?;
    let rest = t[line.end..].trim_start_matches(is_space);
    if !rest.starts_with('|') {
        return None;
    }
    Some(Hit {
        whole: 0..t.len() - rest.len() + 1,
        link: line.clone(),
        line: Some(line),
        severity: Severity::Info,
        ..Hit::default()
    })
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
#[derive(Default)]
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
    fn rustc_severity_comes_from_the_line_before() {
        let mut p = Parser::new();
        p.line("warning: unused variable: `x`");
        let m = &p.line(" --> src/lib.rs:4:9").messages[0];
        assert_eq!((m.rule, m.severity), ("rustc", Severity::Warning));
        assert_eq!(m.range, 5..19);
        // A source line is in the previous message's file.
        let m = &p.line("4 |     let x = 5;").messages[0];
        assert_eq!(
            (m.rule, m.file.as_deref(), m.line),
            ("rustc-refs", Some("src/lib.rs"), Some(4))
        );
        // Without a new header line, a `-->` line isn't rustc's message,
        // though gnu's takes it, `-->` and all, after pip's indentation.
        let m = &p.line("  --> src/lib.rs:5:1").messages[0];
        assert_eq!((m.rule, m.file.as_deref()), ("gnu", Some("--> src/lib.rs")));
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
}
