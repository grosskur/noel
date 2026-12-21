//! Dockerfile indentation (4-space continuation and JSON-array conventions).

use super::rules::{
    self, Anchor, Comments, Matcher, Offset, Rule, Site, Table, node_is, parent_is, rule,
};
use super::{Cx, Indentation, generic};

pub(crate) fn indent(cx: &Cx) -> Indentation {
    if cx.opts.major_mode {
        return interactive(cx);
    }
    // Heredoc bodies (`RUN <<EOF ... EOF`, `COPY <<EOF ... EOF`) keep their
    // lines untouched.
    if generic::inside(cx, TABLE.keep).is_some() {
        return Indentation::Keep;
    }
    // Comments embedded inside a multi-line `RUN` shell command stay where
    // the author placed them (either column 0 or aligned with the command).
    if !cx.blank && is_embedded_comment(cx) {
        return Indentation::Keep;
    }
    // Line continuations after a line ending with `\`, skipping any
    // interstitial `#` comment lines.
    if let Some(col) = backslash_continuation(cx) {
        return Indentation::Column(col);
    }
    // Run the rule table directly without cross-instruction bracket recovery,
    // since unclosed shell punctuation inside an earlier `RUN` must not
    // indent subsequent top-level instructions.
    let site = Site::new(cx, TABLE.transparent);
    if let Some(col) = rules::column(cx, &TABLE, &site) {
        return Indentation::Column(col);
    }
    Indentation::Column(0)
}

/// In dockerfile-ts-mode, continuation lines align with the first
/// argument or shell command. Splitting an instruction without a
/// continuation leaves the new line's own indentation in place.
fn interactive(cx: &Cx) -> Indentation {
    let site = Site::new(cx, &[]);
    // The empty first line of a heredoc is still anchored to the
    // instruction's arguments. Actual body lines keep their whitespace.
    if cx.blank
        && site.parent.kind() == "heredoc_block"
        && site.parent.start_byte() + 1 == cx.start
        && let Some(argument) = site.parent.parent().and_then(|n| n.child(1))
    {
        return Indentation::Column(cx.column(argument.start_byte()));
    }
    let (child, offset) = match site.parent.kind() {
        "copy_instruction" | "env_instruction" | "expose_instruction" | "label_instruction" => {
            (1, 0)
        }
        "shell_command" => (0, 0),
        "json_string_array" => (0, 1),
        _ => return Indentation::Keep,
    };
    match site.parent.child(child) {
        Some(node) => Indentation::Column(cx.column(node.start_byte()) + offset),
        None => Indentation::Keep,
    }
}

static TABLE: Table = Table {
    rules: RULES,
    transparent: &[],
    keep: &["heredoc_block"],
    comments: Comments::Stars,
    align_in_parens: false,
};

const RULES: &[Rule] = &[
    // Closing bracket of a JSON exec-form array (`CMD [\n    "app"\n]`).
    rule(node_is(&["]"]), Anchor::ParentBol, Offset::Lvl(0)),
    // Top-level Dockerfile instructions and comments sit at column 0.
    rule(parent_is(&["source_file"]), Anchor::Column0, Offset::Lvl(0)),
    // Elements of a multi-line JSON exec-form array indent one level in.
    rule(
        parent_is(&["json_string_array"]),
        Anchor::ParentBol,
        Offset::Lvl(1),
    ),
    // Any remaining continuation inside a multi-line instruction indents one
    // level past the instruction's start line.
    rule(
        parent_is(&[
            "from_instruction",
            "run_instruction",
            "cmd_instruction",
            "label_instruction",
            "expose_instruction",
            "env_instruction",
            "add_instruction",
            "copy_instruction",
            "entrypoint_instruction",
            "volume_instruction",
            "user_instruction",
            "workdir_instruction",
            "arg_instruction",
            "onbuild_instruction",
            "stopsignal_instruction",
            "healthcheck_instruction",
            "shell_instruction",
            "maintainer_instruction",
            "cross_build_instruction",
            "shell_command",
        ]),
        Anchor::ParentBol,
        Offset::Lvl(1),
    ),
    rule(Matcher::Always, Anchor::Column0, Offset::Lvl(0)),
];

/// Whether `line` sits inside a `shell_command` (e.g. a multi-line `RUN`).
fn in_shell_command(cx: &Cx, line: usize) -> bool {
    let pos = cx.first_nonblank(line);
    let mut anc = Some(cx.smallest_at(pos));
    while let Some(a) = anc {
        if a.kind() == "shell_command" {
            return true;
        }
        anc = a.parent();
    }
    false
}

/// Whether the current line is a `#` comment sitting inside a multi-line
/// `RUN` / `CMD` / `ENTRYPOINT` shell command.
fn is_embedded_comment(cx: &Cx) -> bool {
    cx.smallest_at(cx.bol).kind() == "comment" && in_shell_command(cx, cx.line)
}

/// Indentation for a line continuing an earlier line that ends with `\`.
///
/// The first continuation line after an instruction indents one level past
/// the instruction line; subsequent lines in the same `\` chain stay at the
/// previous continuation's column, with lightweight nesting for multi-line
/// `RUN` shell scripts (argument continuations, `then`/`do`/`in`/`{`/case
/// arms, and closing `;`/`done`/`fi`/`esac`/`}`).
fn backslash_continuation(cx: &Cx) -> Option<usize> {
    let prev = prev_code_line(cx, cx.line)?;
    if !ends_with_backslash(cx, prev) {
        return None;
    }
    let level = cx.opts.offset;
    let indent = cx.line_indent(prev);
    let prev2 = prev_code_line(cx, prev).filter(|&p2| ends_with_backslash(cx, p2));
    let Some(p2) = prev2 else {
        return Some(indent + level);
    };
    if !in_shell_command(cx, prev) {
        return Some(indent);
    }

    let prev_body = line_before_backslash(cx, prev);
    let p2_body = line_before_backslash(cx, p2);
    let cur_text = if cx.blank {
        String::new()
    } else {
        cx.text
            .slice_string(cx.bol..cx.text.line_end(cx.line))
            .trim()
            .to_string()
    };

    // Closing tokens in a multi-line `RUN` shell script dedent one level
    // (or two levels for `esac` immediately after a standalone `;;`).
    if !cx.blank {
        if starts_word(&cur_text, "esac") {
            let step = if prev_body == ";;" { 2 * level } else { level };
            return Some(indent.saturating_sub(step));
        }
        if starts_word(&cur_text, "fi")
            || starts_word(&cur_text, "done")
            || starts_word(&cur_text, "else")
            || starts_word(&cur_text, "elif")
            || cur_text.starts_with('}')
            || cur_text.starts_with(')')
            || cur_text.starts_with("\\)")
            || (cur_text.starts_with(';') && !cur_text.starts_with(";;"))
        {
            return Some(indent.saturating_sub(level));
        }
    }

    // After a standalone `;;` at the end of a `case` arm, the next pattern
    // dedents back one level to align with the previous pattern.
    if prev_body == ";;" {
        return Some(indent.saturating_sub(level));
    }
    // Shell block openers, subshells, and `case` patterns indent the next line.
    if is_shell_opener(&prev_body) {
        return Some(indent + level);
    }
    // Inside a `RUN` script, a command line following a statement separator
    // (or an empty `\` separator line) that does not end with a separator
    // starts an indented argument continuation (`apk add --no-cache \`).
    if !prev_body.is_empty()
        && !prev_body.starts_with(['(', '-', '}', ')'])
        && !prev_body.starts_with("\\(")
        && !ends_with_separator(&prev_body)
        && (p2_body.is_empty() || ends_with_separator(&p2_body))
    {
        return Some(indent + level);
    }
    Some(indent)
}

fn starts_word(s: &str, kw: &str) -> bool {
    let Some(rest) = s.strip_prefix(kw) else {
        return false;
    };
    rest.is_empty()
        || !rest
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

fn ends_with_separator(s: &str) -> bool {
    s.ends_with(';')
        || s.ends_with("&&")
        || s.ends_with("||")
        || s.ends_with('|')
        || s.ends_with('{')
        || is_shell_opener(s)
}

fn is_shell_opener(s: &str) -> bool {
    let ends_kw = |kw: &str| {
        s.strip_suffix(kw).is_some_and(|before| {
            before.is_empty()
                || !before
                    .as_bytes()
                    .last()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        })
    };
    ends_kw("then")
        || ends_kw("do")
        || ends_kw("else")
        || ends_kw("in")
        || s.ends_with('{')
        || s.ends_with('(')
        || s.ends_with("\\(")
        || (s.ends_with(')') && !s.contains('('))
}

fn line_before_backslash(cx: &Cx, line: usize) -> String {
    let start = cx.first_nonblank(line);
    let end = cx.text.line_end(line);
    if start >= end {
        return String::new();
    }
    let s = cx.text.slice_string(start..end);
    s.strip_suffix('\\').unwrap_or(&s).trim_end().to_string()
}

/// Previous non-blank, non-comment line before `line`.
fn prev_code_line(cx: &Cx, line: usize) -> Option<usize> {
    let mut l = line;
    while l > 0 {
        l -= 1;
        let first = cx.first_nonblank(l);
        if first == cx.text.line_end(l) {
            continue;
        }
        if cx.text.byte_at(first) == Some(b'#') {
            continue;
        }
        return Some(l);
    }
    None
}

fn ends_with_backslash(cx: &Cx, line: usize) -> bool {
    let end = cx.text.line_end(line);
    end > cx.text.line_start(line) && cx.text.byte_at(end - 1) == Some(b'\\')
}
