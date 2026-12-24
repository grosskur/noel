//! Commands for `css-ts-mode` and `mhtml-ts-mode`: color format cycling,
//! CSS block/comment filling, and MHTML's `M-q` dispatcher.

use noel_syntax::css_colors;
use noel_syntax::{Context, Lang};

use noel_text::Text;

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::edit::indent_region_lines;
use crate::commands::fill;
use crate::commands::motion::forward_word_in;
use crate::editor::Editor;

const CH: CmdFlags = CmdFlags::CHANGES;

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "css-cycle-color-format",
            css_cycle_color_format,
            CH,
            "",
            "Cycle the CSS color at point between named, hex, and rgb()/rgba() formats."
        ),
        cmd!(
            "mhtml-ts-mode--switch-fill-defun",
            mhtml_switch_fill_defun,
            CH,
            "&optional ARG",
            "In HTML regions call `fill-paragraph'; in embedded JS or CSS call `prog-fill-reindent-defun'."
        ),
    ]
}

/// `mhtml-ts-mode--switch-fill-defun` (`M-q` in `mhtml-ts-mode`). In
/// HTML it calls `fill-paragraph` with no arguments, and so without the
/// region: the paragraph at point is filled though the mark is active.
/// In a script or a style the region is filled, as in their own modes.
pub fn mhtml_switch_fill_defun(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let pt = ed.point();
    if ed
        .lang_at(pt)
        .is_none_or(|l| matches!(l, Lang::Html | Lang::Astro))
    {
        fill::fill_paragraph_at_point(ed)
    } else {
        fill::prog_fill_reindent_defun(ed, arg)
    }
}

/// Format an alpha fraction in `[0.0, 1.0]` as Emacs's `css--format-rgba-alpha`
/// does: two decimals, integer `0` or `1` at the ends, and trailing `0` stripped.
fn format_rgba_alpha(alpha: f64) -> String {
    let rounded = (alpha * 100.0).round() / 100.0;
    if rounded <= 0.0 {
        return "0".to_string();
    }
    if rounded >= 1.0 {
        return "1".to_string();
    }
    let s = format!("{rounded:.2}");
    s.strip_suffix('0').unwrap_or(&s).to_string()
}

/// `css-cycle-color-format` (`C-c C-f` in `css-ts-mode` and `mhtml-ts-mode`):
/// named color -> hex -> `rgb()`/`rgba()` -> named color (if exact without
/// alpha) or hex.
///
/// The color is the one Emacs's three converters find, each in its own
/// way: a name that point is at the start of, or else the word before
/// point, on whatever line; a hex color at point, or else the sexp before
/// it; and an `rgb()` that point is in or at an end of. So with point
/// after `red;` or on the line below it, `red` is converted, and a
/// name's letters in a selector or a comment are a color too.
pub fn css_cycle_color_format(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let pt = ed.point();
    if try_named_to_hex(ed, pt)? || try_hex_to_rgb(ed, pt)? || try_rgb_to_named_or_hex(ed, pt)? {
        return Ok(());
    }
    ed.message("It doesn\u{2019}t look like a color at point");
    Ok(())
}

/// Replace `start..end` with `replacement`, preserving point like Emacs's
/// `(save-excursion ... (replace-match ...))`: point at or before `start`
/// stays put, point strictly inside `start..end` collapses to `start`, and
/// point at or after `end` shifts by the length difference.
fn replace_preserving_point(
    ed: &mut Editor,
    pt: usize,
    start: usize,
    end: usize,
    replacement: &str,
) -> CmdResult {
    ed.replace(start..end, replacement)?;
    let new_pt = if pt <= start {
        pt
    } else if pt < end {
        start
    } else {
        pt + replacement.len() - (end - start)
    };
    ed.set_point(new_pt);
    Ok(())
}

/// The end of the hex color that starts at `pos` (`css--colors-regexp`'s
/// `#` and three, four, six or eight hex digits, with no letter or digit
/// after them).
fn hex_color_at(t: &Text, pos: usize) -> Option<usize> {
    if t.byte_at(pos) != Some(b'#') {
        return None;
    }
    let mut end = pos + 1;
    while t.byte_at(end).is_some_and(|b| b.is_ascii_hexdigit()) {
        end += 1;
    }
    (matches!(end - pos - 1, 3 | 4 | 6 | 8) && !t.char_at(end).is_some_and(char::is_alphanumeric))
        .then_some(end)
}

/// The end of the run of ASCII letters at `pos` if it is a whole symbol
/// (`\_<...\_>` in css-mode's syntax table), which a color's name has to
/// be.
fn symbol_of_letters_at(t: &Text, pos: usize) -> Option<usize> {
    let mut end = pos;
    while t.byte_at(end).is_some_and(|b| b.is_ascii_alphabetic()) {
        end += 1;
    }
    let bounded = !t.char_before(pos).is_some_and(css_colors::is_css_symbol)
        && !t.char_at(end).is_some_and(css_colors::is_css_symbol);
    (end > pos && bounded).then_some(end)
}

/// Whether `css--colors-regexp` matches at `pos`, as `looking-at` has it,
/// case folded: a color's name, a hex color, or the start of an `rgb()`
/// or `hsl()`.
fn looking_at_color(t: &Text, pos: usize) -> bool {
    if hex_color_at(t, pos).is_some() {
        return true;
    }
    if let Some(end) = symbol_of_letters_at(t, pos) {
        let name = t.slice_string(pos..end).to_ascii_lowercase();
        return css_colors::lookup_named(&name).is_some();
    }
    // A function's name isn't a whole symbol: the paren is next.
    !t.char_before(pos).is_some_and(css_colors::is_css_symbol)
        && ["rgb(", "rgba(", "hsl(", "hsla("].iter().any(|f| {
            f.bytes().enumerate().all(|(i, b)| {
                t.byte_at(pos + i)
                    .is_some_and(|c| c.eq_ignore_ascii_case(&b))
            })
        })
}

fn try_named_to_hex(ed: &mut Editor, pt: usize) -> Result<bool, CmdError> {
    let punct = ed.word_punct();
    let t = &ed.cur().text;
    // The word at point if a color starts there (or a `#` is before it),
    // else the word before point.
    let start = if looking_at_color(t, pt) || t.char_before(pt) == Some('#') {
        pt
    } else {
        forward_word_in(t, pt, -1, punct).0
    };
    // Emacs then reads the color where the word is, and where the word
    // isn't a symbol of its own (`dark-red`) finds none and goes wrong:
    // here that is no color.
    let Some(end) = symbol_of_letters_at(t, start) else {
        return Ok(false);
    };
    let Some(rgb) = css_colors::lookup_named(&t.slice_string(start..end)) else {
        return Ok(false);
    };
    let hex = css_colors::format_hex(rgb, None);
    replace_preserving_point(ed, pt, start, end, &hex)?;
    Ok(true)
}

fn try_hex_to_rgb(ed: &mut Editor, pt: usize) -> Result<bool, CmdError> {
    let t = &ed.cur().text;
    // The color at point if it starts there (or a paren is before it),
    // else the sexp before point, and `backward-sexp`'s error if there
    // is none to move over.
    let start = if t.byte_at(pt) == Some(b'#') || t.char_before(pt) == Some('(') {
        pt
    } else {
        ed.structure()
            .forward_sexp(pt, -1)
            .map_err(|e| CmdError::user(e.message))?
    };
    let t = &ed.cur().text;
    let Some(end) = hex_color_at(t, start) else {
        return Ok(false);
    };
    let Some(((r, g, b), alpha)) = css_colors::parse_hex(&t.slice_string(start..end)) else {
        return Ok(false);
    };
    let out = match alpha {
        Some(a) => format!("rgba({r}, {g}, {b}, {})", format_rgba_alpha(a)),
        None => format!("rgb({r}, {g}, {b})"),
    };
    replace_preserving_point(ed, pt, start, end, &out)?;
    Ok(true)
}

fn try_rgb_to_named_or_hex(ed: &mut Editor, pt: usize) -> Result<bool, CmdError> {
    let t = &ed.cur().text;
    // Search within a reasonable window around point (supports multi-line rgb()).
    let near = |pos: usize| t.rope().floor_char_boundary(pos.min(t.len()));
    let win_start = t.bol(near(pt.saturating_sub(256)));
    let win_end = t.eol(near(pt + 256));
    let src = t.slice_string(win_start..win_end);
    let rel = pt - win_start;
    let bytes = src.as_bytes();

    // Find the enclosing `rgb(` or `rgba(` whose span covers `rel` (including
    // right at `r`..right after `)`).
    let mut found = None;
    let mut i = 0;
    while i < bytes.len() {
        if src[i..].starts_with("rgba(") || src[i..].starts_with("rgb(") {
            let prev_sym = src[..i]
                .chars()
                .next_back()
                .is_some_and(css_colors::is_css_symbol);
            let name_len = if src[i..].starts_with("rgba(") { 4 } else { 3 };
            if !prev_sym
                && let Some((rgb, alpha, end)) = css_colors::parse_rgb_args(&src, i + name_len + 1)
                && i <= rel
                && rel <= end
            {
                found = Some((i, end, rgb, alpha));
                break;
            }
        }
        i += src[i..].chars().next().map_or(1, char::len_utf8);
    }
    let Some((start, end, rgb, alpha)) = found else {
        return Ok(false);
    };
    let replacement = if alpha.is_none()
        && let Some(name) = css_colors::name_for_rgb(rgb)
    {
        name.to_string()
    } else {
        css_colors::format_hex(rgb, alpha)
    };
    let abs_start = win_start + start;
    let abs_end = win_start + end;
    let killed = ed.cur().text.slice_string(abs_start..abs_end);
    crate::commands::kill::kill_new(ed, killed, false);
    ed.replace(abs_start..abs_end, &replacement)?;
    ed.set_point(abs_start);
    Ok(true)
}

/// `css-fill-paragraph`, whether it filled: a `/* ... */` comment that
/// point is in or that starts on point's line is filled, and otherwise
/// the innermost bracket around point, or the next one opened on point's
/// line, has each declaration put on a line of its own and is indented.
/// Only a `{ ... }` block has declarations to find, so in a `calc(...)`
/// or a selector's brackets nothing changes. In a string, or with the
/// next opening bracket on a later line, fill the paragraph as text.
pub(crate) fn fill_paragraph(ed: &mut Editor) -> Result<bool, CmdError> {
    let pt = ed.point();
    // The comment that starts on point's line comes first, wherever
    // point is on the line, and is filled from its first paragraph; of
    // a comment that starts above, the paragraph point is in.
    let (starts_here, comment) = {
        let st = ed.structure();
        let t = st.text;
        let here = st.comment_between(t.bol(pt), t.eol(pt)).or_else(|| {
            // Recovery in a damaged attribute selector can extend
            // the closing quote into a string on the next line,
            // swallowing a complete comment after the selector.
            if st.lang != Some(Lang::Css) || !st.tree?.root_node().has_error() {
                return None;
            }
            let end = t.line_limit(pt);
            let start = t
                .chars_from(t.line_beginning(pt))
                .take_while(|&(p, _)| p < end)
                .find(|&(p, c)| {
                    c == '/'
                        && t.starts_with_at(p, "/*")
                        && st.open_quote_on_line(p, "\"'").is_none()
                })?
                .0;
            let close = t
                .chars_from(start + 2)
                .take_while(|&(p, _)| p < end)
                .find(|&(p, c)| c == '*' && t.starts_with_at(p, "*/"))?
                .0;
            Some(start..close + 2)
        });
        let around = match st.literal_at(pt) {
            Some((Context::Comment, r)) => Some(r),
            _ => None,
        };
        (here.is_some(), here.or(around))
    };
    if let Some(r) = comment {
        // In SCSS, `//` line comments are filled by `c_ts_common`, not `fill_css_comment`.
        if !ed.cur().text.starts_with_at(r.start, "/*") {
            return Ok(false);
        }
        let saved = ed
            .cur_mut()
            .text
            .add_marker(pt, noel_text::Insertion::StayBefore);
        if starts_here {
            ed.set_point((r.start + 2).min(ed.cur().len()));
        }
        let res = fill::fill_css_comment(ed, r);
        let p = ed.cur().text.marker_pos(saved);
        ed.cur_mut().text.remove_marker(saved);
        ed.set_point(p);
        return res.map(|()| true);
    }

    let block = {
        let st = ed.structure();
        if st.context_at(pt) != Context::Code {
            return Ok(false);
        }
        let t = st.text;
        // Brackets as css-mode's syntax table has them, which is what
        // Emacs asks here, of whatever kind.
        // down-list also stops at the buffer boundary when no list
        // follows. Only a stop just past an opener supplies a block.
        let next = st.down_list(pt, 1).ok().filter(|&inside| {
            st.lang != Some(Lang::Css)
                || (inside > pt && matches!(t.char_before(inside), Some('{' | '(' | '[')))
        });
        let ahead = next
            .filter(|&inside| inside <= t.eol(pt))
            .map(|inside| t.prev_char_pos(inside));
        let scan = st.character_scan();
        let open = scan.up_list(pt, -1).ok().or(ahead);
        let block = open.and_then(|o| Some(o..scan.forward_sexp(o, 1).ok()?));
        if st.lang == Some(Lang::Css) && block.is_none() {
            if open.is_some_and(|o| t.char_at(o) == Some('{')) {
                return Err(CmdError::user("Invalid search bound (wrong side of point)"));
            }
            if open.is_some() {
                return Ok(true);
            }
            if next.is_none() {
                return Err(CmdError::user(
                    "Wrong type argument: integer-or-marker-p, nil",
                ));
            }
        }
        block
    };
    let Some(block) = block else {
        return Ok(false);
    };

    let text = &mut ed.cur_mut().text;
    // Embedded CSS can have a complete parse beyond the restriction.
    // Don't split any declarations if the whole block isn't accessible.
    if block.start < text.point_min() || block.end > text.point_max() {
        return Ok(true);
    }
    let saved = text.add_marker(pt, noel_text::Insertion::StayBefore);
    let end = text.add_marker(block.end, noel_text::Insertion::Advance);
    let result = fill_block(ed, block.start, end);
    let text = &mut ed.cur_mut().text;
    let pt = text.marker_pos(saved);
    text.remove_marker(saved);
    text.remove_marker(end);
    ed.set_point(pt);
    result.map(|()| true)
}

fn fill_block(ed: &mut Editor, start: usize, end: noel_text::MarkerId) -> CmdResult {
    let mut pos = start;
    while pos < ed.cur().text.marker_pos(end) {
        let c = ed.cur().text.byte_at(pos);
        let next = pos + 1;
        pos = match c {
            Some(b'{' | b';' | b'}')
                // Not one in a string or a comment, nor in SCSS's `#{`.
                if ed.structure().context_at(next) == Context::Code
                    && ed.cur().text.char_before(pos) != Some('#') =>
            {
                if c == Some(b'}') {
                    break_before_brace(ed, pos)?
                } else {
                    break_after(ed, next)?
                }
            }
            _ => ed.cur().text.next_char_pos(pos).max(next),
        };
    }

    let t = &ed.cur().text;
    let from = (t.eol(start) + 1).min(t.len());
    let to = t.marker_pos(end);
    if from < to {
        let _ = indent_region_lines(ed, from..to);
    }
    Ok(())
}

/// The `}` at `pos` gets a line of its own, the blanks before it going
/// with it: where the scan goes on from.
fn break_before_brace(ed: &mut Editor, pos: usize) -> Result<usize, CmdError> {
    let t = &ed.cur().text;
    let bol = t.bol(pos);
    let mut p = pos;
    while p > bol && matches!(t.byte_at(p - 1), Some(b' ' | b'\t')) {
        p -= 1;
    }
    if p == bol {
        return Ok(pos + 1);
    }
    ed.replace(p..p, "\n")?;
    Ok(pos + 2)
}

/// What follows the `{` or `;` before `pos` goes to the next line. A
/// comment beside it stays on its line, unless it runs on to another
/// line, when it starts one of its own. Returns where the scan goes on
/// from.
fn break_after(ed: &mut Editor, mut pos: usize) -> Result<usize, CmdError> {
    loop {
        let st = ed.structure();
        let t = st.text;
        let eol = t.eol(pos);
        // `forward-comment`: over blank space, and a comment after it.
        while t
            .byte_at(pos)
            .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c'))
        {
            pos += 1;
        }
        let Some(comment) = st.comment_beside(pos, false) else {
            if pos < eol {
                ed.replace(pos..pos, "\n")?;
                pos += 1;
            }
            return Ok(pos);
        };
        pos = comment.end;
        if pos <= eol {
            if pos < eol {
                ed.replace(pos..pos, "\n")?;
                pos += 1;
            }
            return Ok(pos);
        }
        // A comment of several lines: it started on this line, or below.
        if comment.start >= eol {
            return Ok(pos);
        }
        ed.replace(comment.start..comment.start, "\n")?;
        pos += 1;
    }
}
