//! Shell scripts, as sh-mode indexes them: an item at the top for each
//! function, defined as `function NAME` or `NAME ()` at the start of a
//! line. Bash's names may have hyphens in them.

use crate::Structure;

use super::Entry;
use super::generic::{Menus, code_lines};

pub fn index(s: &Structure, file: Option<&str>) -> Vec<Entry> {
    let bash = is_bash(s, file);
    let mut menus = Menus::new(&[None]);
    let candidate = |l: &str| l.contains('(') || l.contains("function");
    for (start, line) in code_lines(s, candidate) {
        if let Some(name) = function_name(&line, bash) {
            menus.add(s, 0, name.to_string(), start);
        }
    }
    menus.finish()
}

/// Whether sh-mode takes the script for Bash's (`sh--guess-shell`): its
/// `#!` line runs `bash`, or, without one, its name is a `.bash` or
/// `.bashrc` one, `.sh` being plain sh's. Other shells, and the shell of
/// `$SHELL` that sh-mode falls back on, index as sh does.
fn is_bash(s: &Structure, file: Option<&str>) -> bool {
    let first = s.text.slice_string(0..s.text.eol(0));
    // `auto-mode-interpreter-regexp`'s interpreter, after any `env`.
    if let Some(rest) = first.strip_prefix("#!") {
        let rest = rest.strip_prefix([' ', '\t']).unwrap_or(rest);
        let mut words = rest.split([' ', '\t']).filter(|w| !w.is_empty());
        let mut interp = words.next().unwrap_or("");
        if interp.ends_with("/bin/env") {
            interp = words.next().unwrap_or("");
        }
        return interp.rsplit('/').next() == Some("bash");
    }
    let Some(name) = file.map(|f| f.rsplit('/').next().unwrap_or(f)) else {
        return false;
    };
    // The first of `[.]sh\>` and `[.]bash\(rc\)?\>` that matches, a
    // word ending where the name does or at a non-word character.
    let at_word_end = |rest: &str| !rest.starts_with(|c: char| c.is_alphanumeric());
    let matches = |pat: &str, suffix: &str| {
        name.match_indices(pat).any(|(i, m)| {
            let rest = &name[i + m.len()..];
            at_word_end(rest) || rest.strip_prefix(suffix).is_some_and(at_word_end)
        })
    };
    !matches(".sh", "") && matches(".bash", "rc")
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\x0c')
}

/// A function name: a letter or `_`, then letters, digits and `_`, and
/// in Bash `-`.
fn name(s: &str, bash: bool) -> Option<&str> {
    let first = s.chars().next()?;
    if !(first.is_alphabetic() || first == '_') {
        return None;
    }
    let end = s
        .char_indices()
        .find(|&(_, c)| !(c.is_alphanumeric() || c == '_' || (bash && c == '-')))
        .map_or(s.len(), |(i, _)| i);
    Some(&s[..end])
}

fn function_name(line: &str, bash: bool) -> Option<&str> {
    let s = line.trim_start_matches(is_space);
    // `function NAME`, with or without `()`.
    if let Some(rest) = s.strip_prefix("function")
        && rest.starts_with(is_space)
        && let Some(n) = name(rest.trim_start_matches(is_space), bash)
    {
        return Some(n);
    }
    // `NAME ()`.
    let n = name(s, bash)?;
    s[n.len()..]
        .trim_start_matches(is_space)
        .starts_with("()")
        .then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use noel_text::Text;

    fn bash(text: &str, file: Option<&str>) -> bool {
        let text = Text::from_str(text);
        is_bash(&Structure::new(&text, None, None), file)
    }

    #[test]
    fn takes_bash_from_the_interpreter_or_else_the_name() {
        assert!(bash("#!/bin/bash\n", Some("x.sh")));
        assert!(bash("#! /usr/bin/env bash\n", None));
        assert!(!bash("#!/bin/sh\n", Some("x.bash")));
        assert!(bash("f() { :; }\n", Some("/a/x.bash")));
        assert!(bash("f() { :; }\n", Some(".bashrc")));
        assert!(!bash("f() { :; }\n", Some("x.sh")));
        assert!(!bash("f() { :; }\n", Some("x.sh.bash")));
        assert!(!bash("f() { :; }\n", Some("x.bashful")));
        assert!(!bash("f() { :; }\n", None));
    }
}
