//! Completion styles and tables (design §12): `basic` then
//! `partial-completion`, as Emacs's default `completion-styles` tries them,
//! with `substring` first for project files, as Emacs's
//! `completion-category-defaults` has it for the `project-file` category.

use std::path::{Path, PathBuf};

/// Emacs's `try-completion` result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Try {
    NoMatch,
    /// The input is the only match.
    Unique,
    /// The input can be completed to this (possibly unchanged) string.
    Completed(String),
}

/// A source of candidates.
#[derive(Clone, Debug)]
pub enum Table {
    /// A fixed list (buffer names, command names, kill ring entries ...).
    List(Vec<String>),
    /// A fixed list in Emacs's `project-file` category (project files and
    /// project roots), whose styles try `substring` before the others.
    ProjectFiles(Vec<String>),
    /// Buffer names, plus internal buffers (names starting with a space)
    /// that only count when completing nothing or a leading space, as
    /// `internal-complete-buffer` does.
    Buffers {
        names: Vec<String>,
        internal: Vec<String>,
    },
    /// File names, completed in the directory named by the input.
    Files {
        cwd: PathBuf,
        home: Option<PathBuf>,
        ignored: Vec<String>,
    },
}

/// `completion-pcm-word-delimiters`.
const PCM_DELIMS: &[char] = &['-', '_', '.', '/', ':', '|', ' '];

impl Table {
    /// Candidates for `input` with their completion boundary: the part of
    /// the input before the boundary is kept as is (a file name's
    /// directory), and candidates complete the rest.
    pub fn candidates(&self, input: &str) -> (usize, Vec<String>) {
        match self {
            Table::List(v) | Table::ProjectFiles(v) => (0, v.clone()),
            Table::Buffers { names, internal } => {
                let mut v = names.clone();
                if input.is_empty() || input.starts_with(' ') {
                    v.extend(internal.iter().cloned());
                }
                (0, v)
            }
            Table::Files {
                cwd,
                home,
                ignored: _,
            } => {
                let boundary = input.rfind('/').map_or(0, |i| i + 1);
                let dir_part = &input[..boundary];
                let dir = expand_file_name(dir_part, cwd, home.as_deref());
                let mut out = Vec::new();
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    for e in rd.flatten() {
                        let name = e.file_name().to_string_lossy().into_owned();
                        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false)
                            || (e.file_type().map(|t| t.is_symlink()).unwrap_or(false)
                                && e.path().is_dir());
                        out.push(if is_dir { format!("{name}/") } else { name });
                    }
                }
                out.push("./".into());
                out.push("../".into());
                out.sort();
                (boundary, out)
            }
        }
    }

    /// `completion-ignored-extensions` filtering for file tables, applied
    /// only when some candidate survives.
    fn filter_ignored(&self, matches: Vec<String>) -> Vec<String> {
        let Table::Files { ignored, .. } = self else {
            return matches;
        };
        let kept: Vec<String> = matches
            .iter()
            .filter(|m| !ignored.iter().any(|ext| m.ends_with(ext.as_str())))
            .cloned()
            .collect();
        if kept.is_empty() { matches } else { kept }
    }

    /// Whether `input` is a complete, valid entry (`test-completion`).
    pub fn test(&self, input: &str) -> bool {
        match self {
            Table::List(v) | Table::ProjectFiles(v) => v.iter().any(|c| c == input),
            Table::Buffers { names, .. } => names.iter().any(|c| c == input),
            Table::Files { cwd, home, .. } => {
                let p = expand_file_name(input, cwd, home.as_deref());
                p.exists()
            }
        }
    }

    /// Completions of `input` (`all-completions` with the active styles),
    /// as whole candidates relative to the boundary.
    pub fn all(&self, input: &str) -> Vec<String> {
        let (boundary, mut cands) = self.candidates(input);
        if let Table::Buffers { internal, .. } = self
            && !input.starts_with(' ')
        {
            cands.retain(|c| !internal.contains(c));
        }
        let prefix = &input[boundary..];
        // The first style's matches: `substring`'s for project files, which
        // include `basic`'s, else `basic`'s.
        let substring = matches!(self, Table::ProjectFiles(_));
        let first: Vec<String> = cands
            .iter()
            .filter(|c| {
                if substring {
                    c.contains(prefix)
                } else {
                    c.starts_with(prefix)
                }
            })
            .cloned()
            .collect();
        let mut matches = if !first.is_empty() {
            first
        } else {
            pcm_matches(prefix, &cands)
                .into_iter()
                .map(|(c, _)| c)
                .collect()
        };
        // `./` and `../` only when the input asks for them.
        if let Table::Files { .. } = self
            && !prefix.starts_with('.')
            && !prefix.is_empty()
        {
            matches.retain(|m| m != "./" && m != "../");
        }
        let mut m = self.filter_ignored(matches);
        m.sort();
        m.dedup();
        m
    }

    /// `completion-try-completion`: completes as far as possible.
    pub fn try_complete(&self, input: &str) -> Try {
        let (boundary, cands) = self.candidates(input);
        let head = &input[..boundary];
        let prefix = &input[boundary..];
        // substring, which also covers basic.
        if let Table::ProjectFiles(_) = self {
            let subs: Vec<String> = cands
                .iter()
                .filter(|c| c.contains(prefix))
                .cloned()
                .collect();
            if !subs.is_empty() {
                if subs.len() == 1 && subs[0] == prefix {
                    return Try::Unique;
                }
                return Try::Completed(format!("{head}{}", substring_merge(prefix, &subs)));
            }
        }
        // basic.
        let mut basic: Vec<String> = cands
            .iter()
            .filter(|c| c.starts_with(prefix))
            .cloned()
            .collect();
        if let Table::Files { .. } = self
            && !prefix.starts_with('.')
        {
            basic.retain(|m| m != "./" && m != "../");
        }
        let basic = self.filter_ignored(basic);
        if !basic.is_empty() {
            if basic.len() == 1 && basic[0] == prefix {
                return Try::Unique;
            }
            let common = common_prefix(&basic);
            return Try::Completed(format!("{head}{common}"));
        }
        // partial-completion.
        let pcm = pcm_matches(prefix, &cands);
        if pcm.is_empty() {
            return Try::NoMatch;
        }
        if pcm.len() == 1 && pcm[0].0 == prefix {
            return Try::Unique;
        }
        Try::Completed(format!("{head}{}", pcm_merge(prefix, &pcm)))
    }
}

/// The longest common prefix of `v`, on character boundaries.
pub fn common_prefix(v: &[String]) -> String {
    let Some(first) = v.first() else {
        return String::new();
    };
    let mut end = first.len();
    for s in &v[1..] {
        end = end.min(s.len());
        for ((i, a), b) in first.char_indices().zip(s.chars()) {
            if i >= end {
                break;
            }
            if a != b {
                end = i;
                break;
            }
        }
    }
    first[..end].to_string()
}

/// The longest common suffix of `v`, on character boundaries.
fn common_suffix(v: &[&str]) -> String {
    let Some(first) = v.first() else {
        return String::new();
    };
    let mut start = 0;
    for s in &v[1..] {
        let mut i = first.len();
        for (a, b) in first.chars().rev().zip(s.chars().rev()) {
            if a != b {
                break;
            }
            i -= a.len_utf8();
        }
        start = start.max(i);
    }
    first[start..].to_string()
}

/// Merges the `substring` style's matches of `input`, as Emacs's
/// `completion-pcm--merge-completions` does with the pattern that style
/// makes when point is at the end of the input. Each match splits where
/// `input` first occurs. What comes before is merged from the right:
/// their common suffix, or nothing if one match starts with the input,
/// or all of it if it's the same in every match. From the input on,
/// their common prefix.
fn substring_merge(input: &str, matches: &[String]) -> String {
    let mut before = Vec::new();
    let mut after = Vec::new();
    for m in matches {
        let i = m.find(input).unwrap_or(0);
        before.push(&m[..i]);
        after.push(m[i..].to_string());
    }
    let head = if before.iter().all(|b| *b == before[0]) {
        before[0].to_string()
    } else if before.contains(&"") {
        String::new()
    } else {
        common_suffix(&before)
    };
    head + &common_prefix(&after)
}

/// Splits a partial-completion pattern into literal words: `fi-fi` →
/// `["fi", "-fi"]`. A hole (any text) follows each word.
fn pcm_words(input: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    for c in input.chars() {
        if PCM_DELIMS.contains(&c) && !words.last().unwrap().is_empty() {
            words.push(String::new());
        }
        words.last_mut().unwrap().push(c);
    }
    words
}

/// Candidates matching the partial-completion pattern, with the text
/// each hole matched.
fn pcm_matches(input: &str, cands: &[String]) -> Vec<(String, Vec<String>)> {
    if input.is_empty() {
        return Vec::new();
    }
    let words = pcm_words(input);
    let mut out = Vec::new();
    'cand: for c in cands {
        let Some(mut rest) = c.strip_prefix(words[0].as_str()) else {
            continue;
        };
        let mut holes = Vec::new();
        for w in &words[1..] {
            let Some(i) = rest.find(w.as_str()) else {
                continue 'cand;
            };
            holes.push(rest[..i].to_string());
            rest = &rest[i + w.len()..];
        }
        holes.push(rest.to_string());
        out.push((c.clone(), holes));
    }
    out
}

/// Merges partial-completion matches: each word, followed by the common
/// prefix of what its hole matched (`completion-pcm--merge-completions`;
/// a hole whose matches differ stays empty past that prefix).
fn pcm_merge(input: &str, matches: &[(String, Vec<String>)]) -> String {
    let words = pcm_words(input);
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        out.push_str(w);
        let holes: Vec<String> = matches.iter().map(|(_, h)| h[i].clone()).collect();
        out.push_str(&common_prefix(&holes));
    }
    out
}

/// Expands a file name the way `substitute-in-file-name` then
/// `expand-file-name` do: `$VAR`, a `//` or `/~` restarting the name, `~`
/// for home, and relative names against `cwd`.
pub fn expand_file_name(input: &str, cwd: &Path, home: Option<&Path>) -> PathBuf {
    expand_file_name_literally(&substitute_in_file_name(input), cwd, home)
}

/// `expand-file-name` alone: `~` for home, and relative names against
/// `cwd`, without `substitute-in-file-name`'s `$VAR` and `//`.
pub fn expand_file_name_literally(s: &str, cwd: &Path, home: Option<&Path>) -> PathBuf {
    let path = if let Some(rest) = s.strip_prefix("~/") {
        home.map_or_else(
            || PathBuf::from(s),
            |h| h.join(rest.trim_start_matches('/')),
        )
    } else if s == "~" {
        home.map_or_else(|| PathBuf::from(s), Path::to_path_buf)
    } else if s.starts_with('/') {
        PathBuf::from(s)
    } else {
        cwd.join(s)
    };
    normalize(&path)
}

/// Removes `.` and resolves `..` lexically, as `expand-file-name` does.
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from("/")
    } else {
        out
    }
}

/// `substitute-in-file-name`: expands `$VAR` and `${VAR}`, and drops
/// everything before a `//` or `/~` (file-name shadowing).
pub fn substitute_in_file_name(s: &str) -> String {
    let start = shadow_end(s);
    let s = &s[start..];
    let mut out = String::new();
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        let rest = &s[i + 1..];
        if let Some(r) = rest.strip_prefix('$') {
            let _ = r;
            out.push('$');
            chars.next();
            continue;
        }
        let (name, len) = if let Some(r) = rest.strip_prefix('{') {
            match r.find('}') {
                Some(e) => (&r[..e], e + 2),
                None => {
                    out.push('$');
                    continue;
                }
            }
        } else {
            let n: usize = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .map(char::len_utf8)
                .sum();
            (&rest[..n], n)
        };
        if name.is_empty() {
            out.push('$');
            continue;
        }
        match std::env::var(name) {
            Ok(v) => out.push_str(&v),
            Err(_) => out.push_str(&s[i..i + 1 + len]),
        }
        for _ in 0..rest[..len].chars().count() {
            chars.next();
        }
    }
    out
}

/// The byte offset where the effective file name starts, after a `//` or
/// `/~` that makes the earlier part irrelevant (shown dimmed by
/// `file-name-shadow-mode`).
pub fn shadow_end(s: &str) -> usize {
    let b = s.as_bytes();
    let mut start = 0;
    for i in 1..b.len() {
        if b[i - 1] == b'/' && (b[i] == b'/' || b[i] == b'~') {
            start = i;
        }
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(v: &[&str]) -> Table {
        Table::List(v.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn basic_and_pcm() {
        let t = list(&[
            "find-file",
            "find-file-other-window",
            "find-alternate-file",
            "fill-paragraph",
        ]);
        assert_eq!(t.try_complete("find-f"), Try::Completed("find-file".into()));
        assert_eq!(t.try_complete("fi-fi"), Try::Completed("find-file".into()));
        assert_eq!(t.try_complete("fill-paragraph"), Try::Unique);
        assert_eq!(t.try_complete("xyz"), Try::NoMatch);
        assert_eq!(t.all("f-o"), vec!["find-file-other-window".to_string()]);
        assert_eq!(t.try_complete("fi"), Try::Completed("fi".into()));
    }

    /// Checked against Emacs 30.1's `completion-try-completion` with a
    /// `project-file` table.
    #[test]
    fn substring() {
        let t = |v: &[&str]| Table::ProjectFiles(v.iter().map(|s| s.to_string()).collect());
        let done = |s: &str| Try::Completed(s.into());
        let files = t(&["src/main.rs", "tests/main_test.rs", "README"]);
        assert_eq!(files.try_complete("main"), done("/main"));
        assert_eq!(files.try_complete(""), done(""));
        assert_eq!(
            files.all("main"),
            vec!["src/main.rs".to_string(), "tests/main_test.rs".into()]
        );
        let foo = t(&["foo1.txt", "foo2.txt"]);
        assert_eq!(foo.try_complete(""), done("foo"));
        assert_eq!(foo.try_complete("f"), done("foo"));
        assert_eq!(foo.try_complete("1"), done("foo1.txt"));
        assert_eq!(
            t(&["src/main.rs"]).try_complete("main"),
            done("src/main.rs")
        );
        assert_eq!(
            t(&["src/main.rs", "src/mainx.rs"]).try_complete("main"),
            done("src/main")
        );
        let abc = t(&["a.txt", "b.txt", "sub/c.txt"]);
        assert_eq!(abc.try_complete("c"), done("sub/c.txt"));
        assert_eq!(abc.try_complete("txt"), done(".txt"));
        // partial-completion when nothing has the input in it.
        assert_eq!(abc.try_complete("s/c"), done("sub/c.txt"));
        assert_eq!(abc.try_complete("sub/c.txt"), Try::Unique);
        assert_eq!(t(&["a.txt", "ab.txt"]).try_complete("a.txt"), Try::Unique);
        assert_eq!(
            t(&["abc-def.txt", "abc-xyz.txt"]).try_complete("c-d"),
            done("abc-def.txt")
        );
        assert_eq!(t(&["xab", "yab"]).try_complete("ab"), done("ab"));
        assert_eq!(t(&["xabc", "yabd"]).try_complete("ab"), done("ab"));
        assert_eq!(t(&["a", "ba"]).try_complete("a"), done("a"));
        assert_eq!(t(&["a", "ba"]).try_complete("x"), Try::NoMatch);
        assert_eq!(t(&["éa", "üéb"]).try_complete("b"), done("üéb"));
        assert_eq!(t(&["xéa", "yéa"]).try_complete("a"), done("éa"));
    }

    #[test]
    fn file_names() {
        assert_eq!(substitute_in_file_name("~/a//etc/x"), "/etc/x");
        assert_eq!(substitute_in_file_name("/a/b/~/c"), "~/c");
        assert_eq!(shadow_end("~/code/~/x"), 7);
        // SAFETY: tests run single-threaded for env access here.
        unsafe { std::env::set_var("GMACS_TEST_VAR", "zz") };
        assert_eq!(
            substitute_in_file_name("/x/$GMACS_TEST_VAR/${GMACS_TEST_VAR}y"),
            "/x/zz/zzy"
        );
        assert_eq!(
            expand_file_name("../b", Path::new("/a/c"), None),
            PathBuf::from("/a/b")
        );
        assert_eq!(
            expand_file_name("~/f", Path::new("/a"), Some(Path::new("/home/u"))),
            PathBuf::from("/home/u/f")
        );
    }
}
