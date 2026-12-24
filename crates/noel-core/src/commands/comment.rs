//! Comment commands (design §15.6), as Emacs's `newcomment.el` behaves
//! with its default `comment-style` (`indent`), `comment-padding` (one
//! space) and `comment-column`: `comment-dwim`, `comment-line`,
//! `comment-region`, `uncomment-region`, `comment-kill` and `M-j`.

use noel_text::Text;

use crate::buffer::Buffer;
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::edit::{current_indentation, indent_line_to, indent_to};
use crate::display::layout::current_column;
use crate::editor::Editor;
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    let ch = CmdFlags::CHANGES;
    vec![
        cmd!(
            "comment-dwim",
            comment_dwim,
            ch | CmdFlags::HANDLES_PROMPT,
            "ARG",
            "Comment or uncomment the active region, or add or align this line's\ncomment. On a blank line, start a comment at the indentation. With a\nprefix argument outside a region, kill the comments on that many lines."
        ),
        cmd!(
            "comment-line",
            comment_line,
            ch | CmdFlags::HANDLES_PROMPT,
            "N",
            "Comment or uncomment this line, or the lines of the active region, and\nmove to the next line. With a prefix argument, N lines; negative goes up."
        ),
        cmd!(
            "comment-region",
            comment_region_cmd,
            ch,
            "BEG END &optional ARG",
            "Comment each nonblank line in the region, at the region's indentation.\nWith \\[universal-argument], uncomment instead."
        ),
        cmd!(
            "uncomment-region",
            uncomment_region_cmd,
            ch,
            "BEG END &optional ARG",
            "Remove the comment markers from each line in the region."
        ),
        cmd!(
            "comment-or-uncomment-region",
            comment_or_uncomment_region_cmd,
            ch,
            "BEG END &optional ARG",
            "Uncomment the region if it is all comments; otherwise comment it."
        ),
        cmd!(
            "comment-kill",
            comment_kill_cmd,
            ch,
            "ARG",
            "Kill this line's comment, or the comments on ARG lines."
        ),
        cmd!(
            "comment-indent",
            comment_indent_cmd,
            ch,
            "&optional CONTINUE",
            "Align this line's comment to `comment-column', or start one there."
        ),
        cmd!(
            "default-indent-new-line",
            default_indent_new_line,
            ch,
            "&optional SOFT FORCE",
            "Break the line here and indent the new one, continuing the comment if\npoint is in one."
        ),
    ]
}

/// A buffer's comment syntax, from its language (design §15.1).
#[derive(Clone, Debug)]
struct Syntax {
    /// `comment-start` and `comment-end`.
    start: String,
    end: String,
    /// What starts a comment: `//` and `/*` in C-like languages.
    starters: Vec<String>,
    /// Characters that open strings, which hide comment starters.
    quotes: &'static str,
}

/// The comment syntax, asking for a comment starter if the mode has none,
/// as `comment-normalize-vars` does.
fn syntax(ed: &mut Editor) -> Result<Syntax, CmdError> {
    // Strings come from the syntax tree while it matches the text.
    ed.update_syntax();
    normalize_comments(ed);
    if let Some(s) = known_syntax(ed) {
        return Ok(s);
    }
    let cs = ed.read_string(
        "No comment syntax is defined.  Use: ",
        None,
        crate::minibuffer::HistKind::Minibuffer,
    )?;
    if cs.is_empty() {
        return Err(CmdError::user("No comment syntax defined"));
    }
    ed.cur_mut().comment_start = Some(cs);
    known_syntax(ed).ok_or_else(|| CmdError::user("No comment syntax defined"))
}

/// Side effects of `comment-normalize-vars`, including the comment
/// and paragraph settings inherited from MHTML's embedded languages.
fn normalize_comments(ed: &mut Editor) {
    use noel_syntax::Lang;
    if ed.cur().mode.lang() == Some(Lang::Sql) {
        ed.cur_mut().sql_comments_normalized = true;
    }
    if ed.cur().mode.lang() == Some(Lang::Php) && ed.cur().php_comment_use_syntax.is_none() {
        let use_syntax = ed.lang_at(ed.point()) == Some(Lang::Php);
        ed.cur_mut().php_comment_use_syntax = Some(use_syntax);
    }
    if ed.cur().mode.lang() == Some(Lang::Mhtml) {
        ed.scan_page_syntax();
        let lang = ed.cur().lang_at(ed.point());
        ed.cur_mut().style_comment_starts = lang == Some(Lang::Css);
        if lang == Some(Lang::JavaScript) {
            ed.cur_mut().script_comment_breaks = true;
        }
    }
}

fn inline_expression(ed: &Editor) -> Option<std::ops::Range<usize>> {
    let buf = ed.cur();
    // HEEx uses HTML comments across an entire line, even when
    // point is in an embedded Elixir expression.
    if buf.mode.lang() == Some(noel_syntax::Lang::Heex) {
        return None;
    }
    let syntax = buf.syntax.as_ref()?;
    if let Some(region) = use_region(ed) {
        let (_, r) = syntax.inline_expression(&buf.text, region.start)?;
        return (region.end <= r.end).then_some(r);
    }
    syntax
        .inline_expression(&buf.text, ed.point())
        .map(|(_, r)| r)
}

pub(super) fn comment_lang(buf: &Buffer, pos: usize) -> Option<noel_syntax::Lang> {
    use noel_syntax::Lang;
    match (buf.mode.lang(), buf.lang_at(pos)) {
        (Some(Lang::Heex), Some(Lang::Elixir)) => Some(Lang::Heex),
        (_, lang) => lang,
    }
}

/// The comment syntax, if the buffer has one.
fn known_syntax(ed: &Editor) -> Option<Syntax> {
    if let Some(cs) = &ed.cur().comment_start {
        // A user can give a blank or tab as the entire delimiter.
        // Removing padding must never leave an empty search string.
        let trimmed = cs.trim_end();
        let token = if trimmed.is_empty() {
            cs.as_str()
        } else {
            trimmed
        };
        return Some(Syntax {
            start: cs.clone(),
            end: String::new(),
            starters: vec![token.to_string()],
            quotes: "\"'",
        });
    }
    // In mhtml-ts-mode, that of the language point is in.
    let expression = inline_expression(ed);
    let lang = comment_lang(
        ed.cur(),
        expression.as_ref().map_or(ed.point(), |r| r.start),
    )?;
    let info = lang.info();
    let start = info.comment_start?;
    // A line comment would swallow the closing template delimiter.
    let inline = expression.is_some();
    let (start, end) = match (lang, ed.cur().block_comments) {
        (noel_syntax::Lang::Tsx, _) if ed.cur().structure().jsx_comment_at(ed.point()) => {
            ("{/* ", " */}")
        }
        (noel_syntax::Lang::C | noel_syntax::Lang::Cpp, Some(true)) => ("/* ", " */"),
        (noel_syntax::Lang::C | noel_syntax::Lang::Cpp, Some(false)) => ("// ", ""),
        (noel_syntax::Lang::JavaScript | noel_syntax::Lang::TypeScript, _) if inline => {
            ("/* ", " */")
        }
        _ => (start, info.comment_end),
    };
    // JSX inserts braces around a block comment. Searches and
    // alignment use the JavaScript starter inside those braces.
    let first = if start == "{/* " {
        "/*"
    } else {
        start.trim_end()
    }
    .to_string();
    let mut starters = vec![first.clone()];
    use noel_syntax::Lang::*;
    if matches!(
        lang,
        C | Cpp
            | CSharp
            | Dart
            | Scala
            | Go
            | Java
            | Kotlin
            | Php
            | Rust
            | JavaScript
            | TypeScript
            | Tsx
            | Json
            | Hcl
            | Terraform
            | Swift
            | Scss
            | Prisma
            | Typst
            | Odin
            | Glsl
            | Wgsl
    ) {
        for s in ["//", "/*"] {
            if !starters.iter().any(|x| x == s) {
                starters.push(s.to_string());
            }
        }
    }
    if matches!(lang, Nix | Sql) {
        starters.push("/*".to_string());
    }
    if lang == Haskell {
        starters.push("{-".to_string());
    }
    if lang == Html
        && ed.cur().mode.lang() == Some(Php)
        && ed.cur().php_comment_use_syntax == Some(true)
    {
        starters.extend(["//", "/*", "#"].map(String::from));
    } else if lang == Php {
        starters.push("#".to_string());
    }
    // A query's or Clojure's comment is `;;` on a line of its own, as in Lisp,
    // and may be `;`.
    if matches!(lang, Query | Clojure) {
        starters.push(";".to_string());
    }
    let quotes = match lang {
        JavaScript | TypeScript | Tsx | Astro | Nu | Odin => "\"'`",
        Rego => "\"`",
        Rust | C | Proto | Json | Nix | Hcl | Terraform | Make | Query | Cmake | Html | Swift
        | Graphql | Prisma | Typst | Haskell | Ocaml | OcamlInterface | Clojure | Gleam | Glsl => {
            "\""
        }
        Latex | Wgsl => "",
        _ => "\"'",
    };
    Some(Syntax {
        start: start.to_string(),
        end: end.to_string(),
        starters,
        quotes,
    })
}

/// `comment-padright`: the starter followed by `comment-padding`, unless
/// it already ends in a space.
fn padright(s: &str) -> String {
    if s.ends_with([' ', '\t', '\n']) || s.is_empty() {
        s.to_string()
    } else {
        format!("{s} ")
    }
}

/// `comment-padleft`: `comment-padding` before the ender.
fn padleft(s: &str) -> String {
    if s.is_empty() || s.starts_with(' ') {
        s.to_string()
    } else {
        format!(" {s}")
    }
}

/// Comment commands and paragraph filling use Elixir's syntax table.
/// An interpolation remains within its quotes. A heredoc's body lies
/// outside the quote pairs in its opening and closing delimiters.
pub(super) fn elixir_quote_at(st: &noel_syntax::Structure, pos: usize) -> Option<bool> {
    if st.lang != Some(noel_syntax::Lang::Elixir) {
        return None;
    }
    let mut node = st.tree?.root_node().descendant_for_byte_range(pos, pos);
    while let Some(n) = node {
        // A sigil need not use quotes. A hash can start a comment
        // inside the contents of an unquoted sigil.
        if n.kind() == "sigil" && n.start_byte() < pos && pos < n.end_byte() {
            let delimiter = n.child_by_field_name("quoted_start")?;
            return Some(matches!(delimiter.kind(), "\"" | "'"));
        }
        if matches!(n.kind(), "string" | "charlist") && n.start_byte() < pos && pos < n.end_byte() {
            let triple = st.text.starts_with_at(n.start_byte(), "\"\"\"")
                || st.text.starts_with_at(n.start_byte(), "'''");
            return Some(!triple || pos == n.start_byte() + 1 || pos + 2 == n.end_byte());
        }
        node = n.parent();
    }
    None
}

/// Whether `pos` is inside a string: from the syntax tree, or without
/// one, judged from the quote characters before it on the line.
fn in_string(st: &noel_syntax::Structure, pos: usize, quotes: &str) -> bool {
    use noel_syntax::{Context, Lang};
    if let Some(quoted) = elixir_quote_at(st, pos) {
        return quoted;
    }
    if st.shell_variable_redirect(pos) {
        return st.open_quote_on_line(pos, "\"'").is_some();
    }
    // These modes use a textual // search, including in strings.
    if matches!(st.lang, Some(Lang::Proto | Lang::GoWork)) {
        return false;
    }
    if st.lang == Some(Lang::Starlark) {
        return st.context_at(pos) == Context::String;
    }
    if let Some(tree) = st.tree {
        if st.context_at(pos) == Context::String
            // A broken block comment opener can be parsed as the
            // start of a regular expression. Its slash is at the
            // boundary, the star inside the pattern.
            || (st.lang == Some(Lang::JavaScript)
                && st.text.starts_with_at(pos, "/*")
                && st.context_at(pos + 1) == Context::String)
        {
            return true;
        }
        if !tree.root_node().has_error()
            || !matches!(
                st.lang,
                Some(
                    Lang::Ruby
                        | Lang::Elixir
                        | Lang::Json
                        | Lang::Toml
                        | Lang::TypeScript
                        | Lang::JavaScript
                        | Lang::Tsx
                )
            )
        {
            return false;
        }
    }
    if matches!(st.lang, Some(Lang::Json | Lang::Toml))
        || (st.lang == Some(Lang::Elixir) && st.tree.is_some())
    {
        return st.open_damaged_string(st.text.point_min()..pos).is_some();
    }
    st.open_quote_on_line(pos, quotes).is_some_and(|start| {
        // Alignment checks the previous line immediately after an
        // insertion, before the tree is available again. A closing
        // heredoc delimiter there does not quote a trailing hash.
        st.lang != Some(Lang::Elixir)
            || start < 2
            || st.text.char_before(start) != st.text.char_at(start)
            || st.text.char_before(start - 1) != st.text.char_at(start)
    })
}

/// `comment-search-forward`: the first comment between `from` and
/// `limit`, as its start and the position after the starter and the
/// whitespace after it.
fn comment_search_forward(
    b: &Buffer,
    syn: &Syntax,
    from: usize,
    limit: usize,
) -> Option<(usize, usize)> {
    let structure = b.structure();
    let t = &b.text;
    let mut pos = from.max(t.point_min());
    let limit = limit.min(t.point_max());
    // A starter supplied at the "No comment syntax" prompt also
    // supplies the search regexp. Only a nonempty match can delimit
    // a comment. In particular, a zero-width regexp cannot advance
    // the scan in uncomment-region.
    if b.comment_start.is_some() {
        let re = noel_text::Regex::new(&syn.starters[0], false).ok()?;
        let found = t.search_forward(&re, pos, t.rope().floor_char_boundary(limit))?;
        return (found.start() < found.end()).then_some((found.start(), found.end()));
    }
    // CMake can escape a hash. In Make it can be part of a word
    // or inside a continued comment on the next line.
    if matches!(
        structure.lang,
        Some(noel_syntax::Lang::Make | noel_syntax::Lang::Cmake)
    ) {
        if !t
            .chars_from(pos)
            .take_while(|&(p, _)| p < limit)
            .any(|(_, c)| c == '#')
        {
            return None;
        }
        pos = structure.comment_between(pos, limit)?.start;
    }
    while pos < limit {
        if let Some(st) = syn
            .starters
            .iter()
            .find(|s| pos + s.len() <= limit && t.starts_with_at(pos, s))
            && !(st == "#" && structure.shell_symbol_hash(pos))
            // PHP attributes open with #[, not a line comment.
            && !(st == "#" && b.mode.lang() == Some(noel_syntax::Lang::Php) && t.starts_with_at(pos, "#["))
            && !in_string(&structure, pos, syn.quotes)
        {
            // The starter's last character may repeat (`##`, `///`,
            // `/**`), then whitespace: a `/**/` is all starter but for
            // its `/`. SGML, Protobuf and go.work use exactly one starter.
            let rep = st.chars().last().unwrap();
            let mut end = pos + st.len();
            // In an HTML island a PHP comment can still be found
            // syntactically, but the HTML starter regexp won't match
            // the whitespace following its delimiter.
            if (syn.start.starts_with("<!--") && st != "<!--")
                || (structure.lang == Some(noel_syntax::Lang::Sql) && st == "/*")
            {
                return Some((pos, end));
            }
            if !st.starts_with("<!--")
                && !matches!(
                    structure.lang,
                    Some(noel_syntax::Lang::Proto | noel_syntax::Lang::GoWork)
                )
            {
                for (p, c) in t.chars_from(end) {
                    if p >= limit || c != rep {
                        break;
                    }
                    end = p + c.len_utf8();
                }
            }
            // bazel-mode's `comment-start-skip` matches #+ alone.
            if structure.lang == Some(noel_syntax::Lang::Starlark) {
                return Some((pos, end));
            }
            for (p, c) in t.chars_from(end) {
                if p >= limit || !(c == ' ' || c == '\t') {
                    break;
                }
                end = p + c.len_utf8();
            }
            // In a comment with nothing in it, back to the middle of the
            // blanks before its ender, as `comment-indent` goes: between
            // the two of `/*  */`, and before the one of `/* */`.
            let end_tok = match st {
                s if s.starts_with("/*") => "*/",
                s if s.starts_with("<!--") => "-->",
                _ => syn.end.trim(),
            };
            if !end_tok.is_empty() && t.starts_with_at(end, end_tok) {
                let blanks = t
                    .chars_before(end)
                    .take_while(|&(p, _)| p >= t.point_min())
                    .take_while(|&(_, c)| c == ' ' || c == '\t')
                    .count();
                end -= blanks - blanks / 2;
            }
            return Some((pos, end));
        }
        pos = t.next_char_pos(pos);
    }
    None
}

/// `comment-forward` from a comment's start: past its end, which for a
/// line comment is the newline.
fn comment_end_pos(t: &Text, start: usize) -> usize {
    if t.starts_with_at(start, "/*") {
        let mut p = start + 2;
        while p < t.point_max() {
            if t.starts_with_at(p, "*/") {
                return (p + 2).min(t.point_max());
            }
            p = t.next_char_pos(p);
        }
        return t.point_max();
    }
    if t.starts_with_at(start, "<!--") {
        let mut p = start + 4;
        while p < t.point_max() {
            if t.starts_with_at(p, "-->") {
                return (p + 3).min(t.point_max());
            }
            p = t.next_char_pos(p);
        }
        return t.point_max();
    }
    let e = t.line_limit(start);
    if e < t.point_max() { e + 1 } else { e }
}

fn line_blank(t: &Text, pos: usize) -> bool {
    let bol = t.line_beginning(pos);
    t.slice_string(bol..t.line_limit(bol)).trim().is_empty()
}

/// The line's indentation (`current-indentation`).
fn indentation(ed: &Editor, pos: usize) -> usize {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    current_indentation(t, t.line_beginning(pos), tw)
}

fn column(ed: &Editor, pos: usize) -> usize {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    current_column(&ed.cur().text, pos, tw)
}

/// `indent-according-to-mode`.
fn indent_according_to_mode(ed: &mut Editor) -> CmdResult {
    crate::commands::edit::indent_according_to_mode(ed)
}

/// `comment-choose-indent`: a column for a comment after code, near
/// `indent` but keeping its text within `fill-column` and lining up with
/// the comments around it. Point is at the comment start.
fn comment_choose_indent(ed: &Editor, syn: &Syntax, indent: usize) -> usize {
    let pt = ed.point();
    let t = &ed.cur().text;
    let fill = ed.get::<s::FillColumn>().max(0) as usize;
    let col = column(ed, pt);
    let eol_col = column(ed, t.line_limit(pt));
    let mut max = (col + fill).saturating_sub(eol_col);
    let before = t
        .chars_before(pt)
        .take_while(|&(p, _)| p >= t.point_min())
        .take_while(|&(_, c)| c == ' ' || c == '\t')
        .last()
        .map_or(pt, |(p, _)| p);
    let min = if before == t.line_beginning(pt) {
        0
    } else {
        // `comment-inline-offset` is 1.
        column(ed, before) + 1
    };
    // A doubled Bazel or CMake starter is indented like code. On an existing
    // line of code this leaves only the inline offset.
    if matches!(
        ed.cur().mode.lang(),
        Some(noel_syntax::Lang::Starlark | noel_syntax::Lang::Cmake)
    ) && t.starts_with_at(pt, "##")
    {
        return min;
    }
    if max < min {
        max = min;
    }
    let indent = indent.min(max);
    // A comment on the line before, if it fits, sets the column.
    let line = t.line_of(pt);
    if line > t.line_of(t.point_min()) {
        let prev = t.clip(t.line_start(line - 1));
        if let Some((cs, _)) = comment_search_forward(ed.cur(), syn, prev, t.line_limit(prev)) {
            let other = column(ed, cs);
            if other <= max && other >= min {
                return other;
            }
        }
    }
    let (mut min, mut max) = (min, max);
    let mut l = line + 1;
    while l <= t.line_of(t.point_max()) {
        let start = t.line_start(l);
        let Some((cs, _)) = comment_search_forward(ed.cur(), syn, start, t.line_limit(start))
        else {
            break;
        };
        let ocol = column(ed, cs);
        let omax = (ocol + fill).saturating_sub(column(ed, t.line_limit(start)));
        let obefore = t
            .chars_before(cs)
            .take_while(|&(p, _)| p >= t.point_min())
            .take_while(|&(_, c)| c == ' ' || c == '\t')
            .last()
            .map_or(cs, |(p, _)| p);
        let omin = column(ed, obefore) + 1;
        if omax >= min && omin <= max {
            min = min.max(omin);
            max = max.min(omax);
        } else {
            break;
        }
        l += 1;
    }
    min.max(max.min(indent))
}

/// An unfinished C comment can be an error node. Follow its
/// continuation stars back to the line that opened the comment.
fn unfinished_c_comment(ed: &Editor, syn: &Syntax, mut bol: usize) -> bool {
    if !matches!(
        ed.cur().mode.lang(),
        Some(
            noel_syntax::Lang::C
                | noel_syntax::Lang::Cpp
                | noel_syntax::Lang::Css
                | noel_syntax::Lang::Java
                | noel_syntax::Lang::JavaScript
        )
    ) {
        return false;
    }
    let t = &ed.cur().text;
    // An unclosed block can contain lines without continuation stars.
    // The C grammar may see another /* on this line as an operator.
    let st = ed.cur().structure();
    if matches!(
        st.lang,
        Some(
            noel_syntax::Lang::C
                | noel_syntax::Lang::Css
                | noel_syntax::Lang::Java
                | noel_syntax::Lang::JavaScript
        )
    ) && bol < t.point_max()
        && st.unfinished_block_comment(bol).is_some()
    {
        return true;
    }
    while bol > t.point_min()
        && t.byte_at(super::motion::skip_whitespace(t, bol, t.line_limit(bol))) == Some(b'*')
    {
        let prev = t.line_beginning(bol - 1);
        if let Some((start, _)) = comment_search_forward(ed.cur(), syn, prev, bol - 1) {
            return t.starts_with_at(start, "/*") && comment_end_pos(t, start) > bol;
        }
        bol = prev;
    }
    false
}

/// `comment-indent`: aligns this line's comment, or starts one at
/// `comment-column`, leaving point at the comment's text.
fn comment_indent(ed: &mut Editor) -> CmdResult {
    let syn = syntax(ed)?;
    let pt = ed.point();
    let t = &ed.cur().text;
    let bol = t.line_beginning(pt);
    let eol = t.line_limit(pt);
    if let Some(range) = inline_expression(ed) {
        let end = eol.min(range.end);
        if let Some((_, pos)) = comment_search_forward(ed.cur(), &syn, bol.max(range.start), end) {
            ed.set_point(pos);
        } else {
            let code = t.slice_string(bol.max(range.start)..end);
            ed.set_point(end - (code.len() - code.trim_end().len()));
            if !code.trim().is_empty() {
                ed.insert(" ")?;
            }
            ed.insert(&syn.start)?;
            let content = ed.point();
            // For a line comment, keep the closing delimiter
            // on a line of its own when it immediately follows the code.
            if syn.end.is_empty() && range.end <= eol {
                ed.insert("\n")?;
            } else {
                ed.insert(&syn.end)?;
            }
            ed.set_point(content);
        }
        return Ok(());
    }
    let mut found = comment_search_forward(ed.cur(), &syn, bol, eol);
    // In CMake only the first two hashes belong to the starter.
    // A heading with three or more hashes goes to the left margin.
    let mut heading = false;
    if ed.cur().mode.lang() == Some(noel_syntax::Lang::Cmake)
        && let Some((at, _)) = found
        && t.starts_with_at(at, "###")
    {
        found = Some((at, at + 2));
        heading = true;
    }
    // A syntactic comment whose opening delimiter isn't recognized by
    // the mode's starter regexp requires looking before the line.
    if bol == ed.point_min()
        && (syn.start.starts_with("<!--") || ed.cur().mode.lang() == Some(noel_syntax::Lang::Sql))
        && found.is_some_and(|(p, _)| !ed.cur().text.starts_with_at(p, syn.start.trim_end()))
    {
        ed.set_point(bol);
        return Err(CmdError::user("Beginning of buffer"));
    }
    // Neither Lua's long brackets nor Protobuf's /* ... */ comments
    // affect their modes' syntax tables. HTML and HEEx search the
    // current line for an opener even inside a multiline comment.
    let line_only = matches!(
        ed.cur().mode.lang(),
        Some(
            noel_syntax::Lang::Lua
                | noel_syntax::Lang::Proto
                | noel_syntax::Lang::Html
                | noel_syntax::Lang::Heex
                | noel_syntax::Lang::Mhtml
        )
    );
    if !line_only
        && (found.is_none()
            || matches!(
                ed.cur().mode.lang(),
                Some(noel_syntax::Lang::C | noel_syntax::Lang::Java)
            ))
        && (unfinished_c_comment(ed, &syn, bol)
            || (bol > ed.point_min()
                && ed
                    .cur()
                    .structure()
                    .ruby_heredoc_comment(t.line_beginning(bol - 1))
                    .is_some())
            || matches!(
                ed.structure().literal_at(bol),
                Some((noel_syntax::Context::Comment, r))
                if r.start >= ed.point_min() && (found.is_none() || r.start < bol)
            ))
    {
        indent_according_to_mode(ed)?;
        let e = ed.cur().text.line_limit(ed.point());
        ed.set_point(e);
        return Ok(());
    }
    // `sgml-comment-indent`, the HTML modes' `comment-indent-function`,
    // answers 0: a single space after code, and the left margin for a
    // comment alone on its line, however its line would be indented.
    let flush_left = heading
        || ed
            .cur()
            .mode
            .lang()
            .is_some_and(noel_syntax::Lang::is_markup);
    let comment_column = ed.get::<s::CommentColumn>().max(0) as usize;
    let wanted = if flush_left { 0 } else { comment_column };
    let (begpos, cpos) = match found {
        Some(f) => f,
        None => {
            ed.set_point(eol);
            // To `comment-column`, and then a space if the code reaches
            // that far and nothing blank is before the comment: a
            // space, where `indent-to` would make a tab of one that
            // ends at a tab stop.
            indent_to(ed, comment_column, 0)?;
            let p = ed.point();
            if !matches!(ed.cur().text.char_before(p), None | Some('\n' | '\t' | ' ')) {
                ed.insert(" ")?;
            }
            let begpos = ed.point();
            let starter = syn.start.clone();
            ed.insert(&starter)?;
            let cpos = ed.point();
            let ender = syn.end.clone();
            ed.insert(&ender)?;
            (begpos, cpos)
        }
    };
    // Alignment searches the preceding line too. If the first line
    // starts a SQL block comment, leave the new starter inserted and
    // point just before it, where the alignment failed.
    if ed.cur().mode.lang() == Some(noel_syntax::Lang::Sql)
        && bol > ed.point_min()
        && ed.cur().text.line_beginning(bol - 1) == ed.point_min()
        && comment_search_forward(ed.cur(), &syn, ed.point_min(), bol - 1)
            .is_some_and(|(p, _)| ed.cur().text.starts_with_at(p, "/*"))
        && !ed.cur().text.slice_string(bol..begpos).trim().is_empty()
    {
        ed.set_point(begpos);
        return Err(CmdError::user("Beginning of buffer"));
    }
    let cmark = ed
        .cur_mut()
        .text
        .add_marker(cpos, noel_text::Insertion::StayBefore);
    ed.set_point(begpos);
    // `comment-indent-default`: a comment after code goes to
    // `comment-column`; one alone on its line is indented like code.
    // A user-supplied regexp can match the indentation itself.
    // Align such a match at comment-column, even when the regexp
    // also matches column zero of the preceding line.
    let t = &ed.cur().text;
    let at_margin = t
        .slice_string(t.line_beginning(begpos)..begpos)
        .trim()
        .is_empty();
    let in_indent = at_margin
        && ed.cur().comment_start.is_some()
        && matches!(t.char_at(begpos), Some(' ' | '\t'));
    let alone = at_margin && !in_indent;
    let result = if alone && !flush_left {
        indent_according_to_mode(ed)
    } else {
        if ed.cur().mode.lang() == Some(noel_syntax::Lang::Ruby) {
            // Inserting a starter invalidated the previous line's
            // syntax information. Its hash can be a heredoc interpolation.
            ed.update_syntax();
        }
        let indent = if alone || in_indent {
            wanted
        } else {
            comment_choose_indent(ed, &syn, wanted)
        };
        let col = column(ed, ed.point());
        if col != indent {
            let t = &ed.cur().text;
            let p = ed.point();
            let ws_start = t
                .chars_before(p)
                .take_while(|&(p, _)| p >= t.point_min())
                .take_while(|&(_, c)| c == ' ' || c == '\t')
                .last()
                .map_or(p, |(q, _)| q);
            // Remove the old padding forward. When M-; starts just
            // after the code, undo leaves point before that padding.
            ed.set_point(ws_start);
            ed.replace(ws_start..p, "")
                .and_then(|_| indent_to(ed, indent, 0))
        } else {
            Ok(())
        }
    };
    let c = ed.cur().text.marker_pos(cmark);
    ed.cur_mut().text.remove_marker(cmark);
    result?;
    ed.set_point(c);
    Ok(())
}

pub fn comment_indent_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    comment_indent(ed)
}

/// `comment-kill`: kills the comments on `n` lines from this one.
fn comment_kill(ed: &mut Editor, n: i64, has_arg: bool) -> CmdResult {
    let syn = syntax(ed)?;
    for _ in 0..n.max(1) {
        let pt = ed.point();
        let t = &ed.cur().text;
        let bol = t.line_beginning(pt);
        if let Some((cs, _)) = comment_search_forward(ed.cur(), &syn, bol, t.line_limit(bol)) {
            let start = t
                .chars_before(cs)
                .take_while(|&(p, _)| p >= t.point_min())
                .take_while(|&(_, c)| c == ' ' || c == '\t')
                .last()
                .map_or(cs, |(p, _)| p);
            let end = comment_end_pos(t, cs);
            let end = if end > 0 && t.line_beginning(end) == end && end > start {
                end - 1
            } else {
                end
            };
            let mark = ed
                .cur_mut()
                .text
                .add_marker(pt, noel_text::Insertion::StayBefore);
            let r = crate::commands::kill::kill_region_between(ed, start, end).and_then(|_| {
                // CMake's line comment motion crosses the newline.
                // Keep that line break, but reindent the following line.
                let after = if ed.cur().mode.lang() == Some(noel_syntax::Lang::Cmake)
                    && ed.cur().text.char_at(start) == Some('\n')
                {
                    ed.cur().text.next_char_pos(start)
                } else {
                    start
                };
                ed.set_point(after);
                indent_according_to_mode(ed)
            });
            let p = ed.cur().text.marker_pos(mark);
            ed.cur_mut().text.remove_marker(mark);
            r?;
            ed.set_point(p);
        }
        if has_arg {
            let t = &ed.cur().text;
            let pt = ed.point();
            let e = t.line_limit(pt);
            ed.set_point(if e < t.point_max() { e + 1 } else { e });
        }
    }
    Ok(())
}

pub fn comment_kill_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    comment_kill(ed, arg.count(), !arg.is_none())
}

/// Moves `beg..end` in to whole lines with text (`comment-region-default-1`).
fn trim_region(t: &Text, beg: usize, end: usize) -> (usize, usize) {
    let mut b = beg;
    for (p, c) in t.chars_from(beg) {
        if !matches!(c, ' ' | '\t' | '\n' | '\r') {
            b = p;
            break;
        }
        b = p + c.len_utf8();
    }
    let b = beg.max(t.line_beginning(b.min(t.point_max())));
    let mut e = end;
    for (p, c) in t.chars_before(end) {
        if !matches!(c, ' ' | '\t' | '\n' | '\r') {
            e = p + c.len_utf8();
            break;
        }
        e = p;
    }
    let e = end.min(t.line_limit(e));
    (b, e)
}

/// `comment-region` with the default style: each nonblank line gets the
/// comment start at the region's least indentation, and the comment end
/// at its end.
fn comment_region(ed: &mut Editor, beg: usize, end: usize, arg: PrefixArg) -> CmdResult {
    // Commenting announces changes through the end of the last
    // line, including its newline. Uncommenting uses the exact range.
    let limit = (ed.cur().text.line_limit(end) + 1).min(ed.text_len());
    combined(ed, beg..limit, |ed| comment_region_1(ed, beg, end, arg))
}

/// Runs `f` with its changes one combined change to undo, as Emacs's
/// `comment-region-default` and `uncomment-region-default` make theirs
/// with `combine-change-calls`: undoing it and then redoing puts point
/// back where it was before the undo, and not at the change.
fn combined(
    ed: &mut Editor,
    range: std::ops::Range<usize>,
    f: impl FnOnce(&mut Editor) -> CmdResult,
) -> CmdResult {
    let mark = ed.cur().text.undo_mark(range);
    let r = f(ed);
    ed.cur_mut().text.undo_combine_since(mark);
    r
}

fn comment_region_1(ed: &mut Editor, beg: usize, end: usize, arg: PrefixArg) -> CmdResult {
    let syn = syntax(ed)?;
    let (beg, end) = (beg.min(end), beg.max(end));
    let (beg, end) = trim_region(&ed.cur().text, beg, end);
    if beg >= end {
        return Err(CmdError::user("Nothing to comment"));
    }
    if arg.is_raw() {
        return uncomment_region(ed, beg, end);
    }
    if arg.is_num() && arg.count() < 0 {
        return uncomment_region(ed, beg, end);
    }
    // Unlike comment-indent, commenting a region needs a nonblank
    // delimiter to pad and repeat. Keep the answer for later M-; calls.
    if syn.start.trim().is_empty() {
        return Err(CmdError::user("Wrong type argument: stringp, nil"));
    }
    let saved = ed.point();
    let pmark = ed
        .cur_mut()
        .text
        .add_marker(saved, noel_text::Insertion::StayBefore);
    let result = comment_region_internal(ed, beg, end, &syn);
    let p = ed.cur().text.marker_pos(pmark);
    ed.cur_mut().text.remove_marker(pmark);
    ed.set_point(p);
    result
}

/// `comment-region-internal` for the `indent` style. The region is
/// commented as if it were all the text there is, as Emacs narrows to
/// it: a first line that starts after other text gets its starter there
/// and a last line that ends before other text its ender there, and
/// what follows a comment that ends with its line goes on a line of its
/// own.
fn comment_region_internal(ed: &mut Editor, beg: usize, end: usize, syn: &Syntax) -> CmdResult {
    let cs = padright(&syn.start);
    let ce = padleft(&syn.end);
    if ce.is_empty() && end < ed.cur().text.line_limit(end) {
        ed.set_point(end);
        ed.insert("\n")?;
        indent_according_to_mode(ed)?;
    }
    // The region's first line is indented by the column it starts at:
    // `comment-with-narrowing` puts that many spaces before it, and takes
    // them out again afterwards.
    let bindent = column(ed, beg);
    let t = &mut ed.cur_mut().text;
    let lo = t.add_marker(beg, noel_text::Insertion::StayBefore);
    let hi = t.add_marker(end, noel_text::Insertion::Advance);
    let result = (|| -> CmdResult {
        ed.set_point(beg);
        ed.insert(&" ".repeat(bindent))?;
        comment_narrowed_lines(ed, lo, hi, syn, &cs, &ce)?;
        remove_narrowing_indent(ed, lo, hi, bindent)
    })();
    let t = &mut ed.cur_mut().text;
    t.remove_marker(lo);
    t.remove_marker(hi);
    result
}

/// The lines of the text between two markers, as they are when Emacs has
/// narrowed to it: the start of the line at or after `from` and its end.
/// The first line starts at `lo` and the last ends at `hi`, wherever on
/// their lines those are.
fn narrowed_line(t: &Text, from: usize, hi: usize) -> (usize, usize) {
    (from, t.line_limit(from).min(hi))
}

/// The column of `pos` counted from `from`, with only blanks between.
fn blank_columns(t: &Text, from: usize, pos: usize, tw: usize) -> usize {
    let mut col = 0;
    for (p, c) in t.chars_from(from) {
        if p >= pos {
            break;
        }
        col += if c == '\t' { tw - col % tw } else { 1 };
    }
    col
}

/// The body of `comment-region-internal`: quotes the comment markers
/// in the narrowed text, then puts the starter at the least indentation
/// of its lines and the ender at each one's end.
fn comment_narrowed_lines(
    ed: &mut Editor,
    lo: noel_text::MarkerId,
    hi: noel_text::MarkerId,
    syn: &Syntax,
    cs: &str,
    ce: &str,
) -> CmdResult {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let blank = |t: &Text, ls: usize, le: usize| {
        t.chars_from(ls)
            .take_while(|&(p, _)| p < le)
            .all(|(_, c)| matches!(c, ' ' | '\t'))
    };
    // The start of the line after the one that ends at `le`, if the
    // narrowed text has one.
    let next_line = |le: usize, hi: usize| (le < hi).then(|| le + 1);
    // `comment-quote-nested`: the comment markers in the text are quoted.
    if !ce.is_empty() {
        let mut from = Some(ed.cur().text.marker_pos(lo));
        while let Some(ls) = from {
            let t = &ed.cur().text;
            let (_, le) = narrowed_line(t, ls, t.marker_pos(hi));
            let body = t.slice_string(ls..le);
            let quoted = quote_nested(&body, syn.start.trim(), syn.end.trim(), false);
            requote(ed, ls, &body, &quoted)?;
            let t = &ed.cur().text;
            let (_, le) = narrowed_line(t, ls, t.marker_pos(hi));
            from = next_line(le, t.marker_pos(hi));
        }
    }
    // Blank lines don't count for the indentation, but with
    // comment-empty-lines are commented too.
    let mut min_indent = usize::MAX;
    let t = &ed.cur().text;
    let top = t.marker_pos(hi);
    let mut from = Some(t.marker_pos(lo));
    while let Some(ls) = from {
        let (_, le) = narrowed_line(t, ls, top);
        if !blank(t, ls, le) {
            let ind_end = crate::commands::motion::skip_whitespace(t, ls, le);
            min_indent = min_indent.min(blank_columns(t, ls, ind_end, tw));
        }
        from = next_line(le, top);
    }
    let min_indent = if min_indent == usize::MAX {
        0
    } else {
        // The narrowed point-max bounds the common column. A leading
        // tab in a short region can span that column.
        min_indent.min(t.char_index(top) + 1)
    };
    let empty_lines = ed.get::<s::CommentEmptyLines>();
    let mut from = Some(ed.cur().text.marker_pos(lo));
    while let Some(ls) = from {
        let t = &ed.cur().text;
        let (_, le) = narrowed_line(t, ls, t.marker_pos(hi));
        if empty_lines || !blank(t, ls, le) {
            // `move-to-column` with FORCE, then the starter.
            let (p, col) = crate::display::layout::move_to_column(t, ls, min_indent, tw);
            let (p, col) = if p > le {
                (le, blank_columns(t, ls, le, tw))
            } else {
                (p, col)
            };
            ed.set_point(p);
            if col < min_indent {
                // The line ends short of the column: pad it out.
                let pad = crate::commands::edit::indent_string(ed, col, min_indent);
                ed.insert(&pad)?;
            } else if col > min_indent {
                // A tab spans the column: spaces before it up to the
                // column, and in the tab's place blank space to where
                // it reached, as `indent-to` makes it.
                let tab = ed.cur().text.prev_char_pos(p);
                let start_col = blank_columns(&ed.cur().text, ls, tab, tw);
                let ws = " ".repeat(min_indent - start_col);
                let rest = crate::commands::edit::indent_string(ed, min_indent, col);
                ed.replace(tab..p, &format!("{ws}{rest}"))?;
                ed.set_point(tab + ws.len());
            }
            ed.insert(cs)?;
            if !ce.is_empty() {
                let t = &ed.cur().text;
                let (_, le) = narrowed_line(t, ed.point(), t.marker_pos(hi));
                ed.set_point(le);
                ed.insert(ce)?;
            }
        }
        let t = &ed.cur().text;
        let (_, le) = narrowed_line(t, ed.point().max(ls), t.marker_pos(hi));
        from = next_line(le, t.marker_pos(hi));
    }
    Ok(())
}

/// Takes out the `bindent` spaces that stood for the column the
/// region's first line starts at, as `comment-with-narrowing` does when
/// its body is done: from the spaces the text now starts with, and the
/// rest from the runs of spaces on its first line, of which each keeps
/// one.
fn remove_narrowing_indent(
    ed: &mut Editor,
    lo: noel_text::MarkerId,
    hi: noel_text::MarkerId,
    mut bindent: usize,
) -> CmdResult {
    let t = &ed.cur().text;
    let start = t.marker_pos(lo);
    let top = t.marker_pos(hi);
    let spaces = |t: &Text, from: usize, bound: usize| {
        t.chars_from(from)
            .take_while(|&(p, c)| p < bound && c == ' ')
            .count()
    };
    let n = spaces(t, start, top).min(bindent);
    ed.delete_region(start..start + n)?;
    bindent -= n;
    // Emacs searches up to where the line ended before any of them was
    // taken out.
    let t = &ed.cur().text;
    let bound = t.line_limit(start).min(t.marker_pos(hi));
    let mut p = start;
    while bindent > 0 {
        let t = &ed.cur().text;
        let bound = bound.min(t.marker_pos(hi));
        let run = t
            .chars_from(p)
            .take_while(|&(q, _)| q < bound)
            .map(|(q, _)| (q, spaces(t, q, bound)))
            .find(|&(_, len)| len >= 2);
        let Some((q, len)) = run else {
            break;
        };
        let n = bindent.min(len - 1);
        ed.delete_region(q..q + n)?;
        bindent -= n;
        p = q;
    }
    Ok(())
}

/// `uncomment-region`: removes the comment starters (with one space of
/// padding) and enders of the comments in `beg..end`. Where a comment
/// that starts in the region ends after it, its ender goes all the same,
/// and then the command ends with the error `combine-change-calls` has
/// for a change outside the region it was told of.
fn uncomment_region(ed: &mut Editor, beg: usize, end: usize) -> CmdResult {
    let (beg, end) = (beg.min(end), beg.max(end));
    let after = ed.cur().len() - end;
    let endm = ed
        .cur_mut()
        .text
        .add_marker(end, noel_text::Insertion::Advance);
    let mark = ed.cur().text.undo_mark(beg..end);
    let r = uncomment_region_1(ed, beg, end);
    let e = ed.cur().text.marker_pos(endm);
    ed.cur_mut().text.remove_marker(endm);
    let outside = ed.cur().len() - e != after;
    // After a failed C#, TypeScript or Java block uncomment, the changes are still
    // individually recorded. Redo ends at the last deletion.
    if !outside
        || !matches!(
            ed.cur().mode.lang(),
            Some(
                noel_syntax::Lang::CSharp | noel_syntax::Lang::Java | noel_syntax::Lang::TypeScript
            )
        )
    {
        ed.cur_mut().text.undo_combine_since(mark);
    }
    r?;
    if outside {
        return Err(CmdError::user("Modifications outside the announced region"));
    }
    Ok(())
}

/// A block comment continuation leader, including a padding space on
/// each side of the stars. Keep the rest of the line's indentation.
fn c_continuation(t: &Text, bol: usize, end: usize) -> Option<std::ops::Range<usize>> {
    let star = super::motion::skip_whitespace(t, bol, end);
    let mut pos = star;
    while pos < end && t.byte_at(pos) == Some(b'*') {
        pos += 1;
    }
    if pos == star {
        return None;
    }
    let start = star - usize::from(star > bol && t.byte_at(star - 1) == Some(b' '));
    pos += usize::from(pos < end && t.byte_at(pos) == Some(b' '));
    Some(start..pos)
}

/// Remove a run of continuation leaders, stopping at the first line
/// without one. Return the size of the deletions for the region scan.
fn remove_c_continuations(ed: &mut Editor, start: usize, end: usize) -> Result<usize, CmdError> {
    let mut removed = 0;
    let mut line = start;
    loop {
        let t = &ed.cur().text;
        let bol = t.line_limit(line) + 1;
        if bol >= end - removed {
            break;
        }
        let Some(prefix) = c_continuation(t, bol, end - removed) else {
            break;
        };
        removed += prefix.len();
        ed.replace(prefix, "")?;
        line = bol;
    }
    Ok(removed)
}

fn uncomment_region_1(ed: &mut Editor, beg: usize, end: usize) -> CmdResult {
    use noel_syntax::Lang;
    let syn = syntax(ed)?;
    let endm = ed
        .cur_mut()
        .text
        .add_marker(end, noel_text::Insertion::StayBefore);
    let saved = ed.point();
    let pmark = ed
        .cur_mut()
        .text
        .add_marker(saved, noel_text::Insertion::StayBefore);
    let mut pos = beg;
    let result = (|| -> CmdResult {
        loop {
            let t = &ed.cur().text;
            let lim = t.marker_pos(endm);
            if pos >= lim {
                break;
            }
            // comment-line examines the selected lines in isolation,
            // even inside a continued comment or a quoted argument.
            let make = ed.cur().mode.lang() == Some(noel_syntax::Lang::Make);
            let start = if matches!(
                ed.cur().mode.lang(),
                Some(Lang::Make | Lang::Cmake | Lang::Ruby | Lang::Elixir | Lang::Starlark)
            ) {
                let p = super::motion::skip_whitespace(t, pos, lim);
                (p < lim && t.char_at(p) == Some('#')).then_some(p)
            } else if ed.cur().mode.lang() == Some(Lang::Json) && syn.start.starts_with("//") {
                let p = super::motion::skip_whitespace(t, pos, lim);
                (p + 2 <= lim && t.starts_with_at(p, "//")).then_some(p)
            } else {
                None
            };
            let Some(spt) =
                start.or_else(|| comment_search_forward(ed.cur(), &syn, pos, lim).map(|r| r.0))
            else {
                break;
            };
            let ept = if make && let Some(comment) = ed.cur().structure().comment_beside(spt, false)
            {
                t.next_char_pos(comment.end).min(t.point_max())
            } else {
                comment_end_pos(t, spt)
            };
            let st = syn
                .starters
                .iter()
                .find(|s| t.starts_with_at(spt, s))
                .cloned()
                .unwrap_or_default();
            // The starter, repeated (for single-char starters), and one space of padding.
            let rep = st.chars().last();
            let mut se = if ed.cur().comment_start.is_some() {
                let Some((_, end)) = comment_search_forward(ed.cur(), &syn, spt, lim) else {
                    break;
                };
                end
            } else {
                spt + st.len()
            };
            let lang = ed.cur().mode.lang();
            let html = matches!(lang, Some(Lang::Html | Lang::Mhtml)) && st == "<!--";
            let opener_first = html
                || (lang == Some(Lang::Mhtml) && st == "/*")
                || matches!(
                    lang,
                    Some(
                        Lang::C
                            | Lang::CSharp
                            | Lang::Css
                            | Lang::Java
                            | Lang::JavaScript
                            | Lang::Php
                            | Lang::TypeScript
                    )
                );
            // Include every star of a docblock opener, but leave
            // additional dashes after the HTML opener in the body.
            if (opener_first || !st.starts_with("/*")) && st != "<!--" {
                for (p, c) in t.chars_from(se) {
                    if Some(c) != rep {
                        break;
                    }
                    se = p + c.len_utf8();
                }
            }
            if t.char_at(se) == Some(' ') {
                se += 1;
            }
            // The ender, if the comment has one, with its padding.
            let mut cut_end = None;
            let mut ender = "";
            if st.starts_with("/*") && ept >= 2 && t.starts_with_at(ept - 2, "*/") {
                ender = "*/";
            } else if st == "<!--" && ept >= 3 && t.starts_with_at(ept - 3, "-->") {
                ender = "-->";
            }
            if !ender.is_empty() {
                let mut ee = (ept - ender.len()).max(se);
                if html || (opener_first && ender == "*/") {
                    // The final star of an empty docblock may already
                    // belong to its opener. Strip the remaining run of
                    // stars and all horizontal padding before it.
                    while !html && ee > se && t.char_before(ee) == Some('*') {
                        ee -= 1;
                    }
                    while ee > se && matches!(t.char_before(ee), Some(' ' | '\t')) {
                        ee -= 1;
                    }
                    // Join a line containing only the closer to the
                    // previous line. C and CSS also remove continuation
                    // leaders, including the first after a bare opener.
                    if matches!(
                        lang,
                        Some(
                            Lang::C
                                | Lang::CSharp
                                | Lang::Css
                                | Lang::Html
                                | Lang::Java
                                | Lang::TypeScript
                        )
                    ) && ee > se
                        && t.char_before(ee) == Some('\n')
                    {
                        ee -= 1;
                    }
                    if matches!(lang, Some(Lang::C | Lang::Css)) {
                        let eol = t.line_limit(se);
                        if eol < ee
                            && super::motion::skip_whitespace(t, se, eol) == eol
                            && let Some(prefix) = c_continuation(t, eol + 1, ee)
                        {
                            se = prefix.end;
                        }
                    }
                } else if ed.cur().mode.lang() == Some(noel_syntax::Lang::Heex)
                    && t.line_beginning(ee) > se
                    && super::motion::skip_whitespace(t, t.line_beginning(ee), ee) == ee
                {
                    // Remove the line break before a closing delimiter
                    // that was alone on its own line.
                    ee = t.line_beginning(ee) - 1;
                } else if ee > se && t.char_before(ee) == Some(' ') {
                    ee -= 1;
                }
                cut_end = Some(ee..ept);
            }
            let mut removed = se - spt;
            // Deleting the starter backward before removing the closer
            // determines where undo puts point.
            if opener_first {
                ed.set_point(se);
                ed.replace(spt..se, "")?;
                se = spt;
            }
            if let Some(mut r) = cut_end {
                if opener_first {
                    r = r.start - removed..r.end - removed;
                }
                let mut body_end = r.start;
                removed += r.len();
                ed.replace(r, "")?;
                if matches!(lang, Some(Lang::C | Lang::Css)) && ender == "*/" {
                    let n = remove_c_continuations(ed, se, body_end)?;
                    body_end -= n;
                    removed += n;
                }
                // The markers quoted within it lose a level of quoting:
                // the mode's own, so none where its comments end with
                // the line.
                if se < body_end {
                    let body = ed.cur().text.slice_string(se..body_end);
                    let unquoted = quote_nested(&body, syn.start.trim(), syn.end.trim(), true);
                    removed += body.len() - unquoted.len();
                    requote(ed, se, &body, &unquoted)?;
                }
            } else if !opener_first && se <= ed.text_len() {
                // Removing a line starter deletes backward from the
                // end of its padding. Undo restores point there when
                // the command began at the starter.
                ed.set_point(se);
            }
            if !opener_first {
                ed.replace(spt..se, "")?;
            }
            pos = ept.saturating_sub(removed).max(spt).min(ed.text_len());
            // Uncovering a tab can make the spaces before it redundant.
            // Keep complete tab stops so the text stays in its column.
            if matches!(
                lang,
                Some(Lang::CSharp | Lang::Java | Lang::Starlark | Lang::TypeScript)
            ) && ed.cur().text.char_at(spt) == Some('\t')
            {
                let tw = ed.get::<s::TabWidth>().max(1) as usize;
                let redundant = column(ed, spt) % tw;
                let spaces = ed
                    .cur()
                    .text
                    .chars_before(spt)
                    .take(redundant)
                    .take_while(|&(p, c)| p >= beg && c == ' ')
                    .count();
                if spaces > 0 {
                    ed.delete_region(spt - spaces..spt)?;
                    pos -= spaces;
                }
            }
        }
        Ok(())
    })();
    let p = ed.cur().text.marker_pos(pmark);
    ed.cur_mut().text.remove_marker(pmark);
    ed.cur_mut().text.remove_marker(endm);
    ed.set_point(p);
    result
}

/// `comment-quote-nested-default`: `body` with the comment markers in it
/// quoted, a backslash put after the first character of each `start` and
/// `end`, whatever backslashes it has there already; or, to `unquote`,
/// with one taken away where there are any. So quoting stacks, `/\*`
/// becoming `/\\*`, and uncommenting gives back what was commented.
fn quote_nested(body: &str, start: &str, end: &str, unquote: bool) -> String {
    if end.is_empty() {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len() + 2);
    // The marker at `rest`, with the backslashes after its first
    // character: how many there are.
    let quoted = |rest: &str, marker: &str| -> Option<usize> {
        let (first, tail) = marker.split_at(marker.chars().next()?.len_utf8());
        let after = rest.strip_prefix(first)?;
        let slashes = after.len() - after.trim_start_matches('\\').len();
        (after[slashes..].starts_with(tail) && (slashes > 0 || !unquote)).then_some(slashes)
    };
    let mut rest = body;
    while let Some(c) = rest.chars().next() {
        out.push(c);
        rest = &rest[c.len_utf8()..];
        let whole = &body[body.len() - rest.len() - c.len_utf8()..];
        if quoted(whole, end)
            .or_else(|| quoted(whole, start))
            .is_some()
        {
            if unquote {
                rest = &rest[1..];
            } else {
                out.push('\\');
            }
        }
    }
    out
}

/// Makes the text `old` at `start` into `new`, which [`quote_nested`]
/// made of it: each backslash is put in or taken out by itself, so that
/// the markers in the text stay with the characters they are at.
fn requote(ed: &mut Editor, start: usize, old: &str, new: &str) -> CmdResult {
    let (old, new) = (old.as_bytes(), new.as_bytes());
    let (mut i, mut j, mut pos) = (0, 0, start);
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            (i, j, pos) = (i + 1, j + 1, pos + 1);
        } else if new.len() > old.len() {
            ed.replace(pos..pos, "\\")?;
            (j, pos) = (j + 1, pos + 1);
        } else {
            ed.replace(pos..pos + 1, "")?;
            i += 1;
        }
    }
    Ok(())
}

/// `comment-only-p`: the text is nothing but comments and whitespace.
fn comment_only(ed: &mut Editor, beg: usize, end: usize) -> Result<bool, CmdError> {
    use noel_syntax::Lang;

    let syn = syntax(ed)?;
    let t = &ed.cur().text;
    let mut pos = beg;
    loop {
        // Skip whitespace.
        while pos < t.point_max()
            && matches!(t.char_at(pos), Some(' ' | '\t' | '\n' | '\r' | '\x0c'))
        {
            pos = t.next_char_pos(pos);
        }
        if pos >= end {
            return Ok(true);
        }
        // comment-only-p scans PHP and script line comments even if
        // the active HTML delimiters won't let uncomment-region remove one.
        if matches!(
            (ed.cur().mode.lang(), ed.cur().lang_at(pos)),
            (Some(noel_syntax::Lang::Php), _)
                | (
                    Some(noel_syntax::Lang::Mhtml),
                    Some(noel_syntax::Lang::JavaScript)
                )
        ) && syn.start.starts_with("<!--")
            && (t.starts_with_at(pos, "//")
                || (t.starts_with_at(pos, "#") && !t.starts_with_at(pos, "#[")))
        {
            pos = t.line_limit(pos);
            continue;
        }
        // When the selection crosses </style>, the remainder
        // of an unfinished CSS comment still counts as comment
        // text. The HTML delimiters govern what can be removed.
        if ed.cur().mode.lang() == Some(Lang::Mhtml)
            && syn.start.starts_with("<!--")
            && ed.cur().lang_at(pos) == Some(Lang::Css)
            && t.starts_with_at(pos, "/*")
        {
            pos = comment_end_pos(t, pos);
            continue;
        }
        // A hash starting a selected line is a comment, even inside
        // an interpolated or unfinished string.
        if matches!(
            ed.cur().mode.lang(),
            Some(Lang::Ruby | Lang::Elixir | Lang::Starlark)
        ) && t.char_at(pos) == Some('#')
        {
            pos = t.line_limit(pos);
            continue;
        }
        // Likewise for a selected line in a broken JSON string.
        if ed.cur().mode.lang() == Some(Lang::Json)
            && syn.start.starts_with("//")
            && pos + 2 <= end
            && t.starts_with_at(pos, "//")
        {
            pos = t.line_limit(pos);
            continue;
        }
        if matches!(ed.cur().mode.lang(), Some(Lang::Make | Lang::Cmake))
            && let Some(comment) = ed.cur().structure().comment_beside(pos, false)
        {
            pos = comment.end;
            continue;
        }
        match comment_search_forward(ed.cur(), &syn, pos, t.point_max().min(pos + 8)) {
            Some((cs, _)) if cs == pos => {
                pos = comment_end_pos(t, cs);
                // CSS, including an MHTML style block, can unwrap an
                // unterminated comment. Other modes require the closer.
                let mode = ed.cur().mode.lang();
                let css = mode == Some(Lang::Css)
                    || (mode == Some(Lang::Mhtml) && ed.cur().lang_at(cs) == Some(Lang::Css));
                if !css
                    && t.starts_with_at(cs, "/*")
                    && (pos < cs + 4 || !t.starts_with_at(pos - 2, "*/"))
                {
                    return Ok(false);
                }
            }
            _ => return Ok(false),
        }
    }
}

fn comment_or_uncomment_region(
    ed: &mut Editor,
    beg: usize,
    end: usize,
    arg: PrefixArg,
) -> CmdResult {
    let (beg, end) = (beg.min(end), beg.max(end));
    let only = comment_only(ed, beg, end)?;
    // Normalizing a user-supplied starter with only padding leaves
    // no token to use for quoting, but the setting remains in effect.
    if !only
        && ed
            .cur()
            .comment_start
            .as_ref()
            .is_some_and(|s| s.trim().is_empty())
    {
        return Err(CmdError::user("Wrong type argument: stringp, nil"));
    }
    if only {
        if ed.cur().mode.lang() == Some(noel_syntax::Lang::Sql) && beg == ed.point_min() {
            let t = &ed.cur().text;
            if t.starts_with_at(
                super::motion::skip_whitespace(t, beg, t.line_limit(beg)),
                "/*",
            ) {
                return Err(CmdError::user("Beginning of buffer"));
            }
        }
        uncomment_region(ed, beg, end)
    } else {
        comment_region(ed, beg, end, arg)
    }
}

/// The active region (`use-region-p`).
fn use_region(ed: &Editor) -> Option<std::ops::Range<usize>> {
    if !ed.get::<s::TransientMarkMode>() {
        return None;
    }
    ed.cur().region().filter(|r| !r.is_empty())
}

/// The region for the `M-x` region commands (`interactive "r"`).
fn region_arg(ed: &Editor) -> Result<std::ops::Range<usize>, CmdError> {
    ed.cur()
        .region_any()
        .ok_or_else(|| CmdError::user("The mark is not set now, so there is no region"))
}

pub fn comment_region_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let r = region_arg(ed)?;
    comment_region(ed, r.start, r.end, arg)
}

pub fn uncomment_region_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let r = region_arg(ed)?;
    uncomment_region(ed, r.start, r.end)
}

pub fn comment_or_uncomment_region_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let r = region_arg(ed)?;
    comment_or_uncomment_region(ed, r.start, r.end, arg)
}

pub fn comment_dwim(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.current == ed.minibuffer {
        ed.check_recursive_minibuffer()?;
        ed.barf_if_read_only()?;
    }
    if let Some(r) = use_region(ed) {
        return comment_or_uncomment_region(ed, r.start, r.end, arg);
    }
    let syn = syntax(ed)?;
    let pt = ed.point();
    if !line_blank(&ed.cur().text, pt) {
        // `C-u M-;` kills this line's comment; `M-3 M-;` those on three
        // lines, moving down.
        return match arg {
            PrefixArg::None => comment_indent(ed),
            PrefixArg::Num(n) => comment_kill(ed, n, true),
            _ => comment_kill(ed, 1, false),
        };
    }
    // CSS uses the completed block comment as the indentation site.
    // A bare line can be outside its block until that node exists.
    if ed.cur().mode.lang() != Some(noel_syntax::Lang::Css) {
        indent_according_to_mode(ed)?;
    }
    if syn.start.trim().is_empty() {
        return Err(CmdError::user("Wrong type argument: char-or-string-p, nil"));
    }
    ed.insert(&padright(&syn.start))?;
    if matches!(
        ed.cur().mode.lang(),
        Some(
            noel_syntax::Lang::Dockerfile
                | noel_syntax::Lang::Cmake
                | noel_syntax::Lang::Cpp
                | noel_syntax::Lang::Go
                | noel_syntax::Lang::Java
                | noel_syntax::Lang::JavaScript
                | noel_syntax::Lang::Json
                | noel_syntax::Lang::Proto
                | noel_syntax::Lang::Lua
                | noel_syntax::Lang::Elixir
                | noel_syntax::Lang::TypeScript
                | noel_syntax::Lang::Tsx
                | noel_syntax::Lang::Php
                | noel_syntax::Lang::Ruby
        )
    ) || (ed.cur().mode.lang() == Some(noel_syntax::Lang::Bash) && {
        // In an unfinished subshell the comment becomes an argument
        // only once its hash is present.
        let text = &ed.cur().text;
        let bol = text.line_beginning(ed.point());
        bol > text.point_min()
            && text
                .slice_string(text.line_beginning(bol - 1)..bol - 1)
                .rsplit_once('(')
                .is_some_and(|(_, body)| !body.trim().is_empty() && !body.contains(')'))
    }) {
        // A blank inside a continued RUN or COPY, an unfinished
        // declaration or block, or HTML after PHP may be outside
        // that construct until the comment starter is there.
        indent_according_to_mode(ed)?;
    }
    let end = padleft(&syn.end);
    if !end.is_empty() {
        let p = ed.point();
        ed.insert(&end)?;
        ed.set_point(p);
    }
    if matches!(
        ed.cur().mode.lang(),
        Some(noel_syntax::Lang::C | noel_syntax::Lang::Css)
    ) || (matches!(
        ed.cur().mode.lang(),
        Some(noel_syntax::Lang::Html | noel_syntax::Lang::Heex | noel_syntax::Lang::Mhtml)
    ) && !end.is_empty())
    {
        // The completed comment can have a different parent than
        // the blank line or the unfinished opening delimiter.
        indent_according_to_mode(ed)?;
    }
    Ok(())
}

pub fn comment_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if ed.current == ed.minibuffer && ed.mini.as_ref().is_some_and(|m| m.prompt_point.is_some()) {
        // End of the prompt field comes before the editable input.
        ed.set_point(0);
        ed.check_recursive_minibuffer()?;
    }
    if let Some(r) = use_region(ed) {
        let t = &ed.cur().text;
        let (b, e) = (t.line_beginning(r.start), t.line_limit(r.end));
        return comment_or_uncomment_region(ed, b, e, PrefixArg::None);
    }
    let mut n = arg.count();
    if ed.last_command == Some("comment-line-backward") && n >= 0 {
        n = -n;
    }
    let pt = ed.point();
    let t = &ed.cur().text;
    let bol = t.line_beginning(pt);
    // `line-end-position N`.
    let line = t.line_of(pt) as i64 + n - 1;
    let line = line.clamp(0, t.line_count() as i64 - 1) as usize;
    let other = t.clip(t.line_end(line));
    let (b, e) = (bol.min(other), bol.max(other));
    ed.set_point(other);
    comment_or_uncomment_region(ed, b, e, PrefixArg::None)?;
    // `forward-line 1`, then `back-to-indentation`: on the buffer's
    // last line, which has no next, that is its own indentation.
    let t = &ed.cur().text;
    let pt = ed.point();
    let e = t.line_limit(pt);
    let next = if e < t.point_max() {
        e + 1
    } else {
        t.line_beginning(e)
    };
    let ind = crate::commands::motion::skip_whitespace(t, next, t.line_limit(next));
    ed.set_point(ind);
    if n < 0 {
        ed.this_command = Some("comment-line-backward");
    }
    Ok(())
}

/// `default-indent-new-line` (`M-j`): breaks the line; in a comment, the
/// new line continues it at the same column with the same starter.
pub fn default_indent_new_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    use noel_syntax::Lang;
    // The buffer's `comment-line-break-function`: c-ts-common's in its
    // modes, and in mhtml-ts-mode once a comment command has run in a
    // `<script>`, wherever point is now.
    let mode = ed.cur().mode;
    let by_text = match mode.lang() {
        Some(
            Lang::C
            | Lang::Cpp
            | Lang::CSharp
            | Lang::Java
            | Lang::Kotlin
            | Lang::Dart
            | Lang::Scala
            | Lang::Scss
            | Lang::Prisma
            | Lang::Typst
            | Lang::Gleam
            | Lang::Php
            | Lang::Rust
            | Lang::Go
            | Lang::GoMod
            | Lang::TypeScript
            | Lang::Tsx
            | Lang::JavaScript
            | Lang::Swift
            | Lang::Odin
            | Lang::Glsl
            | Lang::Wgsl
            | Lang::Cue,
        ) => true,
        Some(Lang::Mhtml) => ed.cur().script_comment_breaks,
        _ => false,
    };
    if mode.treesit() && by_text {
        return c_ts_common_comment_indent_new_line(ed);
    }
    comment_indent_new_line(ed, arg)
}

/// c-ts-common's `comment-line-break-function`, which c-ts-mode,
/// c++-ts-mode and java-ts-mode break lines with: it goes by the line's text, not its
/// syntax. A line with `//` in it continues with `//` at its column,
/// and the `/`, `!` and spaces after it; else one with `/*` continues
/// with ` *` under its `*`, and spaces for a second `*` and those after
/// it; else one that starts with `*` or `|` continues with the same; and
/// any other line with its leading spaces.
fn c_ts_common_comment_indent_new_line(ed: &mut Editor) -> CmdResult {
    let t = &ed.cur().text;
    let pt = ed.point();
    let line = t.slice_string(t.line_beginning(pt)..t.line_limit(pt));
    let chars = |s: &str| s.chars().count();
    let run =
        |s: &str, set: &[char]| -> String { s.chars().take_while(|c| set.contains(c)).collect() };
    let prefix = if ed.cur().mode.lang() == Some(noel_syntax::Lang::Php)
        && let Some(i) = line.find('#')
    {
        let marks = run(&line[i..], &['#']);
        let spaces = run(&line[i + marks.len()..], &[' ']);
        format!("{}{marks}{spaces}", " ".repeat(chars(&line[..i])))
    } else if let Some(i) = line.find("//") {
        let rest = &line[i + 2..];
        let marks = run(rest, &['/', '!']);
        let spaces = run(&rest[marks.len()..], &[' ']);
        format!("{}//{marks}{spaces}", " ".repeat(chars(&line[..i])))
    } else if let Some(i) = line.find("/*") {
        let rest = &line[i + 2..];
        let star = if rest.starts_with('*') { 1 } else { 0 };
        let spaces = run(&rest[star..], &[' ']);
        format!(
            "{} *{}",
            " ".repeat(chars(&line[..i])),
            " ".repeat(star + spaces.len())
        )
    } else {
        let lead = run(&line, &[' ']);
        match line[lead.len()..].chars().next() {
            Some(c @ ('*' | '|')) => {
                let after = run(&line[lead.len() + 1..], &[' ']);
                format!("{lead}{c}{after}")
            }
            _ => lead,
        }
    };
    // `delete-horizontal-space`, then `(newline 1)`.
    let t = &ed.cur().text;
    let mut start = pt;
    while start > t.point_min() && matches!(t.char_before(start), Some(' ' | '\t')) {
        start -= 1;
    }
    let end = crate::commands::motion::skip_whitespace(t, pt, t.line_limit(pt));
    if start < end {
        ed.replace(start..end, "")?;
    }
    crate::commands::edit::newline(ed, 1, false)?;
    let p = ed.point();
    let bol = ed.cur().text.line_beginning(p);
    ed.replace(bol..p, "")?;
    ed.insert(&prefix)
}

/// `comment-indent-new-line`, the `comment-line-break-function` of the
/// other modes.
fn comment_indent_new_line(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    // `(comment-normalize-vars t)`: a mode with no comment syntax isn't
    // asked for one, and its lines are just broken.
    let pt = ed.point();
    // The language the break is in, before the line is broken.
    ed.update_syntax();
    let eff = comment_lang(ed.cur(), pt);
    normalize_comments(ed);
    let syn = known_syntax(ed);
    // The comment point is in, if any: its starter text and indentation
    // (if alone on its line).
    let comment = syn.as_ref().and_then(|syn| {
        let t = &ed.cur().text;
        let bol = t.line_beginning(pt);
        // The starter as it is once the blanks before the break are
        // gone, which is when Emacs reads it: with the blanks after it
        // if text follows them, and bare if the break is all that does.
        let mut end = pt;
        while end > bol && matches!(t.char_before(end), Some(' ' | '\t')) {
            end -= 1;
        }
        if eff == Some(noel_syntax::Lang::Ruby) {
            let st = ed.cur().structure();
            if bol > t.point_min()
                && let Some(marker) = st.ruby_heredoc_comment(t.line_beginning(bol - 1))
                && let Some((start, after)) = comment_search_forward(ed.cur(), syn, marker, bol - 1)
            {
                return Some((t.slice_string(start..after), Some(column(ed, start)), None));
            }
            // Breaking the opening line starts the heredoc instead
            // of repeating its comment starter.
            if st.ruby_heredoc_comment(bol).is_some() {
                return None;
            }
        }
        // HTML, Markdown and HEEx find comments textually. The opener
        // can be several lines back or follow a comment on this line.
        let html = matches!(eff, Some(Lang::Markdown | Lang::Heex))
            || (ed.cur().mode.lang() == Some(Lang::Html) && syn.start.trim_end() == "<!--");
        let start = if html {
            static DELIMITER: std::sync::LazyLock<noel_text::Regex> =
                std::sync::LazyLock::new(|| noel_text::Regex::new(r"<!--\|-->", false).unwrap());
            let p = t
                .search_backward(&DELIMITER, pt, t.point_min())?
                .range()
                .start;
            t.starts_with_at(p, "<!--").then_some(p)?
        } else if eff == Some(Lang::Sql)
            && let Some((noel_syntax::Context::Comment, r)) = ed.cur().structure().literal_at(pt)
            && r.start >= t.point_min()
            && r.start < bol
            && t.starts_with_at(r.start, "/*")
        {
            // A later line of a block still belongs to its opener,
            // including an empty continuation line.
            r.start
        } else if eff == Some(Lang::Make) {
            // A continued comment repeats the starter of the first
            // line unless the new line is itself a continuation.
            if end > bol && t.char_before(end) == Some('\\') {
                return None;
            }
            let (noel_syntax::Context::Comment, r) = ed.cur().structure().literal_at(pt)? else {
                return None;
            };
            r.start
        } else if matches!(eff, Some(Lang::GoWork | Lang::Proto)) {
            // In go.work and Protobuf slashes are symbols and a newline is
            // whitespace. An otherwise empty // can own the blanks
            // and line breaks up to the next line of text.
            comment_search_forward(ed.cur(), syn, bol, pt)
                .or_else(|| {
                    let (last, '/') = t
                        .chars_before(bol)
                        .take_while(|&(p, _)| p >= t.point_min())
                        .find(|&(_, c)| !c.is_ascii_whitespace())?
                    else {
                        return None;
                    };
                    comment_search_forward(ed.cur(), syn, t.line_beginning(last), last + 1)
                        .filter(|&(start, _)| start + 2 == last + 1)
                })?
                .0
        } else {
            comment_search_forward(ed.cur(), syn, bol, pt)?.0
        };
        // After a closed block comment the break is back in code.
        if t.starts_with_at(start, "<!--")
            && let close = comment_end_pos(t, start)
            && close <= pt
            && close >= start + 7
            && t.starts_with_at(close - 3, "-->")
        {
            return None;
        }
        if eff == Some(Lang::Sql) && t.starts_with_at(start, "/*") {
            let close = comment_end_pos(t, start);
            if close <= pt && close >= start + 4 && t.starts_with_at(close - 2, "*/") {
                return None;
            }
        }
        let after = if matches!(eff, Some(Lang::GoWork | Lang::Proto)) && start < bol {
            super::motion::skip_whitespace(t, bol, end)
        } else if eff == Some(Lang::Cmake) {
            // Only one hash and the blanks immediately after it
            // form the prefix. Additional hashes are comment text.
            super::motion::skip_whitespace(t, start + 1, end)
        } else if eff == Some(Lang::Lua) && syn.start.trim_end() == "--" {
            // Only the first two dashes form the Lua starter. A third
            // dash in a documentation comment is part of its text.
            super::motion::skip_whitespace(t, start + 2, end)
        } else if html {
            // Keep all padding owned by the opener, including when
            // the split is partway through an adjacent closing token.
            super::motion::skip_whitespace(t, start + 4, end)
        } else {
            comment_search_forward(ed.cur(), syn, start, end).map_or(end, |(_, a)| a)
        };
        let alone = t
            .slice_string(t.line_beginning(start)..start)
            .trim()
            .is_empty();
        let starter = t.slice_string(start..after.max(start));
        let continuation_column = || {
            let col = column(ed, start);
            let comment_column = ed.get::<s::CommentColumn>().max(0) as usize;
            col.min(comment_column.max(indentation(ed, start) + 2))
        };
        // Keep text split from a trailing CMake block comment under
        // the starter. An empty continuation or an argument list uses
        // code indentation. Elixir heredocs also continue under the
        // starter. Top-level JSON comments stop at comment-column.
        let elixir = elixir_quote_at(&ed.cur().structure(), start) == Some(false)
            && elixir_quote_at(&ed.cur().structure(), pt) == Some(false);
        let under_starter = elixir
            || (matches!(eff, Some(Lang::Json | Lang::Cmake))
                && ed.cur().structure().tree.is_some_and(|tree| {
                    let root = tree.root_node();
                    root.descendant_for_byte_range(start, start + 1)
                        .and_then(|n| n.parent())
                        .is_some_and(|p| {
                            if eff == Some(Lang::Cmake) {
                                let eol = t.line_limit(pt);
                                let text = super::motion::skip_whitespace(t, pt, eol);
                                p.kind() == "body" && text < eol && t.char_at(text) != Some('#')
                            } else {
                                p == root
                            }
                        })
                }));
        let alone_indent = if !alone && end == bol && eff == Some(noel_syntax::Lang::Markdown) {
            Some(0)
        } else if !alone
            && elixir
            && start + 2 <= pt
            && t.starts_with_at(start, "#{")
            && ed.cur().structure().tree.is_some_and(|tree| {
                tree.root_node()
                    .descendant_for_byte_range(start, start + 2)
                    .and_then(|n| n.parent())
                    .is_some_and(|n| n.kind() == "interpolation" && pt < n.end_byte())
            })
        {
            // Splitting the expression itself leaves an unfinished
            // interpolation. Its continuation takes a code indent.
            Some(indentation(ed, start) + ed.get::<s::IndentOffset>().max(1) as usize)
        } else if !alone && under_starter && eff == Some(Lang::Json) {
            Some(continuation_column())
        } else if !alone && under_starter {
            Some(column(ed, start))
        } else {
            alone.then(continuation_column)
        };
        let trailing_indent = match eff {
            Some(Lang::GoWork | Lang::Proto | Lang::Lua) if !alone => Some(continuation_column()),
            Some(Lang::Toml | Lang::Dockerfile | Lang::Cmake | Lang::Markdown) if !alone => {
                Some(column(ed, start))
            }
            _ => None,
        };
        Some((starter, alone_indent, trailing_indent))
    });
    crate::commands::edit::newline(ed, 1, false)?;
    // Delete the whitespace around the break.
    let p = ed.point();
    let t = &ed.cur().text;
    let before_nl = p - 1;
    let ws_start = t
        .chars_before(before_nl)
        .take_while(|&(p, _)| p >= t.point_min())
        .take_while(|&(_, c)| c == ' ' || c == '\t')
        .last()
        .map_or(before_nl, |(q, _)| q);
    if ws_start < before_nl {
        ed.replace(ws_start..before_nl, "")?;
    }
    let p = ed.point();
    let t = &ed.cur().text;
    let ws_end = crate::commands::motion::skip_whitespace(t, p, t.line_limit(p));
    if ws_end > p {
        ed.replace(p..ws_end, "")?;
    }
    use noel_syntax::Lang;
    let mode_lang = ed.cur().mode.lang();
    // Whether the comment has an end: `<!-- -->`, and `/* */` where the
    // language's own comments are `//`.
    let ended = |starter: &str| match eff {
        Some(l) if l.is_markup() || l == Lang::Css => true,
        _ => starter.starts_with("/*"),
    };
    match comment {
        None => indent_according_to_mode(ed),
        // sql-mode recognizes block syntax but defines no block
        // continuation string. The break precedes its padding error.
        Some((starter, ..)) if eff == Some(Lang::Sql) && starter.starts_with("/*") => {
            let p = ed.point();
            ed.insert("\n")?;
            ed.set_point(p);
            Err(CmdError::user("Args out of range: \"\", 1, nil"))
        }
        // CSS `/* ... */` comments continue across lines without repeating
        // `/*` (`comment-style = 'indent`), and so does any comment with
        // an end in mhtml-ts-mode (`comment-multi-line = t`).
        Some((starter, ..))
            if eff == Some(Lang::Css) || (mode_lang == Some(Lang::Mhtml) && ended(&starter)) =>
        {
            if eff != Some(Lang::JavaScript) {
                return indent_according_to_mode(ed);
            }
            // In a `<script>` js-ts-mode's rule for a block comment's
            // lines has the new one under the start of the one it was
            // broken from.
            let prev = ed.cur().text.line_beginning(ed.point()).saturating_sub(1);
            let col = indentation(ed, prev);
            indent_line_to(ed, col)
        }
        Some((starter, alone_indent, trailing_indent)) => {
            // In Markdown and HTML, close the comment before continuing
            // it on a new line.
            if eff.is_some_and(|l| l.is_markup() || l == Lang::Markdown)
                && let Some(ref s) = syn
                && !s.end.is_empty()
            {
                let nl = ed.point().saturating_sub(1);
                ed.replace(nl..nl, &s.end)?;
                ed.set_point(nl + s.end.len() + 1);
            }
            let p = ed.point();
            ed.insert(&starter)?;
            let after = ed.point();
            // Indent the new comment starter before joining it to the
            // text that follows. The parser still sees a workspace
            // directive's quoted path or a Lua expression on that line.
            let separate = matches!(mode_lang, Some(Lang::GoWork | Lang::Proto | Lang::Lua))
                && trailing_indent.is_some()
                && after < ed.cur().text.line_limit(after);
            if separate {
                ed.insert("\n")?;
            }
            let cmark = ed
                .cur_mut()
                .text
                .add_marker(after, noel_text::Insertion::StayBefore);
            ed.set_point(p);
            // A comment alone on its line continues at its column; one
            // after code continues on a line indented like code, or in
            // the HTML modes at column 0, where sgml-mode's
            // `comment-indent-function` puts a comment that isn't
            // SGML's own `--`.
            // With no matching indentation rule, these modes keep a
            // continuation under the original comment starter.
            let r = match (alone_indent, trailing_indent) {
                (Some(indent), _) => indent_line_to(ed, indent),
                (_, Some(base))
                    if matches!(mode_lang, Some(Lang::GoWork | Lang::Proto | Lang::Lua)) =>
                {
                    // Lua keeps this provisional column for a comment
                    // at top level. Inside a block its rules override it.
                    // In go.work an indentation error leaves the column
                    // and the extra line break in the buffer.
                    indent_line_to(ed, base).and_then(|()| indent_according_to_mode(ed))
                }
                (_, Some(base)) => match super::indent::lang_indentation(ed) {
                    Some(noel_syntax::Indentation::Column(col)) => indent_line_to(ed, col),
                    Some(noel_syntax::Indentation::Relative) | None
                        if mode_lang == Some(Lang::Markdown) =>
                    {
                        indent_according_to_mode(ed)
                    }
                    _ => indent_line_to(ed, base),
                },
                _ if mode_lang.is_some_and(Lang::is_markup) => indent_line_to(ed, 0),
                _ => indent_according_to_mode(ed),
            };
            let c = ed.cur().text.marker_pos(cmark);
            ed.cur_mut().text.remove_marker(cmark);
            r?;
            if separate {
                ed.delete_region(c..c + 1)?;
            }
            ed.set_point(c);
            // An HTML comment split redoes at the inserted closing token.
            // Other modes leave point after the new starter on redo.
            let redo = if matches!(mode_lang, Some(Lang::Html | Lang::Markdown | Lang::Heex)) {
                ws_start
            } else {
                c
            };
            ed.cur_mut().text.record_unchanged(c, redo);
            Ok(())
        }
    }
}
