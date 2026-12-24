//! Sexp, list and defun commands (design §15.6), on the structure
//! primitives in noel-syntax, with the messages the oracle Emacs's interactive
//! commands show.

use noel_syntax::ScanError;

use crate::buffer::Mode;
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::edit::transpose_subr_with;
use crate::commands::motion::is_word_char_in;
use crate::editor::Editor;
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    let ss = CmdFlags::SHIFT_SELECT;
    let n = CmdFlags::NONE;
    let kill = CmdFlags::KILL | CmdFlags::CHANGES | CmdFlags::HANDLES_PROMPT;
    vec![
        cmd!(
            "forward-sexp",
            forward_sexp,
            ss,
            "&optional ARG INTERACTIVE",
            "Move forward across one balanced expression (sexp).\nWith ARG, do it that many times; a negative ARG moves backward."
        ),
        cmd!(
            "backward-sexp",
            backward_sexp,
            ss,
            "&optional ARG INTERACTIVE",
            "Move backward across one balanced expression (sexp)."
        ),
        cmd!(
            "kill-sexp",
            kill_sexp,
            kill,
            "&optional ARG INTERACTIVE",
            "Kill the sexp following point; with ARG, that many."
        ),
        cmd!(
            "backward-kill-sexp",
            backward_kill_sexp,
            kill,
            "&optional ARG INTERACTIVE",
            "Kill the sexp before point; with ARG, that many."
        ),
        cmd!(
            "mark-sexp",
            mark_sexp,
            n,
            "&optional ARG ALLOW-EXTEND",
            "Set the mark ARG sexps from point, activating the region.\nRepeated, or with an active region, extend the region by a sexp."
        ),
        cmd!(
            "transpose-sexps",
            transpose_sexps,
            CmdFlags::CHANGES,
            "ARG &optional INTERACTIVE",
            "Swap the sexps around point, leaving point after both.\nWith ARG, move the sexp before point past ARG sexps."
        ),
        cmd!(
            "forward-list",
            forward_list,
            ss,
            "&optional ARG INTERACTIVE",
            "Move forward across one balanced group of brackets."
        ),
        cmd!(
            "backward-list",
            backward_list,
            ss,
            "&optional ARG INTERACTIVE",
            "Move backward across one balanced group of brackets."
        ),
        cmd!(
            "backward-up-list",
            backward_up_list,
            ss,
            "&optional ARG ESCAPE-STRINGS NO-SYNTAX-CROSSING",
            "Move backward out of one level of brackets, or out of a string."
        ),
        cmd!(
            "up-list",
            up_list,
            ss,
            "&optional ARG ESCAPE-STRINGS NO-SYNTAX-CROSSING",
            "Move forward out of one level of brackets, or out of a string."
        ),
        cmd!(
            "down-list",
            down_list,
            ss,
            "&optional ARG INTERACTIVE",
            "Move forward down one level of brackets."
        ),
        cmd!(
            "beginning-of-defun",
            beginning_of_defun,
            ss,
            "&optional ARG",
            "Move to the beginning of the function definition around or before point.\nThe first time, the mark is set where point was."
        ),
        cmd!(
            "end-of-defun",
            end_of_defun,
            ss,
            "&optional ARG INTERACTIVE",
            "Move to the end of the function definition around or after point.\nThe first time, the mark is set where point was."
        ),
        cmd!(
            "mark-defun",
            mark_defun,
            n,
            "&optional ARG INTERACTIVE",
            "Put the region around the function definition at or after point,\nwith the comments and blank lines before it."
        ),
        cmd!(
            "python-mark-defun",
            python_mark_defun,
            n,
            "&optional ALLOW-EXTEND",
            "Mark the Python function or class at or after point.\nOn a definition line, start the search from the end of the line."
        ),
        cmd!(
            "noel-inspect-syntax",
            noel_inspect_syntax,
            n,
            "",
            "Show the syntax tree's nodes from the root to the one at point, for\ntuning highlight queries and indentation rules."
        ),
    ]
}

/// A scan error as an interactive command reports it.
fn user(msg: &str) -> CmdError {
    CmdError::user(msg)
}

fn scan_err(e: ScanError) -> CmdError {
    CmdError::user(e.message)
}

pub fn forward_sexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_sexp(ed, arg.count())
}

pub fn backward_sexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_sexp(ed, -arg.count())
}

/// `forward-sexp` from point, `n` times: where it comes to. Where the
/// mode's is treesit's over lists it goes a sexp at a time, and one it
/// can't get over stops it there, point left where it had got to.
fn sexps_from_point(ed: &mut Editor, n: i64) -> Result<usize, CmdError> {
    let error = || {
        user(if n > 0 {
            "No next sexp"
        } else {
            "No previous sexp"
        })
    };
    let pt = ed.point();
    if !ed.structure().sexp_steps() {
        return ed.structure().forward_sexp(pt, n).map_err(|_| error());
    }
    let mut p = pt;
    for _ in 0..n.unsigned_abs() {
        match ed.structure().forward_sexp(p, n.signum()) {
            Ok(q) => p = q,
            Err(_) => {
                ed.set_point(p);
                return Err(error());
            }
        }
    }
    Ok(p)
}

fn move_sexp(ed: &mut Editor, n: i64) -> CmdResult {
    ed.scan_page_syntax();
    if let Some(scan) = ed.mini_scan() {
        let p = noel_syntax::Structure::new(&scan.text, None, None)
            .forward_sexp(scan.point, n)
            .map_err(|_| {
                user(if n > 0 {
                    "No next sexp"
                } else {
                    "No previous sexp"
                })
            })?;
        scan.set_point(ed, p);
        return Ok(());
    }
    let p = sexps_from_point(ed, n)?;
    ed.set_point(p);
    Ok(())
}

fn kill_sexp_n(ed: &mut Editor, n: i64) -> CmdResult {
    super::kill::kill_by_motion(ed, |ed| move_sexp(ed, n))
}

pub fn kill_sexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    kill_sexp_n(ed, arg.count())
}

pub fn backward_kill_sexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    kill_sexp_n(ed, -arg.count())
}

/// `mark-sexp`'s error: "No sexp to select" when it ran off the end of
/// the list, else the scan error's reason.
fn select_err(e: ScanError, more: bool) -> CmdError {
    match e.reason {
        Some("Containing expression ends prematurely") => user(if more {
            "No more sexp to select"
        } else {
            "No sexp to select"
        }),
        Some(r) => user(r),
        None => user(&e.message),
    }
}

pub fn mark_sexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let mark = ed.cur().mark_pos();
    let extend = (ed.last_command == Some("mark-sexp") && mark.is_some())
        || (ed.get::<s::TransientMarkMode>() && ed.cur().mark_active);
    if let Some(scan) = ed.mini_scan() {
        let from = if extend {
            scan.mark.unwrap_or(scan.point)
        } else {
            scan.point
        };
        let n = if arg.is_none() && from < scan.point {
            -1
        } else {
            arg.count()
        };
        let p = noel_syntax::Structure::new(&scan.text, None, None)
            .forward_sexp(from, n)
            .map_err(|e| select_err(e, extend))?;
        scan.set_mark(ed, p, !extend);
        return Ok(());
    }
    if extend && let Some(m) = mark {
        let pt = ed.point();
        let n = if arg.is_none() {
            if m < pt { -1 } else { 1 }
        } else {
            arg.count()
        };
        let p = ed
            .structure()
            .forward_sexp(m, n)
            .map_err(|e| select_err(e, true))?;
        ed.cur_mut().set_mark_pos(p);
        return Ok(());
    }
    let pt = ed.point();
    let p = ed
        .structure()
        .forward_sexp(pt, arg.count())
        .map_err(|e| select_err(e, false))?;
    ed.push_mark(p, false, true);
    Ok(())
}

/// The current buffer's word and symbol characters (`\sw\|\s_`).
fn symbol_constituent(ed: &Editor, c: char) -> bool {
    symbol_constituent_in(ed.cur().mode, c)
}

/// The word and symbol characters (`\sw\|\s_`) of a buffer in `mode`:
/// non-ASCII symbols are symbol characters in every mode.
pub fn symbol_constituent_in(mode: Mode, c: char) -> bool {
    is_word_char_in(c, mode.word_punct())
        || symbol_chars(mode).contains(c)
        || (!c.is_ascii() && noel_text::regex::is_symbol_char(c))
}

/// The ASCII symbol characters of a buffer in `mode`.
pub fn symbol_chars(mode: Mode) -> &'static str {
    match mode.lang() {
        Some(l) => l.info().symbol_chars,
        None => "&*+-/<=>_|",
    }
}

/// Punctuation for `skip-syntax-* " ."`: not a word, symbol, bracket or
/// quote character, nor the `#` that starts a comment in the languages
/// where it does, whose syntax is a comment starter's. sgml-mode's
/// table, which the HTML modes have, makes brackets of `<` and `>`, and
/// in it and in css-mode's a backquote is punctuation.
fn punct_or_space(ed: &Editor, c: char) -> bool {
    use noel_syntax::Lang;
    let lang = ed.cur().mode.lang();
    let starts_comment = c == '#'
        && lang
            .and_then(|l| l.info().comment_start)
            .is_some_and(|s| s.starts_with('#'));
    let sgml = lang.is_some_and(Lang::is_markup);
    let delimiter = match c {
        '<' | '>' => sgml,
        // Atom and attribute prefixes stop a punctuation skip.
        ':' | '@' if lang == Some(Lang::Elixir) => true,
        '$' if matches!(lang, Some(Lang::Bash | Lang::Cmake)) => true,
        // An escape starts a sexp, including inside a comment.
        '\\' if matches!(
            lang,
            Some(Lang::Go | Lang::C | Lang::Cmake | Lang::Json | Lang::Starlark | Lang::Proto)
        ) =>
        {
            true
        }
        '(' | ')' | '`' if lang == Some(Lang::Yaml) => false,
        '\'' | '`' if matches!(lang, Some(Lang::Cmake | Lang::Starlark | Lang::Proto)) => false,
        '\'' | '`'
            if matches!(
                lang,
                Some(Lang::GoMod | Lang::GoWork | Lang::Hcl | Lang::Terraform)
            ) =>
        {
            false
        }
        // Text mode treats both double quotes and backquotes as
        // punctuation. The words inside transpose independently.
        '"' | '`' if matches!(lang, None | Some(Lang::Sql)) => false,
        // Markdown pairs backquotes around a code span.
        '"' if lang == Some(Lang::Markdown) => false,
        '`' => !(sgml || matches!(lang, Some(Lang::Css | Lang::Scss | Lang::Go))),
        _ => "()[]{}\"'".contains(c),
    };
    c.is_whitespace() || !(starts_comment || symbol_constituent(ed, c) || delimiter)
}

/// What `skip-syntax-backward " ."` passes: blanks and punctuation, but
/// no newline where one ends a comment. In those modes the skip stops
/// at the line's start.
fn blank_or_punct(ed: &Editor, c: char) -> bool {
    use noel_syntax::Lang;
    let ends_comment = ed.cur().mode.lang().is_some_and(|l| {
        !matches!(
            l,
            Lang::Markdown
                | Lang::Diff
                | Lang::GoWork
                | Lang::Proto
                | Lang::Css
                | Lang::Html
                | Lang::Mhtml
                | Lang::Xml
                | Lang::Astro
                | Lang::Erb
                | Lang::Vue
                | Lang::Svelte
                | Lang::Heex
                | Lang::Ocaml
                | Lang::OcamlInterface
        )
    });
    !(c == '\n' && ends_comment) && punct_or_space(ed, c)
}

/// `transpose-sexps-default-function`: the two ends of the sexp to move,
/// in `arg`'s direction from point.
fn sexp_ends(ed: &mut Editor, arg: i64) -> Result<(usize, usize), CmdError> {
    let pt = ed.point();
    let not_between = || user("Not between two complete sexps");
    // Tree-sitter modes transpose named nodes in code, falling back to the
    // character scan where no named sibling exists.
    if let Some(ends) = ed.structure().transpose_sexp_ends(pt, arg) {
        return Ok(ends);
    }
    let t = &ed.cur().text;
    let make = ed.cur().mode.lang() == Some(noel_syntax::Lang::Make);
    let symbol = |at, c| {
        symbol_constituent(ed, c)
            || (matches!(c, '@' | '?')
                && ed.cur().mode.lang() == Some(noel_syntax::Lang::Bash)
                && t.char_before(at) == Some('$'))
            || (c == '#'
                && (ed.cur().structure().shell_symbol_hash(at)
                    || (make && ed.cur().structure().make_symbol_hash(at))))
    };
    let on_symbol = if arg > 0 {
        t.char_at(pt).is_some_and(|c| symbol(pt, c))
    } else {
        t.char_before(pt)
            .is_some_and(|c| symbol(pt - c.len_utf8(), c))
    };
    if on_symbol {
        // Inside or at a symbol: from its edge.
        let t = &ed.cur().text;
        let edge = if arg > 0 {
            let mut p = pt;
            for (q, c) in t.chars_before(pt) {
                if !symbol(q, c) {
                    break;
                }
                p = q;
            }
            p
        } else {
            let mut p = pt;
            for (q, c) in t.chars_from(pt) {
                if !symbol(q, c) {
                    break;
                }
                p = q + c.len_utf8();
            }
            p
        };
        ed.set_point(edge);
        let other = ed
            .structure()
            .forward_sexp(edge, arg)
            .map_err(|_| not_between())?;
        return Ok((other, edge));
    }
    // Between sexps: back over spaces and punctuation first.
    let t = &ed.cur().text;
    let angle_delimiter = |q, c| matches!(c, '<' | '>') && ed.cur().structure().angle_delimiter(q);
    let skippable = |q, c| match c {
        '\n' if make => t.char_before(q) == Some('\\'),
        '\\' if make => t.char_at(q + 1) == Some('\n'),
        '>' if ed.cur().structure().stray_template_angle(q) => true,
        '@' | '?' if symbol(q, c) => false,
        _ => !angle_delimiter(q, c) && blank_or_punct(ed, c),
    };
    let mut p = pt;
    if arg > 0 {
        for (q, c) in t.chars_before(pt) {
            if !skippable(q, c) {
                break;
            }
            p = q;
        }
    } else {
        for (q, c) in t.chars_from(pt) {
            if !skippable(q, c) {
                break;
            }
            p = q + c.len_utf8();
        }
    }
    ed.set_point(p);
    let other = match ed.structure().forward_sexp(p, arg) {
        Ok(o) => o,
        // Point stays where the step back over blanks and punctuation
        // left it, as in Emacs, which signals the error from there.
        Err(_) => return Err(not_between()),
    };
    // Then over whitespace, whole comments and punctuation the other
    // way, as `forward-comment` and `skip-syntax-forward "."` go.
    let mut q = p;
    loop {
        // Just before a line-ending newline, a backward scan still
        // starts inside the line comment. Only skip the whole comment
        // once the scan crosses that newline from the following line.
        if !(arg < 0
            && q == p
            && matches!(
                ed.cur().mode.lang(),
                Some(
                    noel_syntax::Lang::Starlark
                        | noel_syntax::Lang::Sql
                        | noel_syntax::Lang::Yaml
                        | noel_syntax::Lang::Make
                        | noel_syntax::Lang::GoMod
                        | noel_syntax::Lang::Hcl
                        | noel_syntax::Lang::Terraform
                )
            ))
            && let Some(c) = ed.structure().comment_beside(q, arg < 0)
        {
            q = if arg > 0 { c.end } else { c.start };
            continue;
        }
        let t = &ed.cur().text;
        let next = if arg > 0 {
            t.char_at(q)
        } else {
            t.char_before(q)
        };
        match next {
            Some('<' | '>')
                if ed
                    .cur()
                    .structure()
                    .angle_delimiter(if arg > 0 { q } else { q - 1 }) =>
            {
                break;
            }
            Some('@' | '?')
                if ed.cur().mode.lang() == Some(noel_syntax::Lang::Bash)
                    && t.char_before(if arg > 0 { q } else { q - 1 }) == Some('$') =>
            {
                break;
            }
            Some('\\') if make && t.char_at(if arg > 0 { q + 1 } else { q }) != Some('\n') => break,
            Some(c) if punct_or_space(ed, c) && arg > 0 => q += c.len_utf8(),
            Some(c) if punct_or_space(ed, c) => q -= c.len_utf8(),
            _ => break,
        }
    }
    ed.set_point(q);
    Ok((other, q))
}

pub fn transpose_sexps(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    // Looking back for the edge of a symbol leaves its final
    // constituent matched before the text moves.
    if ed.cur().mode.lang() == Some(noel_syntax::Lang::Sql) {
        let p = ed.point();
        let t = &ed.cur().text;
        if p > t.point_min()
            && t.char_before(p).is_some_and(|c| symbol_constituent(ed, c))
            && !t.char_at(p).is_some_and(|c| symbol_constituent(ed, c))
        {
            let from = t.prev_char_pos(p);
            super::sql::remember_search(ed.cur_mut(), from..p);
        }
    }
    // A backward scan before the first input sexp crosses the prompt.
    // Leave point at the end of its last symbol when the edit fails.
    if ed.current == ed.minibuffer
        && arg.count() != 0
        && let Some(m) = &ed.mini
        && ed
            .cur()
            .text
            .chars_before(ed.point())
            .all(|(_, c)| blank_or_punct(ed, c))
    {
        let end = m.prompt.trim_end_matches(|c| blank_or_punct(ed, c)).len();
        if end < m.prompt.len() {
            ed.set_point(0);
            ed.mini.as_mut().unwrap().prompt_point = Some(end);
            return Err(user("Text is read-only"));
        }
    }
    transpose_subr_with(ed, &sexp_ends, arg.count())
}

pub fn forward_list(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_list(ed, arg.count())
}

pub fn backward_list(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    move_list(ed, arg.count().saturating_neg())
}

fn move_list(ed: &mut Editor, n: i64) -> CmdResult {
    if let Some(scan) = ed.mini_scan() {
        let p = noel_syntax::Structure::new(&scan.text, None, None)
            .forward_list(scan.point, n)
            .map_err(|_| {
                user(if n > 0 {
                    "No next group"
                } else {
                    "No previous group"
                })
            })?;
        scan.set_point(ed, p);
        return Ok(());
    }
    // A failed character scan leaves point where it started. Tree-sitter
    // commits each successful step, like sexp motion above.
    let steps = ed.structure().list_steps();
    let count = if steps { n.unsigned_abs() } else { 1 };
    let distance = if steps { n.signum() } else { n };
    for _ in 0..count {
        let pt = ed.point();
        let p = ed.structure().forward_list(pt, distance).map_err(|_| {
            user(if n > 0 {
                "No next group"
            } else {
                "No previous group"
            })
        })?;
        ed.set_point(p);
    }
    Ok(())
}

pub fn backward_up_list(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    up_lists(ed, -arg.count())
}

pub fn up_list(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    up_lists(ed, arg.count())
}

/// `up-list` with `n`, and `backward-up-list` with its negative. In
/// Python the keys are python-mode's own commands, which go out of
/// blocks too.
fn up_lists(ed: &mut Editor, n: i64) -> CmdResult {
    if let Some(scan) = ed.mini_scan() {
        match noel_syntax::Structure::new(&scan.text, None, None).up_list(scan.point, n) {
            Ok(p) => scan.set_point(ed, p),
            Err(e) => {
                if e.reason.is_none() {
                    scan.set_point(ed, e.obstacle.start);
                }
                return Err(scan_err(e));
            }
        }
        return Ok(());
    }
    let pt = ed.point();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let offset = ed.get::<s::IndentOffset>().max(1) as usize;
    let python = if ed.cur().mode.treesit() {
        ed.structure().python_up_list(pt, n, tw, offset)
    } else {
        None
    };
    let r = match python {
        Some(r) => r,
        None => ed.structure().up_list(pt, n),
    };
    match r {
        Ok(p) => {
            ed.set_point(p);
            Ok(())
        }
        // With fewer levels than asked for, point stays at the last one
        // it got out of, where Emacs signals the error from.
        Err(e) => {
            if e.reason.is_none() {
                ed.set_point(e.obstacle.start);
            }
            Err(scan_err(e))
        }
    }
}

pub fn down_list(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    ed.scan_page_syntax();
    let error = |e: ScanError| {
        if e.reason.is_some() {
            user("At bottom level")
        } else {
            scan_err(e)
        }
    };
    let n = arg.count();
    // Each level reached sticks, even if the next scan fails.
    for _ in 0..n.unsigned_abs() {
        let pt = ed.point();
        let p = ed.structure().down_list(pt, n.signum()).map_err(error)?;
        if pt == p {
            break;
        }
        ed.set_point(p);
    }
    Ok(())
}

/// The first `C-M-a` or `C-M-e` in a row sets the mark where point was,
/// unless the region is active.
fn push_mark_once(ed: &mut Editor, name: &str) {
    let first = ed.last_command != Some(name);
    let active = ed.get::<s::TransientMarkMode>() && ed.cur().mark_active;
    if first && !active {
        let pt = ed.point();
        ed.push_mark(pt, false, false);
    }
}

fn hcl_mode(ed: &Editor) -> bool {
    matches!(
        ed.cur().mode.lang(),
        Some(noel_syntax::Lang::Hcl | noel_syntax::Lang::Terraform)
    )
}

pub fn beginning_of_defun(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = arg.count();
    let pt = ed.point();
    if hcl_mode(ed) {
        let start = ed.structure().hcl_block_start(pt, n);
        ed.set_point(start);
        return Ok(());
    }
    push_mark_once(ed, "beginning-of-defun");
    if let Some(scan) = ed.mini_scan() {
        let p = noel_syntax::Structure::new(&scan.text, None, None)
            .beginning_of_defun(scan.point, n)
            .unwrap_or(if n >= 0 { 0 } else { scan.text.point_max() });
        scan.set_point(ed, p);
        return Ok(());
    }
    if ed.cur().mode.lang() == Some(noel_syntax::Lang::Diff) {
        let t = &ed.cur().text;
        let p = if n > 0 {
            super::diff::file_start(t, pt)?
        } else {
            super::diff::file_ends(t, pt, n.unsigned_abs())
        };
        ed.set_point(p);
        return Ok(());
    }
    let len = ed.cur().len();
    let p = ed
        .structure()
        .beginning_of_defun(pt, n)
        .unwrap_or(if n >= 0 { 0 } else { len });
    ed.set_point(p);
    Ok(())
}

pub fn end_of_defun(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = arg.count();
    let pt = ed.point();
    if hcl_mode(ed) {
        let Some(end) = ed.structure().hcl_block_end(pt, n) else {
            ed.set_point(ed.text_len());
            return Err(user("End of buffer"));
        };
        ed.set_point(end);
        return Ok(());
    }
    push_mark_once(ed, "end-of-defun");
    if let Some(scan) = ed.mini_scan() {
        let p = noel_syntax::Structure::new(&scan.text, None, None)
            .end_of_defun(scan.point, n)
            .unwrap_or(if n >= 0 { scan.text.point_max() } else { 0 });
        scan.set_point(ed, p);
        return Ok(());
    }
    if ed.cur().mode.lang() == Some(noel_syntax::Lang::Diff) {
        ed.set_point(ed.cur().text.line_limit(pt));
        ed.set_point(super::diff::defun_end(&ed.cur().text, pt, n)?);
        return Ok(());
    }
    let len = ed.cur().len();
    let p = ed
        .structure()
        .end_of_defun(pt, n)
        .unwrap_or(if n >= 0 { len } else { 0 });
    if n > 0 && p == len {
        check_defun_end(ed, pt, n, false)?;
    }
    ed.set_point(p);
    Ok(())
}

fn check_defun_end(ed: &mut Editor, pt: usize, n: i64, marking: bool) -> CmdResult {
    if let Some((start, error)) = ed.structure().default_defun_error(pt, n, marking) {
        ed.set_point(start);
        return Err(user(error.reason.unwrap_or(&error.message)));
    }
    Ok(())
}

fn extend_defun_mark(
    ed: &mut Editor,
    mut p: usize,
    mut count: i64,
    diff: bool,
) -> Result<usize, CmdError> {
    let mut wrapped = None;
    while count > 0 {
        let next = if diff {
            super::diff::defun_end(&ed.cur().text, p, 1)?
        } else {
            ed.structure().end_of_next_defun(p)
        };
        if p == next {
            break;
        }
        count -= 1;
        // HCL wraps around after the last declaration. Skip complete
        // cycles for a large numeric prefix.
        if next < p {
            if let Some((start, left)) = wrapped
                && start == next
            {
                count %= left - count;
            }
            wrapped = Some((next, count));
        }
        p = next;
    }
    Ok(p)
}

fn python_mark_defun(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let pt = ed.point();
    if ed.structure().python_defun_header(pt) {
        ed.set_point(ed.cur().text.line_limit(pt));
    }
    mark_defun(ed, arg)
}

pub fn mark_defun(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let mut n = arg.count();
    // A negative argument marks defuns backward, and so does each
    // `C-M-h` right after it (Emacs's `mark-defun-back`).
    if ed.last_command == Some("mark-defun-back") {
        n = -n;
    }
    if n < 0 {
        ed.this_command = Some("mark-defun-back");
    }
    if n > 0
        && let Some(scan) = ed.mini_scan()
    {
        let structure = noel_syntax::Structure::new(&scan.text, None, None);
        let extend = ed.region_active() && scan.mark.is_some_and(|m| m != scan.point);
        let (start, mut end, mut rest) = if extend {
            (scan.point, scan.mark.unwrap(), n)
        } else if let Some(r) = structure.defun_range(scan.point) {
            (r.start, r.end, n - 1)
        } else {
            return Ok(());
        };
        while rest > 0 {
            let next = structure.end_of_next_defun(end);
            if next == end {
                break;
            }
            end = next;
            rest -= 1;
        }
        scan.set_mark(ed, end, !extend);
        scan.set_point(ed, start);
        return Ok(());
    }
    let region =
        ed.get::<s::TransientMarkMode>() && ed.cur().region().is_some_and(|r| !r.is_empty());
    let pt = ed.point();
    let diff = ed.cur().mode.lang() == Some(noel_syntax::Lang::Diff);
    if diff && !region {
        return super::diff::mark_file(ed, n);
    }
    let to = if region && n >= 0 {
        // Extend the region to the end of the next defun.
        let m = ed.cur().mark_pos().unwrap_or(pt);
        // Without a block header, HCL's failed extension leaves
        // the existing region intact, including point.
        if n > 0 && hcl_mode(ed) && ed.structure().hcl_block_end(m, 1).is_none() {
            return Err(user("End of buffer"));
        }
        let p = extend_defun_mark(ed, m, n, diff)?;
        ed.cur_mut().set_mark_pos(p);
        pt
    } else if region {
        // Or back to the start of the defun before.
        if diff {
            super::diff::file_start(&ed.cur().text, pt)?
        } else {
            ed.structure().beginning_of_defun_comments(pt, -n)
        }
    } else if n > 0 {
        let Some(r) = ed.structure().defun_range(pt) else {
            if hcl_mode(ed) {
                ed.push_mark(pt, false, false);
                ed.set_point(ed.text_len());
                return Err(user("End of buffer"));
            }
            return Ok(());
        };
        ed.push_mark(pt, false, false);
        if r.end == ed.text_len() {
            check_defun_end(ed, pt, 1, true)?;
        }
        let end = extend_defun_mark(ed, r.end, n - 1, false)?;
        ed.push_mark(end, false, true);
        if r.start == 0 {
            super::motion::goto_bob(ed);
        } else {
            ed.set_point(r.start);
        }
        return Ok(());
    } else {
        let Some(r) = ed.structure().defun_range_back_for_mark(pt) else {
            return Ok(());
        };
        ed.push_mark(pt, false, false);
        if r.end == ed.text_len() {
            check_defun_end(ed, pt, 1, true)?;
        }
        let mut p = r.start;
        if n != -1 {
            p = ed.structure().defun_line(p, -n - 1);
        }
        ed.push_mark(r.end, false, true);
        p
    };
    // Point goes back over blanks and on to the next line, to take in
    // the blank lines above a defun; with a region to extend, from
    // wherever it is.
    let t = &ed.cur().text;
    let to = match t.chars_before(to).find(|&(_, c)| !c.is_whitespace()) {
        Some((q, _)) => t.next_char_pos(t.eol(q)),
        None => 0,
    };
    ed.set_point(to);
    Ok(())
}

pub fn noel_inspect_syntax(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let pt = ed.point();
    let st = ed.structure();
    if st.tree.is_none() {
        return Err(user("This buffer has no syntax tree"));
    }
    let path = st.node_path(pt);
    ed.message(path);
    Ok(())
}
