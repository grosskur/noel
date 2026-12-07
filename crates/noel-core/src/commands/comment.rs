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
            ch,
            "ARG",
            "Comment or uncomment the active region, or add or align this line's\ncomment. On a blank line, start a comment at the indentation. With a\nprefix argument outside a region, kill the comments on that many lines."
        ),
        cmd!(
            "comment-line",
            comment_line,
            ch,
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
    note_script_comments(ed);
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

/// What else `comment-normalize-vars` does in mhtml-ts-mode with point in
/// a `<script>` ([`Buffer::script_comment_breaks`]).
///
/// [`Buffer::script_comment_breaks`]: crate::buffer::Buffer::script_comment_breaks
fn note_script_comments(ed: &mut Editor) {
    use noel_syntax::Lang;
    if ed.cur().mode.lang() == Some(Lang::Mhtml) && ed.lang_at(ed.point()) == Some(Lang::JavaScript)
    {
        ed.cur_mut().script_comment_breaks = true;
    }
}

/// The comment syntax, if the buffer has one.
fn known_syntax(ed: &Editor) -> Option<Syntax> {
    if let Some(cs) = &ed.cur().comment_start {
        return Some(Syntax {
            start: cs.clone(),
            end: String::new(),
            starters: vec![cs.trim_end().to_string()],
            quotes: "\"'",
        });
    }
    // In mhtml-ts-mode, that of the language point is in.
    let lang = ed.cur().lang_at(ed.point())?;
    let info = lang.info();
    let start = info.comment_start?;
    // c-ts-mode's style and c++-ts-mode's, once C-c C-k has set it.
    let (start, end) = match (lang, ed.cur().block_comments) {
        (noel_syntax::Lang::C | noel_syntax::Lang::Cpp, Some(true)) => ("/* ", " */"),
        (noel_syntax::Lang::C | noel_syntax::Lang::Cpp, Some(false)) => ("// ", ""),
        _ => (start, info.comment_end),
    };
    let first = start.trim_end().to_string();
    let mut starters = vec![first.clone()];
    use noel_syntax::Lang::*;
    if matches!(
        lang,
        C | Cpp
            | CSharp
            | Go
            | Java
            | Rust
            | JavaScript
            | TypeScript
            | Tsx
            | Proto
            | Json
            | Hcl
            | Terraform
    ) {
        for s in ["//", "/*"] {
            if !starters.iter().any(|x| x == s) {
                starters.push(s.to_string());
            }
        }
    }
    // A query's comment is `;;` on a line of its own, as in Lisp, and
    // may be `;`.
    if lang == Query {
        starters.push(";".to_string());
    }
    let quotes = match lang {
        Go | JavaScript | TypeScript | Tsx => "\"'`",
        Rust | C | Proto | Json | Hcl | Terraform | Toml | Make | Query | Cmake | Html => "\"",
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
    if s.ends_with(' ') || s.is_empty() {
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

/// Whether `pos` is inside a string: from the syntax tree, or without
/// one, judged from the quote characters before it on the line.
fn in_string(st: &noel_syntax::Structure, pos: usize, quotes: &str) -> bool {
    if st.tree.is_some() {
        return st.context_at(pos) == noel_syntax::Context::String;
    }
    let t = st.text;
    let mut open: Option<char> = None;
    let mut escaped = false;
    for (_, c) in t.chars_from(t.bol(pos)).take_while(|&(p, _)| p < pos) {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' {
            escaped = true;
            continue;
        }
        match open {
            Some(q) if c == q => open = None,
            None if quotes.contains(c) => open = Some(c),
            _ => {}
        }
    }
    open.is_some()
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
    let mut pos = from;
    while pos < limit {
        if let Some(st) = syn
            .starters
            .iter()
            .find(|s| pos + s.len() <= limit && t.starts_with_at(pos, s))
            && !in_string(&structure, pos, syn.quotes)
        {
            // The starter may repeat (`##`, `///`), then whitespace.
            let rep = st.chars().last().unwrap();
            let mut end = pos + st.len();
            for (p, c) in t.chars_from(end) {
                if p >= limit || c != rep || st.starts_with("/*") {
                    break;
                }
                end = p + c.len_utf8();
            }
            for (p, c) in t.chars_from(end) {
                if p >= limit || !(c == ' ' || c == '\t') {
                    break;
                }
                end = p + c.len_utf8();
            }
            // Don't swallow the space padding before a block comment ender
            // (e.g. `/*  */` leaves point between the two spaces).
            let end_tok = syn.end.trim();
            if !end_tok.is_empty()
                && syn.end.starts_with(' ')
                && end > pos + st.len() + 1
                && t.starts_with_at(end, end_tok)
                && t.char_before(end) == Some(' ')
            {
                end -= 1;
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
        while p < t.len() {
            if t.starts_with_at(p, "*/") {
                return p + 2;
            }
            p = t.next_char_pos(p);
        }
        return t.len();
    }
    if t.starts_with_at(start, "<!--") {
        let mut p = start + 4;
        while p < t.len() {
            if t.starts_with_at(p, "-->") {
                return p + 3;
            }
            p = t.next_char_pos(p);
        }
        return t.len();
    }
    let e = t.eol(start);
    if e < t.len() { e + 1 } else { e }
}

fn line_blank(t: &Text, pos: usize) -> bool {
    let bol = t.bol(pos);
    t.slice_string(bol..t.eol(bol)).trim().is_empty()
}

/// The line's indentation (`current-indentation`).
fn indentation(ed: &Editor, pos: usize) -> usize {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    current_indentation(t, t.bol(pos), tw)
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
    let eol_col = column(ed, t.eol(pt));
    let mut max = (col + fill).saturating_sub(eol_col);
    let before = t
        .chars_before(pt)
        .take_while(|&(_, c)| c == ' ' || c == '\t')
        .last()
        .map_or(pt, |(p, _)| p);
    let min = if before == t.bol(pt) {
        0
    } else {
        // `comment-inline-offset` is 1.
        column(ed, before) + 1
    };
    if max < min {
        max = min;
    }
    let indent = indent.min(max);
    // A comment on the line before, if it fits, sets the column.
    let line = t.line_of(pt);
    if line > 0 {
        let prev = t.line_start(line - 1);
        if let Some((cs, _)) = comment_search_forward(ed.cur(), syn, prev, t.eol(prev)) {
            let other = column(ed, cs);
            if other <= max && other >= min {
                return other;
            }
        }
    }
    let (mut min, mut max) = (min, max);
    let mut l = line + 1;
    while l < t.line_count() {
        let start = t.line_start(l);
        let Some((cs, _)) = comment_search_forward(ed.cur(), syn, start, t.eol(start)) else {
            break;
        };
        let ocol = column(ed, cs);
        let omax = (ocol + fill).saturating_sub(column(ed, t.eol(start)));
        let obefore = t
            .chars_before(cs)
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

/// `comment-indent`: aligns this line's comment, or starts one at
/// `comment-column`, leaving point at the comment's text.
fn comment_indent(ed: &mut Editor) -> CmdResult {
    let syn = syntax(ed)?;
    let pt = ed.point();
    let t = &ed.cur().text;
    let bol = t.bol(pt);
    let eol = t.eol(pt);
    let found = comment_search_forward(ed.cur(), &syn, bol, eol);
    // lua-ts-mode's syntax table knows no long brackets, so a line of
    // a `--[[` comment after its first gets a comment as code does.
    let lua = ed.cur().mode.lang() == Some(noel_syntax::Lang::Lua);
    if found.is_none()
        && !lua
        && matches!(
            ed.structure().literal_at(bol),
            Some((noel_syntax::Context::Comment, _))
        )
    {
        indent_according_to_mode(ed)?;
        let e = ed.cur().text.eol(ed.point());
        ed.set_point(e);
        return Ok(());
    }
    let comment_column = if matches!(
        ed.cur().mode.lang(),
        Some(noel_syntax::Lang::Html | noel_syntax::Lang::Mhtml)
    ) {
        // `sgml-comment-indent` returns 0 (a single space after code).
        0
    } else {
        ed.get::<s::CommentColumn>().max(0) as usize
    };
    let (begpos, cpos) = match found {
        Some(f) => f,
        None => {
            ed.set_point(eol);
            let need_space = !matches!(
                ed.cur().text.char_before(eol),
                None | Some('\n' | '\t' | ' ')
            );
            indent_to(ed, comment_column, usize::from(need_space))?;
            let begpos = ed.point();
            let starter = syn.start.clone();
            ed.insert(&starter)?;
            let cpos = ed.point();
            let ender = syn.end.clone();
            ed.insert(&ender)?;
            (begpos, cpos)
        }
    };
    let cmark = ed
        .cur_mut()
        .text
        .add_marker(cpos, noel_text::Insertion::StayBefore);
    ed.set_point(begpos);
    // `comment-indent-default`: a comment after code goes to
    // `comment-column`; one alone on its line is indented like code.
    let alone = {
        let t = &ed.cur().text;
        t.slice_string(t.bol(begpos)..begpos).trim().is_empty()
    };
    let result = if alone {
        indent_according_to_mode(ed)
    } else {
        let indent = comment_choose_indent(ed, &syn, comment_column);
        let col = column(ed, ed.point());
        if col != indent {
            let t = &ed.cur().text;
            let p = ed.point();
            let ws_start = t
                .chars_before(p)
                .take_while(|&(_, c)| c == ' ' || c == '\t')
                .last()
                .map_or(p, |(q, _)| q);
            ed.replace(ws_start..p, "")?;
            indent_to(ed, indent, 0)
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
        let bol = t.bol(pt);
        if let Some((cs, _)) = comment_search_forward(ed.cur(), &syn, bol, t.eol(bol)) {
            let start = t
                .chars_before(cs)
                .take_while(|&(_, c)| c == ' ' || c == '\t')
                .last()
                .map_or(cs, |(p, _)| p);
            let end = comment_end_pos(t, cs);
            let end = if end > 0 && t.bol(end) == end && end > start {
                end - 1
            } else {
                end
            };
            let mark = ed
                .cur_mut()
                .text
                .add_marker(pt, noel_text::Insertion::StayBefore);
            crate::commands::kill::kill_region_between(ed, start, end)?;
            ed.set_point(start);
            let r = indent_according_to_mode(ed);
            let p = ed.cur().text.marker_pos(mark);
            ed.cur_mut().text.remove_marker(mark);
            r?;
            ed.set_point(p);
        }
        if has_arg {
            let t = &ed.cur().text;
            let pt = ed.point();
            let e = t.eol(pt);
            ed.set_point(if e < t.len() { e + 1 } else { e });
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
    let b = beg.max(t.bol(b.min(t.len())));
    let mut e = end;
    for (p, c) in t.chars_before(end) {
        if !matches!(c, ' ' | '\t' | '\n' | '\r') {
            e = p + c.len_utf8();
            break;
        }
        e = p;
    }
    let e = end.min(t.eol(e));
    (b, e)
}

/// `comment-region` with the default style: each nonblank line gets the
/// comment start at the region's least indentation, and the comment end
/// at its end.
fn comment_region(ed: &mut Editor, beg: usize, end: usize, arg: PrefixArg) -> CmdResult {
    combined(ed, |ed| comment_region_1(ed, beg, end, arg))
}

/// Runs `f` with its changes one combined change to undo, as Emacs's
/// `comment-region-default` and `uncomment-region-default` make theirs
/// with `combine-change-calls`: undoing it and then redoing puts point
/// back where it was before the undo, and not at the change.
fn combined(ed: &mut Editor, f: impl FnOnce(&mut Editor) -> CmdResult) -> CmdResult {
    let mark = ed.cur().text.undo_mark();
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
    let cs = padright(&syn.start);
    let ce = padleft(&syn.end);
    let saved = ed.point();
    let pmark = ed
        .cur_mut()
        .text
        .add_marker(saved, noel_text::Insertion::StayBefore);
    let t = &ed.cur().text;
    let first = t.line_of(beg);
    let last = t.line_of(end);
    let first_bol = t.line_start(first);
    let first_ind_end = crate::commands::motion::skip_whitespace(t, first_bol, t.eol(first_bol));
    let has_before = ce.is_empty() && beg > first_ind_end;
    let last_eol = t.eol(end);
    let has_after = ce.is_empty() && !t.slice_string(end..last_eol).trim().is_empty();
    let end_mark = ed
        .cur_mut()
        .text
        .add_marker(end, noel_text::Insertion::StayBefore);
    let t = &ed.cur().text;
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let min_indent = (first..=last)
        .filter(|&l| !(l == first && has_before))
        .map(|l| t.line_start(l))
        .filter(|&b| !line_blank(t, b))
        .map(|b| current_indentation(t, b, tw))
        .min()
        .unwrap_or(0);
    // Blank lines don't count for the indentation, but with
    // comment-empty-lines are commented too.
    let empty_lines = ed.get::<s::CommentEmptyLines>();
    let result = (|| -> CmdResult {
        for l in first..=last {
            if l == first && has_before {
                ed.set_point(beg);
                ed.insert(&cs)?;
                continue;
            }
            let b = ed.cur().text.line_start(l);
            if !empty_lines && line_blank(&ed.cur().text, b) {
                continue;
            }
            // `move-to-column` with FORCE, then the starter.
            let (p, col) =
                crate::display::layout::move_to_column(&ed.cur().text, b, min_indent, tw);
            ed.set_point(p);
            if col < min_indent {
                // The line ends short of the column: pad it out.
                let pad = crate::commands::edit::indent_string(ed, col, min_indent);
                ed.insert(&pad)?;
            } else if col > min_indent {
                // A tab spans the column: replace it with spaces.
                let before = ed.cur().text.prev_char_pos(p);
                let start_col = column(ed, before);
                let ws = " ".repeat(col - start_col);
                ed.replace(before..p, &ws)?;
                ed.set_point(before + (min_indent - start_col));
            }
            ed.insert(&cs)?;
            if !ce.is_empty() {
                let after_cs = ed.point();
                let e = ed.cur().text.eol(after_cs);
                // `comment-quote-nested`: the comment markers within
                // the newly commented line are quoted.
                let body = ed.cur().text.slice_string(after_cs..e);
                let quoted = quote_nested(&body, syn.start.trim(), syn.end.trim(), false);
                if quoted != body {
                    ed.replace(after_cs..e, &quoted)?;
                }
                let e = ed.cur().text.eol(ed.point());
                ed.set_point(e);
                ed.insert(&ce)?;
            }
        }
        if has_after {
            let break_at = ed.cur().text.marker_pos(end_mark);
            ed.set_point(break_at);
            ed.insert("\n")?;
            if first == last && !has_before {
                let p = ed.point();
                let t = &ed.cur().text;
                let ws = crate::commands::motion::skip_whitespace(t, p, t.eol(p));
                if ws > p {
                    ed.replace(p..ws, "")?;
                }
                indent_according_to_mode(ed)?;
            }
        }
        Ok(())
    })();
    let p = ed.cur().text.marker_pos(pmark);
    ed.cur_mut().text.remove_marker(pmark);
    ed.cur_mut().text.remove_marker(end_mark);
    ed.set_point(p);
    result
}

/// `uncomment-region`: removes the comment starters (with one space of
/// padding) and enders of the comments in `beg..end`.
fn uncomment_region(ed: &mut Editor, beg: usize, end: usize) -> CmdResult {
    combined(ed, |ed| uncomment_region_1(ed, beg, end))
}

fn uncomment_region_1(ed: &mut Editor, beg: usize, end: usize) -> CmdResult {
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
            let Some((spt, _)) = comment_search_forward(ed.cur(), &syn, pos, lim) else {
                break;
            };
            let ept = comment_end_pos(t, spt);
            let st = syn
                .starters
                .iter()
                .find(|s| t.starts_with_at(spt, s))
                .cloned()
                .unwrap_or_default();
            // The starter, repeated (for single-char starters), and one space of padding.
            let rep = st.chars().last().unwrap_or(' ');
            let mut se = spt + st.len();
            if !st.starts_with("/*") && st != "<!--" {
                for (p, c) in t.chars_from(se) {
                    if c != rep {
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
                let mut ee = ept - ender.len();
                if ee > se && t.char_before(ee) == Some(' ') {
                    ee -= 1;
                }
                cut_end = Some(ee..ept);
            }
            let mut removed = se - spt;
            if let Some(r) = cut_end {
                let body_end = r.start;
                removed += r.len();
                ed.replace(r, "")?;
                // The markers quoted within it lose a level of quoting:
                // the mode's own, so none where its comments end with
                // the line.
                if se < body_end {
                    let body = ed.cur().text.slice_string(se..body_end);
                    let unquoted = quote_nested(&body, syn.start.trim(), syn.end.trim(), true);
                    if unquoted != body {
                        removed += body.len() - unquoted.len();
                        ed.replace(se..body_end, &unquoted)?;
                    }
                }
            }
            ed.replace(spt..se, "")?;
            let t = &ed.cur().text;
            pos = ept.saturating_sub(removed).max(spt).min(t.len());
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

/// `comment-only-p`: the text is nothing but comments and whitespace.
fn comment_only(ed: &mut Editor, beg: usize, end: usize) -> Result<bool, CmdError> {
    let syn = syntax(ed)?;
    let t = &ed.cur().text;
    let mut pos = beg;
    loop {
        // Skip whitespace.
        while pos < t.len() && matches!(t.char_at(pos), Some(' ' | '\t' | '\n' | '\r' | '\x0c')) {
            pos = t.next_char_pos(pos);
        }
        if pos >= end {
            return Ok(true);
        }
        match comment_search_forward(ed.cur(), &syn, pos, t.len().min(pos + 8)) {
            Some((cs, _)) if cs == pos => pos = comment_end_pos(t, cs),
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
    if comment_only(ed, beg, end)? {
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
    indent_according_to_mode(ed)?;
    ed.insert(&padright(&syn.start))?;
    let end = padleft(&syn.end);
    if !end.is_empty() {
        let p = ed.point();
        ed.insert(&end)?;
        ed.set_point(p);
    }
    Ok(())
}

pub fn comment_line(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if let Some(r) = use_region(ed) {
        let t = &ed.cur().text;
        let (b, e) = (t.bol(r.start), t.eol(r.end));
        return comment_or_uncomment_region(ed, b, e, PrefixArg::None);
    }
    let mut n = arg.count();
    if ed.last_command == Some("comment-line-backward") && n >= 0 {
        n = -n;
    }
    let pt = ed.point();
    let t = &ed.cur().text;
    let bol = t.bol(pt);
    // `line-end-position N`.
    let line = t.line_of(pt) as i64 + n - 1;
    let line = line.clamp(0, t.line_count() as i64 - 1) as usize;
    let other = t.line_end(line);
    let (b, e) = (bol.min(other), bol.max(other));
    ed.set_point(other);
    comment_or_uncomment_region(ed, b, e, PrefixArg::None)?;
    // `forward-line 1`, then `back-to-indentation`: on the buffer's
    // last line, which has no next, that is its own indentation.
    let t = &ed.cur().text;
    let pt = ed.point();
    let e = t.eol(pt);
    let next = if e < t.len() { e + 1 } else { t.bol(e) };
    let ind = crate::commands::motion::skip_whitespace(t, next, t.eol(next));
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
            | Lang::Rust
            | Lang::Go
            | Lang::TypeScript
            | Lang::Tsx
            | Lang::JavaScript,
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
    let line = t.slice_string(t.bol(pt)..t.eol(pt));
    let chars = |s: &str| s.chars().count();
    let run =
        |s: &str, set: &[char]| -> String { s.chars().take_while(|c| set.contains(c)).collect() };
    let prefix = if let Some(i) = line.find("//") {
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
    while start > 0 && matches!(t.char_before(start), Some(' ' | '\t')) {
        start -= 1;
    }
    let end = crate::commands::motion::skip_whitespace(t, pt, t.eol(pt));
    if start < end {
        ed.replace(start..end, "")?;
    }
    crate::commands::edit::newline(ed, 1, false)?;
    let p = ed.point();
    let bol = ed.cur().text.bol(p);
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
    let eff = ed.lang_at(pt);
    note_script_comments(ed);
    let syn = known_syntax(ed);
    // The comment point is in, if any: its starter text and indentation
    // (if alone on its line).
    let comment = syn.as_ref().and_then(|syn| {
        let t = &ed.cur().text;
        let bol = t.bol(pt);
        // The starter as it is once the blanks before the break are
        // gone, which is when Emacs reads it: with the blanks after it
        // if text follows them, and bare if the break is all that does.
        let mut end = pt;
        while end > bol && matches!(t.char_before(end), Some(' ' | '\t')) {
            end -= 1;
        }
        let (start, _) = comment_search_forward(ed.cur(), syn, bol, pt)?;
        let after = comment_search_forward(ed.cur(), syn, bol, end).map_or(end, |(_, a)| a);
        let alone = t.slice_string(bol..start).trim().is_empty();
        let starter = t.slice_string(start..after.max(start));
        let alone_indent = alone.then(|| {
            let col = column(ed, start);
            let comment_column = ed.get::<s::CommentColumn>().max(0) as usize;
            col.min(comment_column.max(indentation(ed, start) + 2))
        });
        Some((starter, alone_indent))
    });
    crate::commands::edit::newline(ed, 1, false)?;
    // Delete the whitespace around the break.
    let p = ed.point();
    let t = &ed.cur().text;
    let before_nl = p - 1;
    let ws_start = t
        .chars_before(before_nl)
        .take_while(|&(_, c)| c == ' ' || c == '\t')
        .last()
        .map_or(before_nl, |(q, _)| q);
    if ws_start < before_nl {
        ed.replace(ws_start..before_nl, "")?;
    }
    let p = ed.point();
    let t = &ed.cur().text;
    let ws_end = crate::commands::motion::skip_whitespace(t, p, t.eol(p));
    if ws_end > p {
        ed.replace(p..ws_end, "")?;
    }
    use noel_syntax::Lang;
    let mode_lang = ed.cur().mode.lang();
    // Whether the comment has an end: `<!-- -->`, and `/* */` where the
    // language's own comments are `//`.
    let ended = |starter: &str| match eff {
        Some(Lang::Html | Lang::Css) => true,
        _ => starter.starts_with("/*"),
    };
    match comment {
        None => indent_according_to_mode(ed),
        // CSS `/* ... */` comments continue across lines without repeating
        // `/*` (`comment-style = 'indent`), and so does any comment with
        // an end in mhtml-ts-mode (`comment-multi-line = t`).
        Some((starter, _))
            if eff == Some(Lang::Css) || (mode_lang == Some(Lang::Mhtml) && ended(&starter)) =>
        {
            if eff != Some(Lang::JavaScript) {
                return indent_according_to_mode(ed);
            }
            // In a `<script>` js-ts-mode's rule for a block comment's
            // lines has the new one under the start of the one it was
            // broken from.
            let prev = ed.cur().text.bol(ed.point()).saturating_sub(1);
            let col = indentation(ed, prev);
            indent_line_to(ed, col)
        }
        Some((starter, alone_indent)) => {
            // HTML `<!-- ... -->` comments close on the previous line before
            // starting a new comment on this line (`sgml-comment-indent-new-line`).
            if eff == Some(noel_syntax::Lang::Html)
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
            let r = match alone_indent {
                Some(indent) => indent_line_to(ed, indent),
                None if matches!(mode_lang, Some(Lang::Html | Lang::Mhtml)) => {
                    indent_line_to(ed, 0)
                }
                None => indent_according_to_mode(ed),
            };
            let c = ed.cur().text.marker_pos(cmark);
            ed.cur_mut().text.remove_marker(cmark);
            r?;
            ed.set_point(c);
            Ok(())
        }
    }
}
