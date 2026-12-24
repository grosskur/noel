//! Indentation commands and helpers (`TAB`, `C-M-\`, `C-x TAB`, `M-i`).

use crate::command::{CmdError, CmdResult, PrefixArg};
use crate::commands::edit::line_blank;
use crate::commands::motion::skip_whitespace;
use crate::display::layout::{self, current_column};
use crate::editor::Editor;
use crate::settings::s;
use noel_syntax::{Indentation, Lang};
use noel_text::Text;

pub fn indent_according_to_mode(ed: &mut Editor) -> CmdResult {
    let ind = lang_indentation(ed);
    indent_line_as(ed, ind)?;
    python_closes_message(ed);
    Ok(())
}

/// After python-mode indents a line that closes a block, it names the
/// block's first line (`python-info-dedenter-opening-block-message`).
fn python_closes_message(ed: &mut Editor) {
    let lang = noel_syntax::Lang::Python;
    if ed.cur().mode.lang() != Some(lang) {
        return;
    }
    ed.update_syntax();
    let opts = indent_options(ed, lang);
    let pt = ed.point();
    let b = ed.cur();
    let Some(tree) = b.syntax.as_ref().and_then(|s| s.tree()) else {
        return;
    };
    let line = b.text.line_of(pt);
    if let Some(pos) = noel_syntax::closed_block(tree, &b.text, line, &opts) {
        let msg = format!(
            "Closes {}",
            b.text.slice_string(pos..b.text.line_limit(pos))
        );
        ed.message(msg);
    }
}

/// The engine's options for `lang` in the current buffer.
fn indent_options(ed: &Editor, lang: noel_syntax::Lang) -> noel_syntax::IndentOptions {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let mut opts = noel_syntax::IndentOptions::for_mode(lang, tw);
    opts.offset = ed.get::<s::IndentOffset>().max(1) as usize;
    opts.style =
        noel_syntax::CStyle::from_name(&ed.get::<s::CTsModeIndentStyle>()).unwrap_or_default();
    opts.continuation_lines = ed.get::<s::LuaTsIndentContinuationLines>();
    opts.tag_relative_indent =
        noel_syntax::TagRelativeIndent::from_name(&ed.get::<s::MhtmlTsModeTagRelativeIndent>())
            .unwrap_or_default();
    opts.mhtml_js_css_offset = ed.get::<s::MhtmlTsJsCssIndentOffset>().max(0) as usize;
    // A `<script>`'s and a `<style>`'s lines go by their languages'
    // offsets, as Emacs's by `js-indent-level` and `css-indent-offset`.
    let of = |l| ed.language_setting::<s::IndentOffset>(l).max(1) as usize;
    opts.js_offset = of(noel_syntax::Lang::JavaScript);
    opts.css_offset = of(noel_syntax::Lang::Css);
    opts
}

/// Indents the current line as `ind` says, outside of `TAB`: a cycling
/// line goes to the first candidate, and a Makefile's recipe tab is left
/// for `TAB` to insert. Without an engine, `indent-relative`.
pub(super) fn indent_line_as(ed: &mut Editor, ind: Option<Indentation>) -> CmdResult {
    match ind {
        Some(Indentation::Column(c)) => lang_indent_line_to(ed, c),
        Some(Indentation::Warning(c, message)) => {
            ed.message(message);
            lang_indent_line_to(ed, c)
        }
        Some(Indentation::Cycle(cols)) => {
            lang_indent_line_to(ed, cols.first().copied().unwrap_or(0))
        }
        Some(Indentation::Keep | Indentation::Tab) => Ok(()),
        Some(Indentation::Error(message)) => Err(CmdError::user(message)),
        Some(Indentation::Relative) | None => indent_relative_line(ed),
    }
}

/// Indents the current line to `column` as the mode's indentation
/// function does: CC Mode replaces all of the indentation when its column
/// is wrong, the others, treesit's among them, use `indent-line-to`.
fn lang_indent_line_to(ed: &mut Editor, column: usize) -> CmdResult {
    let mode = ed.cur().mode;
    // hcl-mode removes and rebuilds indentation on every request.
    // Even an unchanged column can modify the buffer and move markers.
    if matches!(mode.lang(), Some(Lang::Hcl | Lang::Terraform)) {
        let t = &ed.cur().text;
        let bol = t.line_beginning(ed.point());
        let end = skip_whitespace(t, bol, t.line_limit(bol));
        if bol < end {
            // HCL deletes backward from the first nonblank character.
            // Undo restores point on that side of the whitespace.
            if ed.point() < end {
                ed.set_point(end);
            }
            ed.delete_region(bol..end)?;
        }
    }
    if !mode.treesit() && matches!(mode.lang(), Some(Lang::C | Lang::Proto)) {
        let tw = ed.get::<s::TabWidth>().max(1) as usize;
        let t = &ed.cur().text;
        let bol = t.line_beginning(ed.point());
        if current_indentation(t, bol, tw) != column {
            let ind_end = skip_whitespace(t, bol, t.line_limit(bol));
            ed.delete_region(bol..ind_end)?;
        }
    }
    indent_line_to(ed, column)
}

/// The language's indentation for the current line (design §15.5), or
/// `None` in text mode and in a language buffer without a syntax tree.
pub(super) fn lang_indentation(ed: &mut Editor) -> Option<Indentation> {
    if ed.cur().mode.lang() == Some(Lang::Markdown) {
        let line = ed.cur().text.line_of(ed.point());
        if let Some(mut plan) = markdown_plan(ed, line..line + 1) {
            return plan.pop();
        }
    }
    lang_indentation_in_region(ed, &[])
}

/// Before a fenced parser is installed Markdown indents like text.
/// Once installed, only lines in an embedded language have rules.
fn markdown_plan(ed: &mut Editor, lines: std::ops::Range<usize>) -> Option<Vec<Indentation>> {
    ed.update_syntax();
    let b = ed.cur();
    let t = &b.text;
    let tree = b.syntax.as_ref()?.tree()?;
    let range = t.line_start(lines.start)..t.line_limit(t.line_start(lines.end - 1));
    let blocks = noel_syntax::markdown::indent_blocks(tree, t, range)?;
    let mut plan = vec![Indentation::Keep; lines.len()];
    for block in blocks {
        let mut opts = indent_options(ed, block.lang);
        opts.offset = ed.language_setting::<s::IndentOffset>(block.lang).max(1) as usize;
        let first = lines.start.max(t.line_of(block.range.start));
        let last = lines.end.min(t.line_of(block.range.end) + 1);
        let mut done = Vec::new();
        for line in first..last {
            if !block.range.contains(&t.line_start(line)) {
                continue;
            }
            let ind = noel_syntax::indent_line_in_region(
                block.lang,
                &block.tree,
                None,
                t,
                line,
                &opts,
                noel_syntax::Batch::Planned(&done),
            );
            if let Indentation::Column(c) = ind
                && current_indentation(t, t.line_start(line), opts.tab_width) != c
            {
                done.push((line, c));
            }
            plan[line - lines.start] = ind;
        }
    }
    Some(plan)
}

/// [`lang_indentation`] for a line `indent-region` has come to, after
/// reindenting the lines of `moved`, each given with the column it had
/// (`noel_syntax::indent_line_in_region`).
fn lang_indentation_in_region(ed: &mut Editor, moved: &[(usize, usize)]) -> Option<Indentation> {
    let lang = ed.cur().mode.lang()?;
    ed.update_syntax();
    let mut opts = indent_options(ed, lang);
    let pt = ed.point();
    let b = ed.cur();
    // Electric RET visits both sides of its newline.
    opts.typing_newline = ed.this_command == Some("newline")
        && ed.last_command == Some("self-insert-command")
        && pt + 1 >= b.text.len()
        && b.text.char_before(b.text.len()) == Some('\n');
    opts.python_before_closer = lang == Lang::Python
        && ed.this_command == Some("indent-for-tab-command")
        && matches!(
            b.text
                .char_at(skip_whitespace(&b.text, pt, b.text.line_limit(pt))),
            Some(')' | ']' | '}')
        );
    let st = b.syntax.as_ref()?;
    let line = b.text.line_of(pt);
    // A worker may still be parsing the deletion before this insertion.
    // Retyping a closing delimiter can change the nesting of a whole
    // expression, even when other tokens precede it on the same line.
    let local;
    let tree = if !st.is_current()
        && matches!(
            lang,
            Lang::Go | Lang::Rust | Lang::Tsx | Lang::TypeScript | Lang::JavaScript
        )
        && (matches!(b.text.char_before(pt), Some(')' | ']' | '}'))
            || matches!(
                b.text.byte_at(skip_whitespace(
                    &b.text,
                    b.text.line_beginning(pt),
                    b.text.line_limit(pt)
                )),
                Some(b')' | b']' | b'}')
            )) {
        let Some(tree) = st.closing_line_tree(&b.text, b.text.line_beginning(pt)) else {
            return Some(Indentation::Keep);
        };
        local = tree;
        &local
    } else {
        st.tree()?
    };
    Some(noel_syntax::indent_line_in_region(
        lang,
        tree,
        st.mhtml_trees(),
        &b.text,
        line,
        &opts,
        noel_syntax::Batch::Moved(moved),
    ))
}

/// Text mode's `indent-relative` for a whole line: indent to the previous
/// line's indentation (0 after a blank line).
fn indent_relative_line(ed: &mut Editor) -> CmdResult {
    let pt = ed.point();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let bol = t.line_beginning(pt);
    let column = if bol == t.point_min() {
        0
    } else {
        let prev = t.line_beginning(bol - 1);
        let prev_eol = t.line_limit(prev);
        if skip_whitespace(t, prev, prev_eol) == prev_eol {
            0
        } else {
            current_indentation(t, prev, tw)
        }
    };
    indent_line_to(ed, column)
}

/// Display width of a line's indentation (`current-indentation`).
pub fn current_indentation(t: &Text, bol: usize, tw: usize) -> usize {
    let end = skip_whitespace(t, bol, t.line_limit(bol));
    current_column(t, end, tw)
}

/// `indent-line-to`: changes the current line's indentation to reach
/// `column`, keeping the whitespace that doesn't have to change. Point
/// moves to the end of the indentation if it was inside it, else stays on
/// the same text.
pub fn indent_line_to(ed: &mut Editor, column: usize) -> CmdResult {
    let pt = ed.point();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let bol = t.line_beginning(pt);
    let ind_end = skip_whitespace(t, bol, t.line_limit(bol));
    let cur = current_column(t, ind_end, tw);
    let (from, ws) = if cur < column {
        // Spaces before a tab stop the new indentation reaches give way
        // to `indent-to`'s tabs.
        let mut from = ind_end;
        if column - cur / tw * tw >= tw {
            while from > bol && t.char_before(from) == Some(' ') {
                from -= 1;
            }
        }
        (from, indent_string(ed, current_column(t, from, tw), column))
    } else if cur > column {
        let (p, reached) = layout::move_to_column(t, bol, column, tw);
        if reached > column {
            // A tab spans the column: it becomes spaces up to it.
            let before = current_column(t, p - 1, tw);
            (p - 1, " ".repeat(column - before))
        } else {
            (p, String::new())
        }
    } else {
        (ind_end, String::new())
    };
    if from < ind_end && !ws.is_empty() && cur > column {
        // A tab giving way to spaces: `move-to-column` inserts them
        // before the tab and then deletes it, so a marker after the tab
        // ends up after the spaces.
        ed.replace(from..from, &ws)?;
        ed.replace(from + ws.len()..ind_end + ws.len(), "")?;
    } else if from < ind_end && !ws.is_empty() {
        // Spaces giving way to tabs: deleted, then `indent-to` inserts,
        // so a marker after the spaces ends up before the tabs.
        ed.replace(from..ind_end, "")?;
        ed.replace(from..from, &ws)?;
    } else if from < ind_end || !ws.is_empty() {
        // When dedenting, indent-line-to deletes backwards from the
        // first nonblank. Undo restores point there if the command
        // started at the beginning of the deleted indentation.
        if from < ind_end {
            ed.set_point(ind_end);
        }
        ed.replace(from..ind_end, &ws)?;
    }
    if pt <= ind_end {
        ed.set_point(from + ws.len());
    } else {
        ed.set_point(pt - (ind_end - from) + ws.len());
    }
    Ok(())
}

/// Whitespace from column `from` to column `to`, with tabs if
/// `indent-tabs-mode`.
pub fn indent_string(ed: &Editor, from: usize, to: usize) -> String {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    indent_string_with(from, to, ed.get::<s::IndentTabsMode>(), tw)
}

/// [`indent_string`] with the buffer's `indent-tabs-mode` and
/// `tab-width` given.
pub fn indent_string_with(from: usize, to: usize, tabs: bool, tw: usize) -> String {
    if to <= from {
        return String::new();
    }
    let tw = tw.max(1);
    let mut s = String::new();
    let mut col = from;
    if tabs {
        loop {
            let next = (col / tw + 1) * tw;
            if next > to {
                break;
            }
            s.push('\t');
            col = next;
        }
    }
    while col < to {
        s.push(' ');
        col += 1;
    }
    s
}

pub fn indent_to(ed: &mut Editor, column: usize, minimum: usize) -> CmdResult {
    let pt = ed.point();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let col = current_column(&ed.cur().text, pt, tw);
    let target = column.max(col + minimum);
    let s = indent_string(ed, col, target);
    ed.insert(&s)
}

pub fn next_tab_stop(ed: &Editor, column: usize) -> usize {
    let stops: Vec<usize> = ed
        .get::<s::TabStopList>()
        .iter()
        .filter_map(|s| s.parse().ok())
        .collect();
    if let Some(&s) = stops.iter().find(|&&s| s > column) {
        return s;
    }
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let (last, step) = match stops.len() {
        0 => (0, tw),
        1 => (stops[0], tw),
        n => (stops[n - 1], stops[n - 1] - stops[n - 2]),
    };
    last + step * (1 + (column.saturating_sub(last)) / step.max(1))
}

pub fn tab_to_tab_stop(ed: &mut Editor) -> CmdResult {
    let pt = ed.point();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let col = current_column(&ed.cur().text, pt, tw);
    let next = next_tab_stop(ed, col);
    // `(delete-horizontal-space t)`, then indent to the stop.
    let t = &ed.cur().text;
    let mut s = pt;
    while s > t.point_min() && matches!(t.char_before(s), Some(' ' | '\t')) {
        s -= 1;
    }
    if s < pt {
        ed.delete_region(s..pt)?;
    }
    indent_to(ed, next, 0)
}

pub fn tab_to_tab_stop_cmd(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    tab_to_tab_stop(ed)
}

/// `indent-relative`: indents to the next indentation point of the
/// previous nonblank line, or the next tab stop if there is none.
pub fn indent_relative(ed: &mut Editor, first_only: bool) -> CmdResult {
    let pt = ed.point();
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let start_col = current_column(t, pt, tw);
    // The previous nonblank line (`^[^\n]` searching backward).
    let mut indent = None;
    let mut b = t.line_beginning(pt);
    while b > t.point_min() {
        b = t.line_beginning(b - 1);
        if t.line_limit(b) > b {
            let end = t.line_limit(b);
            let (mut p, col) = layout::move_to_column(t, b, start_col, tw);
            if col > start_col {
                p = t.prev_char_pos(p);
            }
            if !matches!(t.char_at(p), Some(' ' | '\t')) && !first_only {
                while p < end && !matches!(t.char_at(p), Some(' ' | '\t')) {
                    p = t.next_char_pos(p);
                }
            }
            // Trailing whitespace supplies an alignment column too,
            // even on a line consisting entirely of spaces or tabs.
            let before_space = p;
            p = skip_whitespace(t, p, end);
            if p != end || p > before_space {
                indent = Some(current_column(t, p, tw));
            }
            break;
        }
    }
    match indent {
        Some(col) => {
            let opoint = ed.point();
            indent_to(ed, col, 0)?;
            if opoint > ed.point() {
                ed.set_point(opoint);
            }
            Ok(())
        }
        None => tab_to_tab_stop(ed),
    }
}

pub fn indent_relative_cmd(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    indent_relative(ed, !arg.is_none())
}

/// `indent-for-tab-command` in text mode (`tab-always-indent` t, and
/// `indent-line-function` `indent-relative`).
pub fn indent_for_tab_command(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    if let Some(r) = ed.cur().region()
        && !r.is_empty()
    {
        return indent_region_lines(ed, r);
    }
    // makefile-mode inserts a literal tab even outside a recipe.
    if ed.cur().mode.lang() == Some(Lang::Make) {
        return insert_tab(ed, arg);
    }
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let bol = ed.cur().text.line_beginning(ed.point());
    let old = current_indentation(&ed.cur().text, bol, tw);
    let t = &ed.cur().text;
    let shell_literal = ed.cur().mode.lang() == Some(Lang::Bash)
        && !t.starts_with_at(skip_whitespace(t, bol, t.line_limit(bol)), "}")
        && ed.structure().shell_string_continuation(bol);
    let column = match lang_indentation(ed) {
        Some(Indentation::Warning(c, message)) => {
            ed.message(message);
            Some(c)
        }
        Some(Indentation::Column(c)) => Some(c),
        // A malformed case header can leave the next command in a
        // string node. Its indentation or scan error takes priority
        // over the usual fallback inside shell strings.
        _ if shell_literal => return indent_relative(ed, false),
        Some(Indentation::Cycle(cols)) if !cols.is_empty() => {
            Some(if ed.last_command == ed.this_command {
                next_candidate(&cols, old)
            } else {
                cols[0]
            })
        }
        // In a shell string RET keeps the contents verbatim, while
        // explicitly asking for indentation invokes indent-relative.
        Some(Indentation::Keep)
            if ed.cur().mode.lang() == Some(Lang::Bash)
                && ed
                    .structure()
                    .literal_at(bol)
                    .is_some_and(|(_, r)| matches!(ed.char_at(r.start), Some('"' | '\''))) =>
        {
            indent_relative(ed, false)?;
            None
        }
        Some(Indentation::Cycle(_) | Indentation::Keep) => None,
        Some(Indentation::Error(message)) => return Err(CmdError::user(message)),
        Some(Indentation::Tab) => return insert_tab(ed, arg),
        Some(Indentation::Relative) | None => {
            indent_relative(ed, false)?;
            None
        }
    };
    if let Some(column) = column {
        // A single-line HCL TAB moves past the indentation before
        // replacing it. A region TAB keeps the original undo position.
        if matches!(ed.cur().mode.lang(), Some(Lang::Hcl | Lang::Terraform)) {
            let t = &ed.cur().text;
            let end = skip_whitespace(t, bol, t.line_limit(bol));
            if ed.point() < end {
                ed.cur_mut().text.set_point_before_command(Some(end));
                ed.set_point(end);
            }
        }
        lang_indent_line_to(ed, column)?;
        python_closes_message(ed);
    }
    // A prefix shifts the rest of the expression by the same
    // amount. Scan it even when the indentation hasn't changed,
    // since the command still reports an unbalanced expression.
    if !arg.is_none() {
        let t = &ed.cur().text;
        let start = skip_whitespace(t, bol, t.line_limit(bol));
        let delta = current_column(t, start, tw) as i64 - old as i64;
        let next = (t.line_limit(bol) + 1).min(t.point_max());
        let end = ed
            .structure()
            .forward_sexp(start, 1)
            .map_err(|e| CmdError::user(e.message))?;
        if delta != 0 && next < end {
            indent_rigidly_by(ed, next, end, delta)?;
        }
    }
    Ok(())
}

/// The column repeated `TAB` moves a cycling line to: the candidate after
/// its column, wrapping around, or the first one below it.
fn next_candidate(cols: &[usize], column: usize) -> usize {
    match cols.iter().position(|&c| c == column) {
        Some(i) => cols[(i + 1) % cols.len()],
        None => cols
            .iter()
            .copied()
            .find(|&c| c < column)
            .unwrap_or(cols[0]),
    }
}

/// `insert-tab`: a tab, or with `indent-tabs-mode` off, spaces to the
/// next tab stop; with a prefix argument, that many.
fn insert_tab(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let n = arg.count().max(0) as usize;
    if ed.get::<s::IndentTabsMode>() {
        return ed.insert(&"\t".repeat(n));
    }
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let col = current_column(&ed.cur().text, ed.point(), tw);
    indent_to(ed, tw * (n + col / tw), 0)
}

pub fn indent_region(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let Some(r) = ed.cur().region_any() else {
        return Err(CmdError::user(
            "The mark is not set now, so there is no region",
        ));
    };
    if !arg.is_none() {
        ed.barf_if_read_only()?;
        return indent_region_to(ed, r, arg.count().max(0) as usize);
    }
    indent_region_lines(ed, r)
}

/// Whether the mode's `indent-region-function` is treesit's: the
/// tree-sitter modes with indentation rules, but for bash-ts-mode, which
/// indents as sh-mode does, and python-ts-mode, which has python-mode's.
fn treesit_indent_region(mode: crate::buffer::Mode) -> bool {
    use noel_syntax::{IndentStrategy, Lang};
    mode.treesit()
        && mode.lang().is_some_and(|l| {
            !matches!(l, Lang::Bash | Lang::Python) && l.info().indent != IndentStrategy::None
        })
}

/// What `indent-region` reports when done: CC Mode's progress message,
/// `indent-region-line-by-line`'s, or none for python-mode's
/// `indent-region-function` and treesit's. Bash, Markdown and YAML
/// retain line-by-line indentation.
fn indent_region_message(ed: &mut Editor) {
    if ed.current == ed.minibuffer {
        return;
    }
    let mode = ed.cur().mode;
    if mode.treesit() && !matches!(mode.lang(), Some(Lang::Bash | Lang::Markdown | Lang::Yaml)) {
        return;
    }
    match ed.cur().mode.lang() {
        Some(Lang::Python) => {}
        Some(Lang::C | Lang::Proto) => ed.message("Indenting region... done"),
        _ => ed.message("Indenting region...done"),
    }
}

/// `indent-region` with a column: each line that starts in the region is
/// indented to it, and blank lines are emptied.
fn indent_region_to(ed: &mut Editor, r: std::ops::Range<usize>, column: usize) -> CmdResult {
    let p = ed.point();
    let pt = ed
        .cur_mut()
        .text
        .add_marker(p, noel_text::Insertion::StayBefore);
    let end = ed
        .cur_mut()
        .text
        .add_marker(r.end, noel_text::Insertion::StayBefore);
    let t = &ed.cur().text;
    let mut bol = if t.line_beginning(r.start) == r.start {
        r.start
    } else {
        (t.line_limit(r.start) + 1).min(t.point_max())
    };
    while bol < ed.cur().text.marker_pos(end) {
        let t = &ed.cur().text;
        let eol = t.line_limit(bol);
        let ind_end = skip_whitespace(t, bol, eol);
        let ws = if ind_end == eol {
            String::new()
        } else {
            indent_string(ed, 0, column)
        };
        ed.replace(bol..ind_end, &ws)?;
        let t = &ed.cur().text;
        let eol = t.line_limit(bol);
        if eol >= t.point_max() {
            break;
        }
        bol = eol + 1;
    }
    let p = ed.cur().text.marker_pos(pt);
    ed.cur_mut().text.remove_marker(pt);
    ed.cur_mut().text.remove_marker(end);
    ed.set_point(p);
    ed.deactivate_mark = true;
    Ok(())
}

/// `indent-region-line-by-line`: indents each line from the one holding
/// the region's start up to its end, except empty ones, as
/// `indent-according-to-mode` would. A cycling line whose column is a
/// candidate keeps it, where python-mode's and yaml-mode's would move a
/// line into the block above, and a Makefile recipe line is left alone.
/// In Python, the lines python-mode's `indent-region` skips are too, and
/// in the tree-sitter modes whose `indent-region` is treesit's, the lines
/// of only blanks.
pub(crate) fn indent_region_lines(ed: &mut Editor, r: std::ops::Range<usize>) -> CmdResult {
    if let Some(state) = &mut ed.cur_mut().syntax {
        state.widen_page();
    }
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let markdown = if ed.cur().mode.lang() == Some(Lang::Markdown) {
        markdown_plan(
            ed,
            ed.cur().text.line_of(r.start)..ed.cur().text.line_of(r.end) + 1,
        )
    } else {
        None
    };
    let p = ed.point();
    let pt = ed
        .cur_mut()
        .text
        .add_marker(p, noel_text::Insertion::StayBefore);
    let end = ed
        .cur_mut()
        .text
        .add_marker(r.end, noel_text::Insertion::StayBefore);
    let mut line = ed.cur().text.line_of(r.start);
    let first = line;
    let mut result = Ok(());
    // These modes skip an empty region even when point is past BOL.
    let empty = r.is_empty()
        && matches!(
            ed.cur().mode.lang(),
            Some(
                Lang::Bash
                    | Lang::C
                    | Lang::Cpp
                    | Lang::CSharp
                    | Lang::Java
                    | Lang::Css
                    | Lang::Diff
                    | Lang::Lua
                    | Lang::Make
                    | Lang::Elixir
                    | Lang::Php
                    | Lang::Python
                    | Lang::Ruby
                    | Lang::JavaScript
                    | Lang::Tsx
                    | Lang::Yaml
                    | Lang::Markdown
                    | Lang::Html
                    | Lang::Mhtml
                    | Lang::Starlark
                    | Lang::Hcl
                    | Lang::Terraform
                    | Lang::Sql
            )
        );
    let treesit_region = markdown.is_some() || treesit_indent_region(ed.cur().mode);
    // The lines treesit's indent-region has reindented in its batch,
    // each with the column it had.
    let mut moved: Vec<(usize, usize)> = Vec::new();
    // In C and Java a missing anchor aborts the batch before treesit
    // changes any of its lines. Plan HTML batches too, to avoid parsing
    // the whole `<script>` element again after each line changes.
    let abort_on_error =
        treesit_region && matches!(ed.cur().mode.lang(), Some(Lang::C | Lang::Java));
    let planned = abort_on_error || ed.cur().mode.lang().is_some_and(Lang::is_page);
    let mut plan: Vec<Option<Indentation>> = Vec::new();
    // Whether indent-region passes over a line: an empty one, and one
    // the mode's own leaves alone.
    let passes_over = |ed: &Editor, line: usize| {
        let t = &ed.cur().text;
        let bol = t.clip(t.line_start(line));
        // Python starts at the first line whose beginning is in the region.
        if ed.cur().mode.lang() == Some(Lang::Python) {
            if line == first && r.start > bol {
                return true;
            }
            // An unterminated string can hide the closing delimiter.
            // Region indentation leaves the literal's margin alone.
            let start = skip_whitespace(t, bol, t.line_limit(bol));
            if bol > t.point_min()
                && matches!(t.char_at(start), Some(')' | ']' | '}'))
                && ed
                    .cur()
                    .structure()
                    .open_damaged_string(t.line_beginning(bol - 1)..bol)
                    .is_some()
            {
                return true;
            }
        }
        let skip = ed
            .cur()
            .mode
            .lang()
            .is_some_and(|l| noel_syntax::region_skips(l, t, line));
        // treesit's indent-region leaves a line of only blanks alone,
        // which it looks for from where it is: on the region's first
        // line, from the region's start, so a region that starts at
        // the end of a line leaves that line alone.
        let blank = treesit_region && {
            let mut p = if line == first { r.start } else { bol };
            while matches!(t.byte_at(p), Some(b' ' | b'\t')) {
                p += 1;
            }
            p == t.line_limit(bol)
        };
        // The prompt before the input is already flush left.
        (ed.current == ed.minibuffer && bol == 0) || t.line_limit(bol) == bol || skip || blank
    };
    loop {
        let t = &ed.cur().text;
        if empty || line >= t.line_count() {
            break;
        }
        let bol = t.clip(t.line_start(line));
        if bol >= t.marker_pos(end) {
            break;
        }
        let in_batch = (line - first) % noel_syntax::indent::REGION_BATCH;
        if in_batch == 0 {
            moved.clear();
            if planned {
                let stop = t.marker_pos(end);
                let batch = (line..t.line_count())
                    .take(noel_syntax::indent::REGION_BATCH)
                    .take_while(|&l| t.line_start(l) < stop)
                    .count();
                plan = plan_batch(ed, line..line + batch, &passes_over);
                if abort_on_error
                    && let Some(Indentation::Error(message)) = plan
                        .iter()
                        .flatten()
                        .find(|i| matches!(i, Indentation::Error(_)))
                {
                    result = Err(CmdError::user(message.clone()));
                    break;
                }
            }
        }
        if !passes_over(ed, line) {
            ed.set_point(bol);
            let before = current_indentation(&ed.cur().text, bol, tw);
            let ind = match plan.get_mut(in_batch).and_then(Option::take) {
                Some(ind) => Some(ind),
                None if let Some(ind) = markdown.as_ref().and_then(|p| p.get(line - first)) => {
                    Some(ind.clone())
                }
                None => lang_indentation_in_region(ed, &moved),
            };
            let r = match ind {
                Some(Indentation::Cycle(cols))
                    if cols.contains(&before) && !python_nonstatement(ed, bol) =>
                {
                    Ok(())
                }
                ind => indent_line_as(ed, ind),
            };
            if let Err(e) = r {
                result = Err(e);
                break;
            }
            if treesit_region && current_indentation(&ed.cur().text, bol, tw) != before {
                moved.push((line, before));
            }
        }
        line += 1;
    }
    let p = ed.cur().text.marker_pos(pt);
    ed.cur_mut().text.remove_marker(pt);
    ed.cur_mut().text.remove_marker(end);
    if ed.current != ed.minibuffer || p != ed.point() {
        ed.set_point(p);
    }
    // An error ends the command where it is, the mark still active.
    if result.is_ok() {
        ed.deactivate_mark = true;
        if markdown.is_none() {
            indent_region_message(ed);
        }
    }
    result
}

/// Keep Python statements at an existing candidate column to avoid
/// changing the program. A comment, a partial statement in a parse
/// error, or a continuation cannot move a valid statement into a block.
fn python_nonstatement(ed: &Editor, bol: usize) -> bool {
    if ed.cur().mode.lang() != Some(Lang::Python) {
        return false;
    }
    let Some(tree) = ed.cur().syntax.as_ref().and_then(|s| s.tree()) else {
        return false;
    };
    let t = &ed.cur().text;
    let start = skip_whitespace(t, bol, t.line_limit(bol));
    if t.byte_at(start) == Some(b'#') {
        return true;
    }
    let mut node = tree.root_node().descendant_for_byte_range(start, start);
    while let Some(n) = node {
        if n.is_error()
            || (n.kind() == "expression_statement" && n.has_error())
            || (matches!(
                n.kind(),
                "parameters"
                    | "argument_list"
                    | "list"
                    | "dictionary"
                    | "tuple"
                    | "parenthesized_expression"
            ) && n.start_byte() < bol)
        {
            return true;
        }
        node = n.parent();
    }
    false
}

/// The indentation of each of `lines`, a batch of `indent-region`'s,
/// worked out from the text as it is, each line with those before it
/// where they are going to be. `None` for a line that `passes_over` says
/// is left alone, and nothing at all for a buffer without a syntax tree.
fn plan_batch(
    ed: &mut Editor,
    lines: std::ops::Range<usize>,
    passes_over: &dyn Fn(&Editor, usize) -> bool,
) -> Vec<Option<Indentation>> {
    let Some(lang) = ed.cur().mode.lang() else {
        return Vec::new();
    };
    ed.update_syntax();
    let opts = indent_options(ed, lang);
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let b = ed.cur();
    let Some((st, tree)) = b.syntax.as_ref().and_then(|st| Some((st, st.tree()?))) else {
        return Vec::new();
    };
    let mut done: Vec<(usize, usize)> = Vec::new();
    let mut plan = Vec::new();
    for line in lines {
        if passes_over(ed, line) {
            plan.push(None);
            continue;
        }
        let ind = noel_syntax::indent_line_in_region(
            lang,
            tree,
            st.mhtml_trees(),
            &b.text,
            line,
            &opts,
            noel_syntax::Batch::Planned(&done),
        );
        if let Indentation::Column(c) = ind
            && c != current_indentation(&b.text, b.text.clip(b.text.line_start(line)), tw)
        {
            done.push((line, c));
        }
        plan.push(Some(ind));
    }
    plan
}

fn region_lines(ed: &Editor) -> Result<(usize, usize), CmdError> {
    let r = ed.region_or_error()?;
    Ok((r.start, r.end))
}

/// Shifts the indentation of every line starting in `start..end` by
/// `delta` columns (`indent-rigidly`).
pub fn indent_rigidly_by(ed: &mut Editor, start: usize, end: usize, delta: i64) -> CmdResult {
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    let first = t.line_of(start) + usize::from(t.line_beginning(start) < start);
    // Indentation never changes line breaks. Work in line numbers
    // so an early error needs no marker cleanup.
    let last = t.line_of(end) + usize::from(t.line_beginning(end) < end);
    for line in first..last {
        let t = &ed.cur().text;
        let bol = t.clip(t.line_start(line));
        let eol = t.line_limit(bol);
        let ind_end = skip_whitespace(t, bol, eol);
        let indent = current_column(t, ind_end, tw) as i64;
        let new = if ind_end == eol {
            String::new()
        } else {
            indent_string(ed, 0, (indent + delta).max(0) as usize)
        };
        // Install the new prefix before removing the old one. Undo then
        // finishes at the line start, and redo at the new indentation.
        if !new.is_empty() {
            ed.insert_at(bol, &new)?;
        }
        if ind_end > bol {
            if new.is_empty() && ed.point() == bol {
                ed.set_point(ind_end);
            }
            ed.delete_region(bol + new.len()..ind_end + new.len())?;
        }
    }
    Ok(())
}

fn rigid_prompt(ed: &mut Editor) {
    ed.transient_map = ed.keymaps.by_name("indent-rigidly-map");
    ed.message("Type TAB, <left>, <right>, S-<left>, S-<right> to indent region interactively");
}

pub fn indent_rigidly(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let (start, end) = region_lines(ed)?;
    if arg.is_none() {
        // The interactive mode: arrows adjust the indentation.
        rigid_prompt(ed);
        return Ok(());
    }
    indent_rigidly_by(ed, start, end, arg.count())?;
    Ok(())
}

fn rigid_step(ed: &mut Editor, f: impl Fn(&Editor, i64) -> i64) -> CmdResult {
    let (start, end) = region_lines(ed)?;
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let t = &ed.cur().text;
    // The current indentation is the smallest of the lines'.
    let mut cur: Option<usize> = None;
    let first = t.line_of(start);
    let last = t.line_of(end);
    for l in first..=last {
        let bol = t.clip(t.line_start(l));
        if bol >= end && l > first {
            break;
        }
        if !line_blank(t, bol) {
            let ind = current_indentation(t, bol, tw);
            cur = Some(cur.map_or(ind, |c| c.min(ind)));
        }
    }
    let cur = cur.unwrap_or(0) as i64;
    let target = f(ed, cur);
    indent_rigidly_by(ed, start, end, target - cur)?;
    // Only C-x TAB enters the temporary arrow-key map. Calling a shift
    // directly with M-x must leave subsequent arrows as motion commands.
    if ed.used_transient_map == ed.keymaps.by_name("indent-rigidly-map") {
        rigid_prompt(ed);
    }
    Ok(())
}

pub fn indent_rigidly_left(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    rigid_step(ed, |_, c| c - 1)
}

pub fn indent_rigidly_right(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    rigid_step(ed, |_, c| c + 1)
}

// At an empty region starting at a line boundary there is no
// indentation to use as the basis for a tab stop.
fn rigid_tab_step(ed: &mut Editor, f: impl Fn(&Editor, i64) -> i64) -> CmdResult {
    let (start, end) = region_lines(ed)?;
    if start == end && start == ed.cur().text.line_beginning(start) {
        return Err(CmdError::user(
            "Wrong type argument: number-or-marker-p, nil",
        ));
    }
    rigid_step(ed, f)
}

pub fn indent_rigidly_left_to_tab_stop(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    rigid_tab_step(ed, |ed, c| {
        let tw = ed.get::<s::TabWidth>().max(1);
        (c - 1).div_euclid(tw) * tw
    })
}

pub fn indent_rigidly_right_to_tab_stop(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    rigid_tab_step(ed, |ed, c| next_tab_stop(ed, c.max(0) as usize) as i64)
}
