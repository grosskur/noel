//! Makefiles, as make-mode indexes them: a `Dependencies` menu with each
//! rule, named by its targets, and a `Macro Assignment` menu with each
//! variable assigned, at the start of the line, a target's own variables
//! (`prog: CFLAGS += -g`) included. Lines that continue another are left
//! out. The rules are read from the lines, as make-mode does, so that a
//! line the grammar can't parse doesn't hide the rest.
//!
//! make-mode also takes the `.c` of a substitution reference like
//! `$(SRCS:.c=.o)` for a variable, keeps an indented rule's leading
//! spaces in its name, and indexes a recipe's lines (`FOO=bar ./configure`),
//! the lines of a `define`, and a `vpath` line with a colon in it. gmacs
//! doesn't.

use crate::Structure;

use super::Entry;
use super::generic::Menus;

const RULE: usize = 0;
const VARIABLE: usize = 1;

/// Directives, which start lines that aren't rules.
const DIRECTIVES: &[&str] = &[
    "define", "endef", "undefine", "ifeq", "ifneq", "ifdef", "ifndef", "else", "endif", "include",
    "-include", "sinclude", "export", "unexport", "override", "private", "vpath",
];

pub fn index(s: &Structure) -> Vec<Entry> {
    let mut menus = Menus::new(&[Some("Dependencies"), Some("Macro Assignment")]);
    let t = s.text;
    let mut continued = false;
    let mut defines = 0usize;
    // After a rule, until another line: lines starting with a tab are its
    // recipe.
    let mut in_rule = false;
    for l in 0..t.line_count() {
        let start = t.line_start(l);
        if start >= t.len() && l > 0 {
            break;
        }
        let line = t.slice_string(start..t.eol(start));
        let was_continued = continued;
        continued = line.ends_with('\\');
        if was_continued {
            continue;
        }
        let code = strip_comment(&line);
        let mut words = code.split_whitespace();
        let first = words.next().unwrap_or("");
        let define = first == "define"
            || (matches!(first, "override" | "export" | "private")
                && words.next() == Some("define"));
        if defines > 0 {
            match first {
                "endef" => defines -= 1,
                "define" => defines += 1,
                _ => {}
            }
            continue;
        }
        if line.starts_with('\t') && in_rule {
            continue;
        }
        if code.trim().is_empty() {
            continue;
        }
        if define {
            defines += 1;
            continue;
        }
        let conditional = matches!(
            first,
            "ifeq" | "ifneq" | "ifdef" | "ifndef" | "else" | "endif"
        );
        if !conditional {
            in_rule = false;
        }
        if !DIRECTIVES.contains(&first)
            && let Some(name) = targets(code)
        {
            menus.add(s, RULE, name.to_string(), start);
            in_rule = true;
        }
        for name in assignments(code) {
            menus.add(s, VARIABLE, name.to_string(), start);
        }
    }
    menus.finish()
}

/// `line` without its comment.
fn strip_comment(line: &str) -> &str {
    let mut prev = None;
    for (i, c) in line.char_indices() {
        if c == '#' && prev != Some('\\') {
            return &line[..i];
        }
        prev = Some(c);
    }
    line
}

/// The byte offsets of `code`'s characters outside variable references
/// (`$(...)`, `${...}`, `$x`), with the characters.
fn outside_refs(code: &str) -> Vec<(usize, char)> {
    let mut out = Vec::new();
    let mut closers: Vec<char> = Vec::new();
    let mut chars = code.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match (c, closers.last()) {
            ('$', _) => {
                match chars.peek() {
                    Some(&(_, '(')) => closers.push(')'),
                    Some(&(_, '{')) => closers.push('}'),
                    _ => {}
                }
                chars.next();
            }
            // Parentheses inside a reference nest, as make counts them.
            ('(', Some(')')) => closers.push(')'),
            ('{', Some('}')) => closers.push('}'),
            (c, Some(&close)) if c == close => {
                closers.pop();
            }
            (_, None) => out.push((i, c)),
            _ => {}
        }
    }
    out
}

/// A rule's targets: what's before the first colon outside a reference,
/// if no `=` comes first and the colon doesn't start an assignment
/// operator (`:=`, `::=`, `:::=`).
fn targets(code: &str) -> Option<&str> {
    let chars = outside_refs(code);
    let k = chars.iter().position(|&(_, c)| c == ':' || c == '=')?;
    let (colon, c) = chars[k];
    if c == '=' {
        return None;
    }
    let after: String = chars[k + 1..].iter().take(3).map(|&(_, c)| c).collect();
    if after.starts_with('=') || after.starts_with(":=") || after.starts_with("::=") {
        return None;
    }
    let name = code[..colon].trim();
    (!name.is_empty()).then_some(name)
}

/// The variables `code` assigns: at its start, after `export` or
/// `override`, and after each colon outside a reference (`prog: CFLAGS
/// += -g`, perhaps with `override`).
fn assignments(code: &str) -> Vec<&str> {
    let mut starts = vec![0];
    for directive in ["export", "override"] {
        if code.starts_with(directive) {
            starts.push(directive.len());
        }
    }
    for (i, c) in outside_refs(code) {
        if c == ':' {
            starts.push(i + 1);
            let rest = code[i + 1..].trim_start_matches([' ', '\t']);
            if let Some(r) = rest.strip_prefix("override") {
                starts.push(code.len() - r.len());
            }
        }
    }
    let mut out = Vec::new();
    for at in starts {
        if let Some(name) = assigned(&code[at..])
            && !out.contains(&name)
        {
            out.push(name);
        }
    }
    out
}

/// The variable `s` starts assigning, after spaces: a name, spaces, and
/// an operator (`=`, `:=`, `::=`, `?=`, `+=`, `!=`).
fn assigned(s: &str) -> Option<&str> {
    let s = s.trim_start_matches([' ', '\t']);
    let end = s.find([':', '#', '=', ' ', '\t']).unwrap_or(s.len());
    let mut name = &s[..end];
    let mut rest = &s[end..];
    // `FOO+=1`: the operator's first character isn't part of the name.
    if rest.starts_with('=')
        && let Some(op) = name
            .chars()
            .last()
            .filter(|c| matches!(c, '+' | '?' | '!' | '*'))
    {
        name = &name[..name.len() - op.len_utf8()];
        rest = &s[name.len()..];
    }
    if name.is_empty() {
        return None;
    }
    let rest = rest.trim_start_matches([' ', '\t']);
    let op = ["!=", "+=", "?=", "*=", ":::=", "::=", ":=", "="]
        .iter()
        .any(|op| rest.starts_with(op));
    op.then_some(name)
}
