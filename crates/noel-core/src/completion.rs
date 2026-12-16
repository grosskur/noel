//! Completion styles and tables (design §12): `basic` then
//! `partial-completion`, as Emacs's default `completion-styles` tries them,
//! with `substring` first for project files, and `basic` then
//! `substring` for buffer names, as Emacs's `completion-category-defaults`
//! has them for the `project-file` and `buffer` categories.

use std::path::{Path, PathBuf};

/// Emacs's `try-completion` result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Try {
    NoMatch,
    /// The input is the only match.
    Unique,
    /// The input can be completed to this (possibly unchanged) string,
    /// with point at the byte offset given in it.
    Completed(String, usize),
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

/// Match the keyboard's Unicode spelling to the spelling on disk. Only
/// use a single unambiguous alternative when there is no literal match.
#[cfg(target_os = "macos")]
pub(crate) fn macos_spelling<'a>(
    names: &'a [String],
    input: &str,
    prefix: bool,
    eligible: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    use unicode_normalization::UnicodeNormalization;
    use unicode_segmentation::UnicodeSegmentation;

    if input.is_ascii() {
        return None;
    }
    let len = input.graphemes(true).count();
    let mut spelling = None;
    for name in names {
        let part = if prefix {
            let end = name
                .grapheme_indices(true)
                .nth(len)
                .map_or(name.len(), |(i, _)| i);
            &name[..end]
        } else {
            name.as_str()
        };
        if part == input {
            return None;
        }
        if part.nfc().eq(input.nfc()) && eligible(name) {
            if spelling.is_some_and(|s| s != part) {
                return None;
            }
            spelling = Some(part);
        }
    }
    spelling
}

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

    fn prefix<'a>(&self, input: &'a str, _candidates: &'a [String]) -> &'a str {
        #[cfg(target_os = "macos")]
        if let Table::Files { .. } = self
            && let Some(prefix) = macos_spelling(_candidates, input, true, |_| true)
        {
            return prefix;
        }
        input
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
        let prefix = self.prefix(&input[boundary..], &cands);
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
        } else if let Table::Buffers { .. } = self {
            cands
                .iter()
                .filter(|c| c.contains(prefix))
                .cloned()
                .collect()
        } else {
            pcm_matches(prefix, &cands)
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
        let prefix = self.prefix(&input[boundary..], &cands);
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
                let (merged, pos) = substring_merge(prefix, &subs);
                return Try::Completed(format!("{head}{merged}"), head.len() + pos);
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
            let c = format!("{head}{common}");
            let len = c.len();
            return Try::Completed(c, len);
        }
        // substring, for buffer names.
        if let Table::Buffers { .. } = self {
            let subs: Vec<String> = cands
                .iter()
                .filter(|c| c.contains(prefix))
                .cloned()
                .collect();
            if subs.is_empty() {
                return Try::NoMatch;
            }
            if subs.len() == 1 && subs[0] == prefix {
                return Try::Unique;
            }
            let (merged, pos) = substring_merge(prefix, &subs);
            return Try::Completed(format!("{head}{merged}"), head.len() + pos);
        }
        // partial-completion.
        let pcm = pcm_matches(prefix, &cands);
        if pcm.is_empty() {
            return Try::NoMatch;
        }
        if pcm.len() == 1 && pcm[0] == prefix {
            return Try::Unique;
        }
        let (merged, pos) = pcm_merge(prefix, &pcm);
        Try::Completed(format!("{head}{merged}"), head.len() + pos)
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

/// A wildcard of a completion pattern, as `completion-pcm--merge-completions`
/// knows them: `any` grows from the left, `prefix` from the right, and
/// `point`, where point is, from both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wild {
    Any,
    Point,
    Prefix,
}

/// An element of a completion pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pat {
    Text(String),
    Wild(Wild),
}

/// An element of a merged pattern: also where typing a character would
/// tell the matches apart (`nonempty`).
enum Merged {
    Text(String),
    Wild(Wild),
    Nonempty,
}

/// `pattern`, with the implicit trailing `any`, as fixed text and the
/// wildcards after it (`completion-pcm--pattern->segments`), once
/// `completion-pcm--optimize-pattern` has dropped empty text and an `any`
/// before another wildcard but `prefix`.
fn segments(pattern: &[Pat]) -> Vec<(String, Vec<Wild>)> {
    let mut p: Vec<Pat> = pattern
        .iter()
        .filter(|e| !matches!(e, Pat::Text(t) if t.is_empty()))
        .cloned()
        .collect();
    p.push(Pat::Wild(Wild::Any));
    let mut opt: Vec<Pat> = Vec::new();
    for (i, e) in p.iter().enumerate() {
        let any_then_wild = *e == Pat::Wild(Wild::Any)
            && matches!(p.get(i + 1), Some(Pat::Wild(Wild::Any | Wild::Point)));
        if !any_then_wild {
            opt.push(e.clone());
        }
    }
    let mut out: Vec<(String, Vec<Wild>)> = Vec::new();
    let mut i = 0;
    while i < opt.len() {
        let mut fixed = String::new();
        while let Some(Pat::Text(t)) = opt.get(i) {
            fixed.push_str(t);
            i += 1;
        }
        let mut wilds = Vec::new();
        while let Some(Pat::Wild(w)) = opt.get(i) {
            wilds.push(*w);
            i += 1;
        }
        out.push((fixed, wilds));
    }
    out
}

/// `s` split into the text of each segment, its fixed text and what its
/// wildcards match, as the anchored regexp with a shortest group for
/// each segment's wildcards matches it. None if `s` doesn't match.
fn chop<'a>(segs: &[(String, Vec<Wild>)], s: &'a str) -> Option<Vec<&'a str>> {
    fn go<'a>(segs: &[(String, Vec<Wild>)], s: &'a str, at: usize, out: &mut Vec<&'a str>) -> bool {
        let Some(((fixed, _), rest)) = segs.split_first() else {
            return at == s.len();
        };
        if !s[at..].starts_with(fixed.as_str()) {
            return false;
        }
        let from = at + fixed.len();
        if rest.is_empty() {
            out.push(&s[at..]);
            return true;
        }
        let ends = s[from..]
            .char_indices()
            .map(|(i, _)| from + i)
            .chain([s.len()]);
        for end in ends {
            out.push(&s[at..end]);
            if go(rest, s, end, out) {
                return true;
            }
            out.pop();
        }
        false
    }
    let mut out = Vec::new();
    go(segs, s, 0, &mut out).then_some(out)
}

/// Merges matches of `pattern` as Emacs's `completion-pcm--merge-completions`
/// does, and places point as `completion-pcm--merge-try` does: at the
/// last `point` left in the merged pattern, or else at the last place
/// where typing a character would tell the matches apart, or else at the
/// last `any`, or else at the end. Returns the merged text and point, a
/// byte offset in it.
fn merge(pattern: &[Pat], matches: &[String]) -> (String, usize) {
    if let [only] = matches {
        return (only.clone(), only.len());
    }
    let segs = segments(pattern);
    let chopped: Vec<Vec<&str>> = matches.iter().filter_map(|m| chop(&segs, m)).collect();
    let mut res = Vec::new();
    for (k, (fixed, wilds)) in segs.iter().enumerate() {
        let comps: Vec<String> = chopped.iter().map(|c| c[k].to_string()).collect();
        let mut prefix = common_prefix(&comps);
        if comps.iter().all(|c| c.len() == prefix.len()) {
            res.push(Merged::Text(prefix));
            continue;
        }
        if wilds.contains(&Wild::Prefix) {
            prefix = fixed.clone();
        }
        res.push(Merged::Text(prefix.clone()));
        if comps.iter().all(|c| c.len() > prefix.len()) {
            res.push(Merged::Nonempty);
        }
        res.extend(wilds.iter().map(|w| Merged::Wild(*w)));
        let lower = prefix.to_lowercase();
        if wilds
            .iter()
            .any(|w| matches!(w, Wild::Point | Wild::Prefix))
            && !comps.iter().any(|c| c.to_lowercase() == lower)
        {
            let rests: Vec<&str> = comps.iter().map(|c| &c[prefix.len()..]).collect();
            let suffix = common_suffix(&rests);
            if !suffix.is_empty() {
                res.push(Merged::Text(suffix));
            }
        }
    }
    let last = |f: &dyn Fn(&Merged) -> bool| res.iter().rposition(f);
    let at = last(&|m| matches!(m, Merged::Wild(Wild::Point)))
        .or_else(|| last(&|m| matches!(m, Merged::Nonempty)))
        .or_else(|| last(&|m| matches!(m, Merged::Wild(Wild::Any))))
        .unwrap_or(res.len());
    let text = |ms: &[Merged]| -> String {
        ms.iter()
            .filter_map(|m| match m {
                Merged::Text(t) => Some(t.as_str()),
                _ => None,
            })
            .collect()
    };
    (text(&res), text(&res[..at]).len())
}

/// Merges the `substring` style's matches of `input`, with point at the
/// end of it: the pattern `prefix`, the input, `point`.
fn substring_merge(input: &str, matches: &[String]) -> (String, usize) {
    let pattern = [
        Pat::Wild(Wild::Prefix),
        Pat::Text(input.to_string()),
        Pat::Wild(Wild::Point),
    ];
    merge(&pattern, matches)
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

/// The partial-completion pattern of `input`, with point at its end: its
/// words with `any` between them, then `point`.
fn pcm_pattern(input: &str) -> Vec<Pat> {
    let mut pattern = Vec::new();
    for (i, w) in pcm_words(input).into_iter().enumerate() {
        if i > 0 {
            pattern.push(Pat::Wild(Wild::Any));
        }
        pattern.push(Pat::Text(w));
    }
    pattern.push(Pat::Wild(Wild::Point));
    pattern
}

/// Candidates matching the partial-completion pattern.
fn pcm_matches(input: &str, cands: &[String]) -> Vec<String> {
    if input.is_empty() {
        return Vec::new();
    }
    let segs = segments(&pcm_pattern(input));
    cands
        .iter()
        .filter(|c| chop(&segs, c).is_some())
        .cloned()
        .collect()
}

/// Merges partial-completion matches (`completion-pcm--merge-completions`).
fn pcm_merge(input: &str, matches: &[String]) -> (String, usize) {
    merge(&pcm_pattern(input), matches)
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

    /// Checked against the oracle Emacs's `completion-try-completion`.
    #[test]
    fn basic_and_pcm() {
        let t = list(&[
            "find-file",
            "find-file-other-window",
            "find-alternate-file",
            "fill-paragraph",
        ]);
        let done = |s: &str, pos: usize| Try::Completed(s.into(), pos);
        assert_eq!(t.try_complete("find-f"), done("find-file", 9));
        assert_eq!(t.try_complete("fi-fi"), done("find-file", 9));
        assert_eq!(t.try_complete("fill-paragraph"), Try::Unique);
        assert_eq!(t.try_complete("xyz"), Try::NoMatch);
        assert_eq!(t.all("f-o"), vec!["find-file-other-window".to_string()]);
        assert_eq!(t.try_complete("fi"), done("fi", 2));
        // What the hole at point matched ends the same in both.
        let ab = list(&["find-file-a.txt", "find-file-b.txt"]);
        assert_eq!(ab.try_complete("fi-fi"), done("find-file-.txt", 10));
        // Point goes where the matches first differ.
        assert_eq!(
            list(&["find-file", "fill-file"]).try_complete("f-f"),
            done("fi-file", 2)
        );
        let alpha = list(&["alpha-beta.txt", "alpha-gamma.txt"]);
        assert_eq!(alpha.try_complete("al"), done("alpha-", 6));
        assert_eq!(alpha.try_complete("a-b"), done("alpha-beta.txt", 14));
    }

    /// Checked against the oracle Emacs's `completion-try-completion` with a
    /// `project-file` table.
    #[test]
    fn substring() {
        let t = |v: &[&str]| Table::ProjectFiles(v.iter().map(|s| s.to_string()).collect());
        let done = |s: &str, pos: usize| Try::Completed(s.into(), pos);
        let files = t(&["src/main.rs", "tests/main_test.rs", "README"]);
        assert_eq!(files.try_complete("main"), done("/main.rs", 5));
        assert_eq!(files.try_complete(""), done("", 0));
        assert_eq!(
            files.all("main"),
            vec!["src/main.rs".to_string(), "tests/main_test.rs".into()]
        );
        let foo = t(&["foo1.txt", "foo2.txt"]);
        assert_eq!(foo.try_complete(""), done(".txt", 0));
        assert_eq!(foo.try_complete("f"), done("foo.txt", 3));
        assert_eq!(foo.try_complete("1"), done("foo1.txt", 8));
        assert_eq!(
            t(&["src/main.rs"]).try_complete("main"),
            done("src/main.rs", 11)
        );
        assert_eq!(
            t(&["src/main.rs", "src/mainx.rs"]).try_complete("main"),
            done("src/main.rs", 8)
        );
        let abc = t(&["a.txt", "b.txt", "sub/c.txt"]);
        assert_eq!(abc.try_complete("c"), done("sub/c.txt", 9));
        assert_eq!(abc.try_complete("txt"), done(".txt", 0));
        // partial-completion when nothing has the input in it.
        assert_eq!(abc.try_complete("s/c"), done("sub/c.txt", 9));
        assert_eq!(abc.try_complete("sub/c.txt"), Try::Unique);
        assert_eq!(t(&["a.txt", "ab.txt"]).try_complete("a.txt"), Try::Unique);
        assert_eq!(
            t(&["abc-def.txt", "abc-xyz.txt"]).try_complete("c-d"),
            done("abc-def.txt", 11)
        );
        assert_eq!(t(&["xab", "yab"]).try_complete("ab"), done("ab", 0));
        assert_eq!(t(&["xabc", "yabd"]).try_complete("ab"), done("ab", 2));
        assert_eq!(t(&["a", "ba"]).try_complete("a"), done("a", 1));
        assert_eq!(t(&["a", "ba"]).try_complete("x"), Try::NoMatch);
        assert_eq!(t(&["éa", "üéb"]).try_complete("b"), done("üéb", 5));
        assert_eq!(t(&["xéa", "yéa"]).try_complete("a"), done("éa", 0));
    }

    #[test]
    fn file_names() {
        assert_eq!(substitute_in_file_name("~/a//etc/x"), "/etc/x");
        assert_eq!(substitute_in_file_name("/a/b/~/c"), "~/c");
        assert_eq!(shadow_end("~/code/~/x"), 7);
        // SAFETY: tests run single-threaded for env access here.
        unsafe { std::env::set_var("NOEL_TEST_VAR", "zz") };
        assert_eq!(
            substitute_in_file_name("/x/$NOEL_TEST_VAR/${NOEL_TEST_VAR}y"),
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
