//! Replace commands (design §16): `M-%`, `C-M-%`, `replace-string`,
//! `replace-regexp`, isearch's `M-%`, and `how-many`, `flush-lines` and
//! `keep-lines`.

use noel_text::Regex;

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::isearch::{RegexpFunction, char_description};
use crate::minibuffer::{HistKind, InputOrigin, ReadOpts, format_prompt};
use crate::replace::{Replace, prefix_flags};
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "query-replace",
            query_replace,
            n,
            "FROM-STRING TO-STRING &optional DELIMITED START END BACKWARD",
            "Replace some occurrences of FROM-STRING with TO-STRING, asking about each.\nSPC or `y' replaces, DEL or `n' skips, RET or `q' stops; `?' lists the\nother answers. In an active region, only the region is affected.\nWith a prefix argument, replace whole words only; with `-', go backward."
        ),
        cmd!(
            "query-replace-regexp",
            query_replace_regexp,
            n,
            "REGEXP TO-STRING &optional DELIMITED START END BACKWARD",
            "Replace some matches of REGEXP with TO-STRING, asking about each.\nIn TO-STRING, `\\&' stands for the whole match and `\\N' for group N."
        ),
        cmd!(
            "replace-string",
            replace_string,
            n,
            "FROM-STRING TO-STRING &optional DELIMITED START END BACKWARD",
            "Replace FROM-STRING with TO-STRING from point to the end of the buffer,\nor in the active region, without asking."
        ),
        cmd!(
            "replace-regexp",
            replace_regexp,
            n,
            "REGEXP TO-STRING &optional DELIMITED START END BACKWARD",
            "Replace matches of REGEXP with TO-STRING from point to the end of the\nbuffer, or in the active region, without asking."
        ),
        cmd!(
            "isearch-query-replace",
            isearch_query_replace,
            n,
            "&optional ARG REGEXP-FLAG",
            "Start `query-replace' with the current search string."
        ),
        cmd!(
            "isearch-query-replace-regexp",
            isearch_query_replace_regexp,
            n,
            "&optional ARG",
            "Start `query-replace-regexp' with the current search string."
        ),
        cmd!(
            "how-many",
            how_many,
            n,
            "REGEXP &optional RSTART REND INTERACTIVE",
            "Count the matches of REGEXP after point, or in the active region."
        ),
        cmd!(
            "count-matches",
            how_many,
            n,
            "REGEXP &optional RSTART REND INTERACTIVE",
            "Count the matches of REGEXP after point, or in the active region."
        ),
        cmd!(
            "flush-lines",
            flush_lines,
            n,
            "REGEXP &optional RSTART REND INTERACTIVE",
            "Delete the lines after point, or in the active region, that match REGEXP."
        ),
        cmd!(
            "delete-matching-lines",
            flush_lines,
            n,
            "REGEXP &optional RSTART REND INTERACTIVE",
            "Delete the lines after point, or in the active region, that match REGEXP."
        ),
        cmd!(
            "keep-lines",
            keep_lines,
            n,
            "REGEXP &optional RSTART REND INTERACTIVE",
            "Delete the lines after point, or in the active region, that don't match REGEXP."
        ),
        cmd!(
            "delete-non-matching-lines",
            keep_lines,
            n,
            "REGEXP &optional RSTART REND INTERACTIVE",
            "Delete the lines after point, or in the active region, that don't match REGEXP."
        ),
    ]
}

/// `query-replace-from-to-separator`.
const SEPARATOR: &str = " → ";

/// `query-replace-descr`: control characters as `^X`.
fn descr(s: &str) -> String {
    char_description(s)
}

/// The active region (`use-region-p`): non-empty, in Transient Mark mode.
pub(crate) fn use_region(ed: &Editor) -> Option<std::ops::Range<usize>> {
    if !ed.get::<s::TransientMarkMode>() {
        return None;
    }
    ed.cur().region().filter(|r| !r.is_empty())
}

/// `query-replace-read-from-suggestions`: what `M-n` offers.
fn from_suggestions(ed: &Editor) -> Vec<String> {
    let mut v = Vec::new();
    if let Some(r) = use_region(ed) {
        v.push(ed.cur().text.slice_string(r));
    }
    let pt = ed.point();
    let t = &ed.cur().text;
    let mut start = pt;
    for (p, c) in t.chars_before(pt) {
        if !crate::commands::search::is_symbol_char(c) {
            break;
        }
        start = p;
    }
    let mut end = pt;
    for (p, c) in t.chars_from(pt) {
        if !crate::commands::search::is_symbol_char(c) {
            break;
        }
        end = p + c.len_utf8();
    }
    if start < end {
        v.push(t.slice_string(start..end));
    }
    v.extend(ed.histories.get(HistKind::Search).first().cloned());
    v.extend(ed.histories.get(HistKind::QueryReplace).first().cloned());
    v.dedup();
    v
}

/// `query-replace-read-args`: reads FROM, then TO, with the previous
/// pairs offered as `FROM → TO`. A previous pair, as the default or from
/// the history, brings the word or symbol search its FROM came from.
pub fn read_args(
    ed: &mut Editor,
    prompt: &str,
    regexp: bool,
) -> Result<(String, String, Option<RegexpFunction>), CmdError> {
    ed.barf_if_read_only()?;
    read_args_with(ed, prompt, regexp, None)
}

/// `read_args` for a regexp whose default is the symbol at point, as a
/// regexp (`query-replace-read-from-regexp-default` set to
/// `find-tag-default-as-regexp`), in any buffer, read-only too: the
/// prompt offers it, and an empty answer takes it, or with none the last
/// pair.
pub fn read_args_symbol_default(
    ed: &mut Editor,
    prompt: &str,
) -> Result<(String, String, Option<RegexpFunction>), CmdError> {
    let symbol =
        crate::commands::search::symbol_at_point(ed).map(|s| crate::isearch::regexp_quote(&s));
    read_args_with(ed, prompt, true, Some(symbol))
}

fn read_args_with(
    ed: &mut Editor,
    prompt: &str,
    regexp: bool,
    symbol: Option<Option<String>>,
) -> Result<(String, String, Option<RegexpFunction>), CmdError> {
    let pairs: Vec<String> = ed
        .query_replace_defaults
        .iter()
        .map(|(f, t, _)| format!("{}{SEPARATOR}{}", descr(f), descr(t)))
        .collect();
    let full_prompt = match &symbol {
        Some(d) => format_prompt(prompt, d.as_deref()),
        None => format_prompt(prompt, pairs.first().map(String::as_str)),
    };
    // The history for this question: the pairs, then the strings.
    let mut history = pairs.clone();
    history.extend(ed.histories.get(HistKind::QueryReplace).iter().cloned());
    ed.histories
        .lists
        .insert(HistKind::QueryReplaceFrom, history);
    let opts = ReadOpts {
        history: Some(HistKind::QueryReplaceFrom),
        replace_regexp: Some(regexp),
        defaults: from_suggestions(ed),
        ..Default::default()
    };
    let result = ed.read_from_minibuffer(&full_prompt, opts);
    ed.histories.lists.remove(&HistKind::QueryReplaceFrom);
    let mut from = result?;
    let origin = ed.last_input_origin.take();
    if from.is_empty() {
        if let Some(Some(d)) = &symbol {
            from = d.clone();
        } else if let Some(default) = ed.query_replace_defaults.first().cloned() {
            return Ok(default);
        }
    }
    // A pair taken from the history.
    if let Some(i) = pairs.iter().position(|p| p == &from) {
        let (f, t, searched) = ed.query_replace_defaults[i].clone();
        push_history(ed, &f);
        push_history(ed, &t);
        add_default(ed, &f, &t, searched);
        return Ok((f, t, searched));
    }
    // A string taken from the history keeps the word or symbol search an
    // isearch's `M-%` gave it, while its first character stays; so does
    // a pair's FROM.
    let searched = match &origin {
        Some(InputOrigin::History(el)) => match pairs.iter().position(|p| p == el) {
            Some(i) => ed.query_replace_defaults[i].2,
            None => ed.query_replace_props.get(el).copied(),
        },
        _ => None,
    };
    // A pair edited after it was taken: FROM and TO are either side of its
    // separator, which Emacs knows by its text property.
    if !pairs.is_empty()
        && let Some((f, t)) = from.split_once(SEPARATOR)
    {
        let (f, t) = (f.to_string(), t.to_string());
        push_history(ed, &f);
        set_props(ed, &f, searched);
        push_history(ed, &t);
        add_default(ed, &f, &t, searched);
        return Ok((f, t, searched));
    }
    push_history(ed, &from);
    set_props(ed, &from, searched);
    let to_prompt = format!("{prompt} {} with: ", descr(&from));
    let opts = ReadOpts {
        history: Some(HistKind::QueryReplace),
        defaults: vec![from.clone()],
        ..Default::default()
    };
    let to = ed.read_from_minibuffer(&to_prompt, opts)?;
    // The minibuffer added TO to the history; keep exactly one copy at
    // the front, as `add-to-history` with KEEP-ALL would.
    if ed.histories.get(HistKind::QueryReplace).first() != Some(&to) {
        push_history(ed, &to);
    }
    add_default(ed, &from, &to, searched);
    Ok((from, to, searched))
}

/// Records the word or symbol search the query-replace history's `s`
/// came from.
fn set_props(ed: &mut Editor, s: &str, searched: Option<RegexpFunction>) {
    match searched {
        Some(f) => ed.query_replace_props.insert(s.to_string(), f),
        None => ed.query_replace_props.remove(s),
    };
}

fn push_history(ed: &mut Editor, s: &str) {
    let l = ed
        .histories
        .lists
        .entry(HistKind::QueryReplace)
        .or_default();
    l.insert(0, s.to_string());
    l.truncate(100);
}

fn add_default(ed: &mut Editor, from: &str, to: &str, delimited: Option<RegexpFunction>) {
    ed.query_replace_defaults
        .retain(|(f, t, _)| (f.as_str(), t.as_str()) != (from, to));
    ed.query_replace_defaults
        .insert(0, (from.to_string(), to.to_string(), delimited));
}

/// The prompt's start: `Query replace word in region`.
fn prompt_base(ed: &Editor, start: &str, kind: &str, arg: PrefixArg) -> String {
    let mut p = start.to_string();
    match arg {
        PrefixArg::None => {}
        PrefixArg::Minus => p.push_str(" backward"),
        _ => p.push_str(" word"),
    }
    p.push_str(kind);
    if use_region(ed).is_some() {
        p.push_str(" in region");
    }
    p
}

fn replace_cmd(ed: &mut Editor, arg: PrefixArg, query: bool, regexp: bool) -> CmdResult {
    let (start, kind) = match (query, regexp) {
        (true, false) => ("Query replace", ""),
        (true, true) => ("Query replace", " regexp"),
        (false, false) => ("Replace", " string"),
        (false, true) => ("Replace", " regexp"),
    };
    let prompt = prompt_base(ed, start, kind, arg);
    let region = use_region(ed);
    let (from, to, searched) = read_args(ed, &prompt, regexp)?;
    let (delimited, backward) = prefix_flags(arg);
    ed.perform_replace(Replace {
        from,
        to,
        query,
        regexp,
        delimited: if delimited {
            Some(RegexpFunction::Word)
        } else {
            searched
        },
        region,
        backward,
        case_fold: None,
        multi: false,
    })
    .map(|_| ())
}

pub fn query_replace(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    replace_cmd(ed, arg, true, false)
}

pub fn query_replace_regexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    replace_cmd(ed, arg, true, true)
}

pub fn replace_string(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    replace_cmd(ed, arg, false, false)
}

pub fn replace_regexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    replace_cmd(ed, arg, false, true)
}

/// `M-%` in isearch: replaces the search string from where its match
/// starts, reading only the replacement.
fn isearch_replace(ed: &mut Editor, arg: PrefixArg, regexp_flag: bool) -> CmdResult {
    let Some(is) = ed.isearch.clone() else {
        return Ok(());
    };
    let backward = arg == PrefixArg::Minus;
    // A word or symbol search goes on as one (`isearch-regexp-function`).
    let delimited = if !arg.is_none() && !backward {
        Some(RegexpFunction::Word)
    } else {
        is.regexp_function
    };
    let regexp = is.regexp || regexp_flag;
    ed.isearch_done(false, true);
    let pt = ed.point();
    if let Some(oe) = is.other_end
        && (if backward { oe > pt } else { oe < pt })
    {
        ed.set_point(oe);
    }
    // Count the entire match as part of the active region whichever
    // side of it the mark lies on, including at either end of the match.
    let region = ed
        .cur()
        .region()
        .filter(|_| ed.get::<s::TransientMarkMode>())
        .map(|r| r.start.min(pt)..r.end.max(pt))
        .filter(|r| !r.is_empty());
    // FROM keeps the search's words or symbols, as Emacs's
    // `isearch-string-propertize` does for a search that isn't for a
    // regexp.
    let searched = if is.regexp { None } else { is.regexp_function };
    push_history(ed, &is.string);
    set_props(ed, &is.string, searched);
    let mut prompt = String::from("Query replace");
    if let Some(f) = delimited {
        prompt.push(' ');
        prompt.push_str(f.name());
    } else if regexp {
        prompt.push_str(" regexp");
    }
    if backward {
        prompt.push_str(" backward");
    }
    if region.is_some() {
        prompt.push_str(" in region");
    }
    let to_prompt = format!("{prompt} {} with: ", descr(&is.string));
    let opts = ReadOpts {
        history: Some(HistKind::QueryReplace),
        defaults: vec![is.string.clone()],
        ..Default::default()
    };
    let to = ed.read_from_minibuffer(&to_prompt, opts)?;
    add_default(ed, &is.string, &to, searched);
    ed.perform_replace(Replace {
        from: is.string.clone(),
        to,
        query: true,
        regexp,
        delimited,
        region,
        backward,
        case_fold: Some(is.case_fold.folds()),
        multi: false,
    })
    .map(|_| ())
}

pub fn isearch_query_replace(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    isearch_replace(ed, arg, false)
}

pub fn isearch_query_replace_regexp(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    isearch_replace(ed, arg, true)
}

/// `read-regexp` with no default: `PROMPT: `, with the regexp history.
pub(super) fn read_regexp(ed: &mut Editor, prompt: &str) -> Result<String, CmdError> {
    let opts = ReadOpts {
        history: Some(HistKind::Regexp),
        ..Default::default()
    };
    ed.read_from_minibuffer(&format_prompt(prompt, None), opts)
}

/// Compiles a regexp for the line commands, folding case unless it has
/// uppercase letters.
pub(super) fn line_regex(ed: &Editor, re: &str) -> Result<Regex, CmdError> {
    line_regex_in(ed, ed.current, re)
}

pub(super) fn line_regex_in(
    ed: &Editor,
    b: crate::buffer::BufferId,
    re: &str,
) -> Result<Regex, CmdError> {
    let fold = ed.get_in::<s::CaseFoldSearch>(b) && noel_text::regex::no_upper_case(re, true);
    let mode = ed.buf(b).mode;
    Regex::new_with_syntax(
        re,
        fold,
        mode.word_punct(),
        crate::commands::sexp::symbol_chars(mode),
    )
    .map_err(|e| invalid_regexp(&e))
}

/// The `invalid-regexp` error, its message printed as Emacs prints the
/// error's data.
pub(crate) fn invalid_regexp(e: &noel_text::regex::RegexError) -> CmdError {
    let message = crate::compile::mode::prin1_string(&e.message);
    CmdError::user(format!("Invalid regexp: {message}"))
}

/// The range a line command works on: the active region, or point to the
/// end of the buffer.
fn line_range(ed: &mut Editor) -> std::ops::Range<usize> {
    match use_region(ed) {
        Some(r) => r,
        None => ed.point()..ed.text_len(),
    }
}

pub fn how_many(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let re_s = read_regexp(ed, "How many matches for regexp")?;
    let re = line_regex(ed, &re_s)?;
    let r = line_range(ed);
    let t = &ed.cur().text;
    let mut count = 0;
    let mut pos = r.start;
    while pos < r.end {
        let Some(m) = t.search_forward(&re, pos, r.end) else {
            break;
        };
        pos = m.end();
        if m.start() == m.end() && pos < t.point_max() {
            pos = t.next_char_pos(pos);
        }
        count += 1;
    }
    let s = if count == 1 { "" } else { "s" };
    ed.message(format!("{count} occurrence{s}"));
    Ok(())
}

pub fn flush_lines(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.barf_if_read_only()?;
    let re_s = read_regexp(ed, "Flush lines containing match for regexp")?;
    let re = line_regex(ed, &re_s)?;
    let r = line_range(ed);
    ed.set_point(r.start);
    let end = ed
        .cur_mut()
        .text
        .add_marker(r.end, noel_text::Insertion::StayBefore);
    let mut pos = r.start;
    let mut count = 0;
    let result = (|| -> CmdResult {
        loop {
            let t = &ed.cur().text;
            let lim = t.marker_pos(end);
            if pos >= lim {
                break;
            }
            let Some(m) = t.search_forward(&re, pos, lim) else {
                break;
            };
            let bol = t.line_beginning(m.start());
            let next = t.line_limit(m.end());
            let next = if next < t.point_max() { next + 1 } else { next };
            ed.cur_mut()
                .text
                .delete(bol..next)
                .map_err(|e| CmdError::Internal(e.into()))?;
            pos = bol;
            count += 1;
        }
        Ok(())
    })();
    ed.cur_mut().text.remove_marker(end);
    result?;
    let s = if count == 1 { "" } else { "s" };
    ed.message(format!("Deleted {count} matching line{s}"));
    Ok(())
}

pub fn keep_lines(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    ed.barf_if_read_only()?;
    let re_s = read_regexp(ed, "Keep lines containing match for regexp")?;
    let re = line_regex(ed, &re_s)?;
    let region = use_region(ed);
    let (rstart, rend) = match region {
        Some(r) => {
            // A partial last line is left alone.
            let t = &ed.cur().text;
            let e = if r.end == t.line_beginning(r.end) || r.end == t.point_max() {
                r.end
            } else {
                t.line_beginning(r.end)
            };
            (r.start, e)
        }
        None => (ed.point(), ed.text_len()),
    };
    let t = &ed.cur().text;
    // Lines start after point: a partial first line is skipped.
    let mut start = if t.line_beginning(rstart) == rstart {
        rstart
    } else {
        let e = t.line_limit(rstart);
        if e < t.point_max() { e + 1 } else { e }
    };
    let rend = ed
        .cur_mut()
        .text
        .add_marker(rend, noel_text::Insertion::StayBefore);
    let point = ed
        .cur_mut()
        .text
        .add_marker(rstart, noel_text::Insertion::StayBefore);
    let mut pos = start;
    let result = (|| -> CmdResult {
        loop {
            let t = &ed.cur().text;
            let lim = t.marker_pos(rend);
            if pos >= lim {
                break;
            }
            match t.search_forward(&re, pos, lim) {
                None => {
                    if start < lim {
                        ed.cur_mut()
                            .text
                            .delete(start..lim)
                            .map_err(|e| CmdError::Internal(e.into()))?;
                    }
                    break;
                }
                Some(m) => {
                    let line_start = t.line_beginning(m.start());
                    let (mstart, mend) = (m.start(), m.end());
                    let mut shift = 0;
                    if start < line_start {
                        ed.cur_mut()
                            .text
                            .delete(start..line_start)
                            .map_err(|e| CmdError::Internal(e.into()))?;
                        shift = line_start - start;
                    }
                    let t = &ed.cur().text;
                    let me = mend - shift;
                    let e = t.line_limit(me);
                    start = if e < t.point_max() { e + 1 } else { e };
                    pos = me;
                    if mstart == mend && pos < t.marker_pos(rend) {
                        pos = t.next_char_pos(pos);
                    }
                }
            }
        }
        Ok(())
    })();
    let p = ed.cur().text.marker_pos(point);
    ed.cur_mut().text.remove_marker(point);
    ed.cur_mut().text.remove_marker(rend);
    ed.set_point(p);
    result
}
