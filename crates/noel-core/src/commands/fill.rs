//! Filling (`M-q`): text paragraphs, and in code, a paragraph of the
//! comment or string at point, keeping its prefix (design §15.6).

use std::ops::Range;

use noel_syntax::{Context, Lang};
use noel_text::Text;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::edit::indent_region_lines;
use crate::commands::motion::{Paragraphs, forward_paragraph_in, skip_whitespace};
use crate::editor::Editor;
use crate::settings::s;

const CH: CmdFlags = CmdFlags::CHANGES;

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "fill-paragraph",
            fill_paragraph,
            CH | CmdFlags::HANDLES_PROMPT,
            "&optional JUSTIFY REGION",
            "Fill the paragraph at or after point to `fill-column'.\nWords are rejoined into lines no longer than `fill-column', keeping\nthe first line's indentation.  In code, the paragraph of the comment\nor string point is in is filled, keeping its prefix."
        ),
        cmd!(
            "prog-fill-reindent-defun",
            prog_fill_reindent_defun,
            CH,
            "&optional ARGUMENT",
            "Refill or reindent the paragraph or defun that contains point.\nIn a string or comment, fill its paragraph that contains or follows\npoint.  Otherwise, reindent the function definition that contains or\nfollows point."
        ),
        cmd!(
            "c-fill-paragraph",
            c_fill_paragraph,
            CH,
            "&optional ARG",
            "Fill the paragraph of the comment or string on the current line,\nkeeping its prefix and delimiters.  Elsewhere, do nothing."
        ),
    ]
}

/// A word of a paragraph, and whether it ends a sentence: it ends with
/// `.`, `?` or `!` (and maybe closing quotes or brackets), followed by two
/// spaces or the end of a line, as `sentence-end` has it when
/// `sentence-end-double-space` is on.
struct Word<'s> {
    text: &'s str,
    /// Input line and byte offset, to replace only changed separators.
    source: (usize, usize),
    sentence_end: bool,
    join_next: bool,
    /// SGML filling keeps a tag and its first attribute with the
    /// preceding word.
    tag: bool,
}

/// Strip trailing HTML tags (`<[^>]*>`) from a word when checking whether it
/// ends a sentence (`html-mode`'s `sentence-end-base`).
fn strip_trailing_html_tags(mut s: &str) -> &str {
    while let Some(prefix) = s.strip_suffix('>') {
        let Some(open) = prefix.rfind('<') else {
            break;
        };
        // A tag stops at its first '>'. A stray '>' after the
        // tag belongs to the word and can interrupt a sentence end.
        if prefix[open..].contains('>') {
            break;
        }
        s = &prefix[..open];
    }
    s
}

/// Closing punctuation can hang over the right margin.
fn cjk_close(c: char) -> bool {
    "、。！？：；」』）］】〉》".contains(c)
}

/// The words of `lines`, the text of a paragraph's lines without their
/// prefixes.
fn words<'s>(lines: &[&'s str], lang: Option<Lang>) -> Vec<Word<'s>> {
    let html_tags = lang.is_some_and(Lang::is_markup);
    let ends_sentence = |s: &str| {
        s.trim_end_matches(|c| super::motion::sentence_closer(c, html_tags))
            .ends_with(|c| super::motion::sentence_punctuation(c, html_tags))
    };
    let mut out = Vec::new();
    // A newline adjacent to Chinese or Japanese text joins
    // without a space. Preserve explicit spaces between words.
    use super::motion::joins_without_space;
    let mut sentence_tag = false;
    for (i, line) in lines.iter().enumerate() {
        let mut rest = line.trim_start_matches([' ', '\t']);
        while !rest.is_empty() {
            let mut end = rest.find([' ', '\t']).unwrap_or(rest.len());
            // A tag attached to sentence punctuation is part of the
            // sentence ending. Leave its own spacing intact, including
            // the padding in an empty comment after a closing tag.
            if lang == Some(Lang::Mhtml)
                && let Some((before, tag)) = rest[..end].rsplit_once('<')
                && !tag.contains('>')
                && ends_sentence(strip_trailing_html_tags(before))
                && let Some(close) = rest[end..].find(['<', '>'])
                && rest.as_bytes()[end + close] == b'>'
                && (end + close + 1 == rest.len()
                    || rest[end + close + 1..].starts_with([' ', '\t']))
            {
                end += close + 1;
            }
            let (text, after) = rest.split_at(end);
            // Filling turns each tab into one space. Joining lines
            // supplies a second space after a lone trailing blank.
            let spaced = after.is_empty()
                || matches!(after.as_bytes().get(1), Some(b' ' | b'\t'))
                || (after.len() == 1 && i + 1 < lines.len());
            let base = if html_tags {
                strip_trailing_html_tags(text)
            } else {
                text
            };
            // The tag after a sentence can itself contain blanks or
            // a line break. Its last word carries the sentence end.
            let mut ended = ends_sentence(base);
            if html_tags {
                if sentence_tag && text.contains('>') {
                    ended |= text.ends_with('>');
                    sentence_tag = false;
                }
                if let Some((before, tag)) = base.rsplit_once('<')
                    && !tag.contains('>')
                {
                    sentence_tag = ends_sentence(before);
                }
            }
            // Han and kana allow line breaks inside what would
            // otherwise be a single word. Keep graphemes and closing
            // punctuation intact, and don't add spaces at these breaks.
            let offset = line.len() - rest.len();
            let mut start = 0;
            if text.contains(joins_without_space) {
                let mut previous = None;
                for (at, cluster) in text.grapheme_indices(true) {
                    let ch = cluster.chars().next().unwrap();
                    if let Some(prev) = previous
                        && (joins_without_space(prev)
                            || joins_without_space(ch)
                            || cjk_close(prev)
                            || cjk_close(ch))
                        && !"),.!?".contains(ch)
                        && !"「『（［【〈《([".contains(prev)
                    {
                        out.push(Word {
                            text: &text[start..at],
                            source: (i, offset + start),
                            sentence_end: false,
                            tag: false,
                            join_next: true,
                        });
                        start = at;
                    }
                    previous = Some(ch);
                }
            }
            out.push(Word {
                text: &text[start..],
                source: (i, offset + start),
                sentence_end: ended && spaced,
                tag: html_tags && text.starts_with('<') && text.contains('>'),
                join_next: after.is_empty()
                    && (text.ends_with(joins_without_space)
                        || lines
                            .get(i + 1)
                            .is_some_and(|s| s.trim_start().starts_with(joins_without_space))),
            });
            rest = after.trim_start_matches([' ', '\t']);
        }
    }
    out
}

/// The display width of `s` starting at column `col`, with tabs.
fn width(s: &str, col: usize, tw: usize) -> usize {
    let mut c = col;
    for ch in s.chars() {
        c = if ch == '\t' {
            (c / tw + 1) * tw
        } else {
            c + UnicodeWidthStr::width(ch.encode_utf8(&mut [0; 4]) as &str)
        };
    }
    c - col
}

/// Rejoins `words` into lines no wider than `fill` columns, the first
/// starting with `first` and the others with `rest`, also returning each
/// word's byte span in the result. No line ends after a period that one
/// space follows, which wouldn't end a sentence where it would look like
/// it (`fill-nobreak-p`): the line is broken before the last word that
/// may start one, or goes on past `fill` if it has none.
fn fill_words_spans(
    words: &[Word],
    (first, initial): (&str, usize),
    rest: &str,
    fill: usize,
    double_space: bool,
    tw: usize,
    justify: bool,
) -> (String, Vec<Range<usize>>) {
    let sep = |before: &Word| {
        if before.join_next {
            ""
        } else if before.sentence_end && double_space {
            "  "
        } else {
            " "
        }
    };
    let may_end_line = |w: &Word| !(double_space && w.text.ends_with('.') && !w.sentence_end);
    let mut out = first.to_string();
    let mut spans: Vec<Range<usize>> = Vec::with_capacity(words.len());
    let mut col = initial + width(first, initial, tw);
    // The first word of the line being filled.
    let mut line = 0;
    let mut i = 0;
    while i < words.len() {
        let w = &words[i];
        let ww = width(w.text, 0, tw);
        if i > line {
            let sep = sep(&words[i - 1]);
            // The last wide character can straddle the fill column
            // at the end of the paragraph.
            let fits_last = i + 1 == words.len()
                && col + sep.len() < fill
                && w.text.starts_with(super::motion::joins_without_space)
                && ww == 2;
            let start = (line + 1..=i)
                .rev()
                .find(|&j| !words[j].tag && may_end_line(&words[j - 1]))
                .filter(|_| {
                    col + sep.len() + ww > fill && !w.text.starts_with(cjk_close) && !fits_last
                });
            if let Some(j) = start {
                // The words from `j` on go to the next line.
                out.truncate(spans[j - 1].end);
                spans.truncate(j);
                if justify && j > line + 1 {
                    // Spread the shortfall over the gaps, rounding the
                    // cumulative share at each one. Leave the last
                    // line of the paragraph ragged.
                    let begin = out.rfind('\n').map_or(0, |p| p + 1);
                    let offset = if begin == 0 { initial } else { 0 };
                    let extra = fill.saturating_sub(offset + width(&out[begin..], offset, tw));
                    // Only existing spaces can be stretched. A possible
                    // break between Han or kana is not a word space.
                    let gaps = words[line..j - 1].iter().filter(|w| !w.join_next).count();
                    let mut prev = 0;
                    let mut k = 0;
                    for (before, span) in words[line..j - 1].iter().zip(&mut spans[line + 1..j]) {
                        k += usize::from(!before.join_next);
                        let share = (k * extra + gaps / 2).checked_div(gaps).unwrap_or(0);
                        if share > prev {
                            out.insert_str(span.start + prev, &" ".repeat(share - prev));
                        }
                        span.start += share;
                        span.end += share;
                        prev = share;
                    }
                }
                out.push('\n');
                out.push_str(rest);
                col = width(rest, 0, tw);
                line = j;
                i = j;
                continue;
            }
            out.push_str(sep);
            col += sep.len();
        }
        let w_start = out.len();
        out.push_str(w.text);
        spans.push(w_start..out.len());
        col += ww;
        i += 1;
    }
    (out, spans)
}

fn fill_words(
    words: &[Word],
    first: &str,
    rest: &str,
    fill: usize,
    double_space: bool,
    tw: usize,
) -> String {
    fill_words_spans(words, (first, 0), rest, fill, double_space, tw, false).0
}

/// The fill prefix a line starts with, as `adaptive-fill-regexp` matches
/// it: blanks, and list and quotation marks.
pub(super) fn adaptive_prefix(line: &str) -> &str {
    let end = line
        .find(|c: char| !"-–!|#%;>*·•‣⁃◦ \t".contains(c))
        .unwrap_or(line.len());
    &line[..end]
}

/// A C or C++ region keeps the padding after a comment leader. Punctuation
/// in the code before a trailing comment is part of the text.
fn cpp_prefix(line: &str) -> &str {
    let indent = leading_blanks(line);
    let body = &line[indent.len()..];
    let rest = if body.starts_with("//") {
        body.trim_start_matches('/').trim_start_matches('!')
    } else if let Some(tail) = body.strip_prefix(['*', '|']) {
        tail
    } else {
        return indent;
    };
    if rest.starts_with([' ', '\t']) {
        &line[..line.len() - rest.trim_start_matches([' ', '\t']).len()]
    } else {
        indent
    }
}

/// A selected paragraph may have a comment leader on each line.
/// Keep it once and use the second line's leader when wrapping.
fn slash_prefix(line: &str) -> &str {
    let body = line.trim_start_matches([' ', '\t']);
    if body.starts_with("//") || body.starts_with("/*") {
        let text = body
            .trim_start_matches('/')
            .trim_start_matches(['!', '*'])
            .trim_start_matches([' ', '\t']);
        &line[..line.len() - text.len()]
    } else {
        adaptive_prefix(line)
    }
}

/// A run of spaces after closing delimiters depends on the punctuation
/// before them. Leading closers alone are followed by no gap. A
/// sentence-ending period before a closer still gets a double space.
fn cpp_closing_spaces(words: &mut [Word], prefix: &str, line: &str) {
    let mut before = prefix.trim_end_matches(' ').chars().next_back();
    for word in words {
        let (row, at) = word.source;
        if row != 0 {
            break;
        }
        let text = word.text.trim_end_matches([')', ']', '}', '"', '\'']);
        if let Some(c) = text.chars().next_back() {
            before = Some(c);
        } else if matches!(
            line.as_bytes().get(at + word.text.len() + 1),
            Some(b' ' | b'\t')
        ) {
            word.join_next = before.is_none();
            word.sentence_end =
                before.is_some_and(|c| super::motion::sentence_punctuation(c, false));
        }
    }
}

/// The prefix for a paragraph's lines after the first, from the prefixes
/// of its first two lines (`fill-context-prefix`): the second line's, if
/// its marks are on the first line too, else what both start with; for
/// one line, blanks as wide as the first line's prefix.
pub(super) fn context_prefix(p1: &str, p2: Option<&str>, tw: usize) -> String {
    let Some(p2) = p2 else {
        return if p1.chars().all(|c| c == ' ' || c == '\t') {
            p1.to_string()
        } else {
            " ".repeat(width(p1, 0, tw))
        };
    };
    let mut rest = p1;
    let compatible = p2
        .split([' ', '\t'])
        .filter(|m| !m.is_empty())
        .all(|m| rest.find(m).map(|i| rest = &rest[i + m.len()..]).is_some());
    if compatible {
        return p2.to_string();
    }
    let common = p1
        .char_indices()
        .zip(p2.chars())
        .find(|((_, a), b)| a != b)
        .map_or(p1.len().min(p2.len()), |((i, _), _)| i);
    p1[..common].to_string()
}

/// Refills `text` (one paragraph, without its final newline) to `width`
/// columns, as `fill-paragraph` does in text.
pub fn fill_text(text: &str, width: usize, double_space: bool) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let first = adaptive_prefix(lines[0]);
    let rest = context_prefix(first, lines.get(1).map(|l| adaptive_prefix(l)), 8);
    let parts: Vec<&str> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| match i {
            0 => &l[first.len()..],
            _ => l.strip_prefix(rest.as_str()).unwrap_or(l),
        })
        .collect();
    fill_words(&words(&parts, None), first, &rest, width, double_space, 8)
}

/// One paragraph to refill: lines `first..=last`, each with the text
/// after its prefix.
pub(super) struct Paragraph {
    /// From the start of the first line to the end of the last.
    pub(super) range: Range<usize>,
    /// Where each line's text starts and ends.
    pub(super) texts: Vec<Range<usize>>,
    pub(super) first_prefix: String,
    pub(super) rest_prefix: String,
    /// What stays after the last word: a block comment's or string's
    /// closing delimiter on the same line.
    pub(super) suffix: String,
    /// For a Python docstring on more than one line: its extent, quotes
    /// and indentation, for the closing quotes PEP 257 puts on a line of
    /// their own after a blank one (python-mode's `pep-257` style).
    pub(super) docstring: Option<(Range<usize>, usize, String)>,
}

/// Refills `p`, keeping point on the same character of its words.
pub(super) fn refill(ed: &mut Editor, p: Paragraph) -> CmdResult {
    refill_from(ed, p, 0, 0)
}

fn fills_padding(lang: Lang) -> bool {
    matches!(
        lang,
        Lang::C | Lang::Cpp | Lang::CSharp | Lang::Java | Lang::JavaScript | Lang::TypeScript
    )
}

fn refill_from(ed: &mut Editor, p: Paragraph, initial: usize, reserve: usize) -> CmdResult {
    // These modes remove the padding before */ and restore the
    // same number of spaces. Redo ends where that padding starts.
    let suffix = p.suffix.trim_start_matches([' ', '\t']);
    let lang = if ed.cur().mode.lang() == Some(Lang::Mhtml) && ed.cur().script_comment_breaks {
        ed.cur().lang_at(ed.point())
    } else {
        ed.cur().mode.lang()
    };
    let fills_padding = lang.is_some_and(fills_padding);
    let block_close =
        (fills_padding && suffix.starts_with("*/")).then(|| p.range.end - suffix.len());
    let padded = block_close.is_some() && suffix.len() < p.suffix.len();
    let text_mode = ed.cur().mode == crate::buffer::Mode::Text;
    let html = ed.cur().mode.lang() == Some(Lang::Html);
    // HTML, JSON and Markdown fill ordinary paragraphs as prose. Keep
    // successive fills in one undo group, but remove continuation
    // indentation before joining breaks, as in text-mode.
    let prose = text_mode
        || (matches!(
            ed.cur().mode.lang(),
            Some(Lang::Html | Lang::Json | Lang::Markdown)
        ) && p.rest_prefix.trim().is_empty());
    let fill = (ed.get::<s::FillColumn>().max(1) as usize)
        .saturating_sub(reserve)
        .max(1);
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let double = ed.get::<s::SentenceEndDoubleSpace>();
    let pt = ed.point();
    let t = &ed.cur().text;
    let lines: Vec<String> = p.texts.iter().map(|r| t.slice_string(r.clone())).collect();
    let line_refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let html_tags = ed.cur().mode.lang().is_some_and(Lang::is_markup);
    let mut ws = words(&line_refs, ed.cur().mode.lang());
    if matches!(ed.cur().mode.lang(), Some(Lang::C | Lang::Cpp))
        && p.suffix.is_empty()
        && let Some(line) = lines.first()
    {
        cpp_closing_spaces(&mut ws, &p.first_prefix, line);
    }
    if matches!(ed.cur().mode.lang(), Some(Lang::Heex | Lang::Mhtml)) {
        // A tag can occupy more than one word. SGML keeps the name
        // and its first argument together. A component or directive
        // can begin a line, but <% and <%= still bind their first word.
        let mut after_name = false;
        for word in &mut ws {
            let name = word
                .text
                .strip_prefix("</")
                .or_else(|| word.text.strip_prefix('<'))
                .is_some_and(|s| {
                    s.starts_with("!--")
                        || s.starts_with(|c: char| c.is_alphabetic() || matches!(c, '_' | ':'))
                });
            word.tag = after_name || name;
            after_name = (name && !word.text.contains('>')) || matches!(word.text, "<%" | "<%=");
        }
    }
    let (mut new, new_spans) = fill_words_spans(
        &ws,
        (&p.first_prefix, initial),
        &p.rest_prefix,
        fill,
        double,
        tw,
        !ed.current_prefix_arg.is_none(),
    );
    if padded {
        new.push_str(&" ".repeat(p.suffix.len() - suffix.len()));
        new.push_str(suffix);
    } else {
        new.push_str(&p.suffix);
    }
    // Successive fills can amalgamate, even when the last fill makes
    // no net change. Wrapping text across multiple lines or restoring
    // the closing padding in C# starts a separate undo group.
    if !(text_mode && new.contains('\n') || padded && ed.cur().mode.lang() == Some(Lang::CSharp)) {
        ed.undo_auto_amalgamate();
    }
    let t = &ed.cur().text;
    let old = t.slice_string(p.range.clone());
    // Each comment line is joined before wrapping, even if all
    // the breaks will be put back.
    let slash_mode = matches!(
        ed.cur().mode.lang(),
        Some(Lang::Java | Lang::TypeScript | Lang::JavaScript)
    );
    let joins_comment = slash_mode
        && p.texts.len() > 1
        && (p.rest_prefix.trim().starts_with(['/', '*']) || old.trim_start().starts_with("/*"));
    // Plain paragraphs are joined from the first break. Indentation
    // on Dockerfile continuations or Diff context lines is removed
    // before that join, so there undo restores the original point.
    let joins_first = match ed.cur().mode.lang() {
        Some(Lang::Toml | Lang::Make | Lang::Heex) => p.rest_prefix.is_empty(),
        Some(Lang::Css) => {
            p.rest_prefix.is_empty()
                || old
                    .split_once('\n')
                    .is_some_and(|(_, rest)| rest.starts_with("/*"))
        }
        Some(
            Lang::Dockerfile
            | Lang::Diff
            | Lang::Proto
            | Lang::Mhtml
            | Lang::Ruby
            | Lang::Java
            | Lang::TypeScript
            | Lang::JavaScript,
        ) => p.rest_prefix.is_empty() && !old.contains("\n ") && !old.contains("\n\t"),
        _ => prose && !old.contains("\n ") && !old.contains("\n\t"),
    };
    let first_break = joins_first
        .then(|| old.find('\n'))
        .flatten()
        .map(|i| p.range.start + i);
    let undo_at_break =
        !t.is_modified() && (p.rest_prefix.is_empty() || ed.cur().mode.lang() == Some(Lang::Css));
    if old == new {
        // Closing quotes are a separate PEP 257 adjustment even if
        // the words of this paragraph already fit their lines.
        if let Some((r, quotes, indent)) = p.docstring {
            return pep257_close(ed, r.end - quotes, &indent, true);
        }
        // Even when filling puts every break back where it was, undo
        // stops at this fill instead of undoing the preceding command.
        // As when joining lines below, the first change to plain
        // text leaves point at the first break.
        let positions = if padded {
            let end = p.range.end - p.suffix.len();
            if pt > end && pt <= p.range.end - suffix.len() {
                ed.set_point(end);
            }
            Some((pt, end))
        } else if (joins_comment
            || ((prose || ed.cur().mode.lang() == Some(Lang::Ruby)) && !joins_first))
            && let Some(last) = old.rfind('\n')
        {
            Some((pt, p.range.start + last + 1))
        } else if let Some(first) = first_break {
            let undo = if undo_at_break { first } else { pt };
            Some((undo, p.range.start + old.rfind('\n').unwrap() + 1))
        } else {
            None
        };
        if let Some((undo, redo)) = positions {
            ed.cur_mut().text.record_unchanged(undo, redo);
            // With no text tick, post-command cannot tell that this
            // buffer needs a boundary before the next command.
            ed.cancel_amalgamation();
            ed.deactivate_mark = true;
        }
        return Ok(());
    }
    // How many non-blank characters of the words come before point, and
    // whether point sits immediately after a word (before whitespace or
    // end of line), in which case it stays attached to that word's end
    // rather than jumping across the space to the next word. In a later
    // line's prefix it is before that line's first word.
    // Point at the start of a first line without text stays there, with
    // whatever is joined to that line after it.
    let at_empty_start = pt == p.texts[0].start && p.texts[0].is_empty();
    let before = (pt >= p.texts[0].start && pt <= p.range.end && !at_empty_start).then(|| {
        let count = p
            .texts
            .iter()
            .zip(&lines)
            .map(|(r, s)| {
                s.char_indices()
                    .filter(|&(i, c)| r.start + i < pt && !c.is_whitespace())
                    .count()
            })
            .sum::<usize>();
        let at_word_end = count > 0
            && p.texts.iter().any(|r| r.start < pt && pt <= r.end)
            && t.char_before(pt).is_some_and(|c| !c.is_whitespace())
            && t.char_at(pt).is_none_or(char::is_whitespace);
        (count, at_word_end)
    });
    let start = p.range.start;
    // Emacs joins the lines from the first break before wrapping
    // them again. Undo of the first change to a saved buffer returns
    // there. Later changes and fills with a prefix restore point.
    let sentence_join = double
        && lines.first().is_some_and(|line| {
            let end = if html {
                strip_trailing_html_tags(line)
            } else {
                line
            };
            end.ends_with(|c| super::motion::sentence_punctuation(c, html_tags))
        });
    // Text mode deletes breaks beside Han or kana before replacing
    // other breaks with spaces. The deletion saves the original point.
    let delete_break = text_mode
        && ws
            .windows(2)
            .any(|w| w[0].join_next && w[0].source.0 != w[1].source.0);
    if undo_at_break
        && !sentence_join
        && !delete_break
        && let Some(at) = first_break
    {
        ed.cur_mut().text.set_point_before_command(Some(at));
        ed.set_point(at);
    }
    // A tab in a Make value or C-style comment is expanded before
    // repeated spaces are removed. A padded block comment has
    // already removed its closing padding at that point.
    if (ed.cur().mode.lang() == Some(Lang::Make) || fills_padding)
        && !padded
        && !ed.cur().text.is_modified()
        && !old.contains('\n')
        && let Some(at) = lines[0].find('\t')
    {
        ed.cur_mut()
            .text
            .set_point_before_command(Some(p.texts[0].start + at));
    }
    let old_end = p.range.end;
    let delta = new.len() as isize - p.range.len() as isize;
    // Collect each word's byte span in `old` so we edit only the changed
    // inter-word whitespace/prefixes, leaving markers inside words put.
    let old_spans: Vec<_> = ws
        .iter()
        .map(|word| {
            let (line, offset) = word.source;
            let at = p.texts[line].start - start + offset;
            at..at + word.text.len()
        })
        .collect();
    let mut retained_space = None;
    if !old_spans.is_empty() {
        // In plain text the indentation on continuation lines comes
        // off before joining or trimming the tail. Keeping that order
        // lets undo restore markers there and makes redo of a reversed
        // undo return to the first indented line.
        let separator = |from: usize, to: usize| {
            let gap = &old[from..to];
            if prose
                && let Some((_, indent)) = gap.rsplit_once('\n')
                && indent.bytes().all(|b| matches!(b, b' ' | b'\t'))
            {
                &gap[..gap.len() - indent.len()]
            } else {
                gap
            }
        };
        let mut removed = 0;
        if prose && !joins_first {
            let mut prev = 0;
            for span in &old_spans {
                let end = prev + separator(prev, span.start).len();
                if end < span.start {
                    ed.delete_region(start + end - removed..start + span.start - removed)?;
                    removed += span.start - end;
                }
                prev = span.end;
            }
        }
        // Trim trailing blanks before breaking lines. Redo leaves point
        // at the last break, even if filling also trimmed the tail.
        let last_old = old_spans.last().unwrap().end;
        let last_new = new_spans.last().unwrap().end;
        let old_tail = &old[last_old..];
        let new_tail = &new[last_new..];
        let trim_after_join = prose
            && new_tail.is_empty()
            && !old_tail.is_empty()
            && old_tail.bytes().all(|b| matches!(b, b' ' | b'\t'));
        if !trim_after_join && old_tail != new_tail {
            let tail_suf = old_tail
                .chars()
                .rev()
                .zip(new_tail.chars().rev())
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a.len_utf8())
                .sum::<usize>();
            let s = start + last_old - removed;
            let e = start + old.len() - tail_suf - removed;
            let wanted = &new_tail[..new_tail.len() - tail_suf];
            if wanted.is_empty()
                && let Some(nl) = old_tail[..e - s].find('\n')
            {
                // A trailing partial line is joined before its spaces
                // are trimmed. On undo its mark stays before the break.
                ed.replace_in_place(s + nl..e, "")?;
                ed.delete_region(s..s + nl)?;
            } else {
                ed.replace(s..e, wanted)?;
            }
        }
        // Emacs first joins lines, then normalizes spaces and trims
        // the tail, and finally wraps lines. We preserve markers with
        // smaller, left-to-right changes. Remember where the last edit
        // of each pass would have left point on redo.
        let mut deleted_break = None;
        let mut join = None;
        let mut spaces = None;
        let normalize_tabs = matches!(
            ed.cur().mode.lang(),
            Some(Lang::CSharp | Lang::Java | Lang::TypeScript)
        );
        let keep_space = normalize_tabs || ed.cur().mode.lang() == Some(Lang::JavaScript);
        let justify_css =
            ed.cur().mode.lang() == Some(Lang::Css) && !ed.current_prefix_arg.is_none();
        let mut normalized_tab = None;
        let mut prev_old = 0usize;
        let mut prev_new = 0usize;
        for (ow, nw) in old_spans.iter().zip(&new_spans) {
            let old_gap = separator(prev_old, ow.start);
            let new_gap = &new[prev_new..nw.start];
            // An SGML sentence ending can include an entire tag.
            // Its internal blanks stay put along with the characters.
            if (start + ow.start..start + ow.end).contains(&pt)
                && old[ow.clone()].contains([' ', '\t'])
            {
                retained_space = Some(pt - ow.start + nw.start);
            }
            // Keep point between the two sentence spaces even when
            // the rest of the gap (such as a line break) disappears.
            if new_gap == "  "
                && ((keep_space && old_gap.starts_with("  "))
                    || (html && matches!(old_gap.as_bytes(), [b' ' | b'\t', b' ' | b'\t', ..])))
                && pt == start + prev_old + 1
            {
                retained_space = Some(start + prev_new + 1);
            }
            // When justification widens an existing gap, leave point
            // before the extra spaces, as a marker at the word would.
            if justify_css && old_gap == " " && new_gap.starts_with("  ") && pt == start + ow.start
            {
                retained_space = Some(start + prev_new + 1);
            }
            if prose && new_gap.starts_with('\n') && new_gap.len() > 1 && !old_gap.is_empty() {
                // Rewrap before removing the old separator, even when the
                // line still breaks at the same word. Markers within the
                // whitespace follow the new line's entire indentation.
                let s = start + prev_new;
                ed.insert_at(s, new_gap)?;
                let end = s + new_gap.len();
                ed.delete_region(end..end + old_gap.len())?;
            } else if old_gap != new_gap {
                if old_gap.contains('\n') {
                    if text_mode && new_gap.is_empty() {
                        deleted_break = Some(nw.start);
                    } else {
                        join = Some(nw.start - usize::from(new_gap.ends_with(' ')));
                    }
                    // A retained blank before the break leaves two
                    // spaces once the newline is replaced. The last
                    // edit on redo is then the space normalization.
                    if (ed.cur().mode.lang() == Some(Lang::Dockerfile)
                        && old_gap.starts_with([' ', '\t'])
                        && new_gap == " ")
                        || (prose
                            && matches!(new_gap, " " | "  ")
                            && old_gap
                                .bytes()
                                .take_while(|b| matches!(b, b' ' | b'\t'))
                                .count()
                                >= new_gap.len())
                        || (joins_comment
                            && matches!(new_gap, " " | "  ")
                            && old_gap.starts_with(new_gap))
                    {
                        spaces = Some(nw.start);
                    }
                } else if old_gap.len() > new_gap.len()
                    && (old_gap.starts_with(new_gap)
                        || (matches!(
                            ed.cur().mode.lang(),
                            Some(
                                Lang::C | Lang::Cpp | Lang::CSharp | Lang::Java | Lang::TypeScript
                            )
                        ) && new_gap == " "
                            && old_gap.bytes().all(|c| matches!(c, b' ' | b'\t'))))
                {
                    spaces = Some(nw.start);
                }
                // Normalize retained tabs one at a time, before
                // deleting extra whitespace. A marker after a tab
                // stays after the corresponding space even if the
                // newline that followed the tab goes away.
                let mut gp = 0;
                for (a, b) in old_gap.chars().zip(new_gap.chars()) {
                    if a == '\t' && b == ' ' {
                        let pos = start + prev_new + gp;
                        if !prose {
                            ed.replace(pos..pos + 1, " ")?;
                        }
                        // Tab normalization follows joining lines and
                        // can be the last edit seen on redo.
                        if prose || normalize_tabs {
                            normalized_tab = Some(pos - start);
                        }
                    } else if a != b {
                        break;
                    }
                    gp += a.len_utf8();
                }
                // At the newline after a retained sentence space, point
                // stays between the two blanks of the joined sentence.
                if gp > 0
                    && pt == start + prev_old + gp
                    && old_gap[gp..].starts_with('\n')
                    && new_gap[gp..].starts_with(' ')
                {
                    retained_space = Some(start + prev_new + gp);
                }
                let s = start + prev_new + gp;
                let e = start + prev_new + old_gap.len();
                // On joining lines, drop the next line's prefix
                // first. Markers there then follow the newline as it
                // turns into a space.
                let mut end = e;
                if !new_gap.contains('\n')
                    && let Some(nl) = old_gap.find('\n')
                {
                    end = s + nl + 1 - gp;
                    if end < e {
                        ed.delete_region(end..e)?;
                    }
                }
                // Even with enough spaces already present, HTML joins
                // before normalizing tabs or deleting excess blanks.
                // Undo leaves a mark from the next line at the break.
                let trim_join = html && gp == new_gap.len() && old_gap.ends_with('\n') && end > s;
                if trim_join {
                    ed.replace_in_place(end - 1..end, " ")?;
                } else if let Some(prefix) = new_gap[gp..].strip_prefix('\n') {
                    // Break before removing the separating blanks. Redo
                    // then leaves point just before the new line's prefix.
                    ed.insert_at(s, "\n")?;
                    ed.replace(s + 1..end + 1, prefix)?;
                } else if old_gap[gp..].starts_with('\n')
                    && (new_gap == " " || (prose && new_gap == "  "))
                {
                    // Substitute for the newline in place. This keeps
                    // markers still and lets a region ending before
                    // the space exclude both halves of the join.
                    let extra = usize::from(&new_gap[gp..] == "  ");
                    if extra != 0 {
                        // Insert the extra sentence space before the
                        // break. Undo leaves new marks at the join.
                        ed.insert_at(s, " ")?;
                    }
                    ed.replace_in_place(s + extra..end + extra, &new_gap[gp + extra..])?;
                } else if s < end || gp < new_gap.len() {
                    if text_mode && new_gap.is_empty() && old_gap == "\n" {
                        // Delete backward from the following line.
                        ed.set_point(end);
                    } else if (matches!(ed.cur().mode.lang(), Some(Lang::Make | Lang::Cmake))
                        || ed.this_command == Some("c-fill-paragraph")
                        || (keep_space && !padded && !joins_comment))
                        && gp == new_gap.len()
                        && !old_gap.contains('\n')
                    {
                        ed.set_point(end);
                    }
                    ed.replace(s..end, &new_gap[gp..])?;
                }
                // Normalize tabs in prose after joining the lines. Undo
                // then restores a tab before it reinstates the newline,
                // preserving a mark between those two characters.
                if prose {
                    for (i, _) in old_gap[..gp].match_indices('\t') {
                        let pos = start + prev_new + i;
                        ed.replace_in_place(pos..pos + 1, " ")?;
                    }
                }
                if trim_join {
                    ed.delete_region(s..end)?;
                }
            }
            prev_old = ow.end;
            prev_new = nw.end;
        }
        if trim_after_join {
            ed.delete_region(start + last_new..start + last_new + old_tail.len())?;
        }
        // When a Python statement fits on one line, the last change
        // removes the indentation that preceded its first word.
        if ed.cur().mode.lang() == Some(Lang::Python)
            && old_spans[0].start > 0
            && new_spans[0].start == 0
            && !new.contains('\n')
        {
            let point = ed.point();
            ed.cur_mut().text.record_unchanged(point, start);
        }
        // In C-style comments a run of spaces collapses after all tabs have
        // become spaces, even a tab farther along the same line.
        if prose
            || (slash_mode && new.contains('\n'))
            || (fills_padding
                && !padded
                && old_tail == new_tail
                && (joins_comment
                    || (!new.contains('\n') && (!old.contains('\n') || normalized_tab.is_some()))))
            || matches!(
                ed.cur().mode.lang(),
                Some(
                    Lang::Dockerfile
                        | Lang::Markdown
                        | Lang::Make
                        | Lang::Heex
                        | Lang::Mhtml
                        | Lang::Starlark
                        | Lang::Diff
                        | Lang::Ruby
                )
            )
        {
            let redo = new
                .rfind('\n')
                .map(|i| i + 1)
                .or_else(|| (old_tail != new_tail).then_some(last_new))
                .or(spaces)
                .or(normalized_tab)
                .or(join)
                .or(deleted_break);
            if let Some(pos) = redo {
                let point = ed.point();
                ed.cur_mut().text.record_unchanged(point, start + pos);
            }
        }
    } else {
        // Trim common prefix and suffix so markers in unchanged text stay put.
        let prefix = old
            .char_indices()
            .zip(new.char_indices())
            .take_while(|((_, a), (_, b))| a == b)
            .last()
            .map_or(0, |((i, a), _)| i + a.len_utf8());
        let suffix = old[prefix..]
            .chars()
            .rev()
            .zip(new[prefix..].chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum::<usize>();
        ed.replace(
            (start + prefix)..(old_end - suffix),
            &new[prefix..new.len() - suffix],
        )?;
    }
    let words_end = new.len() - p.suffix.len();
    if padded {
        let point = ed.point();
        ed.cur_mut().text.record_unchanged(point, start + words_end);
    }
    match before {
        _ if block_close.is_some_and(|close| pt > close) => {
            ed.set_point(pt.saturating_add_signed(delta))
        }
        Some((k, at_word_end)) => {
            // The same character, past each line's prefix.
            let mut seen = 0;
            let mut pos = words_end;
            let mut text_start = p.first_prefix.len();
            for (j, c) in new[..words_end].char_indices() {
                if c == '\n' {
                    text_start = j + 1 + p.rest_prefix.len();
                } else if j >= text_start && !c.is_whitespace() {
                    if at_word_end {
                        if seen + 1 == k {
                            pos = j + c.len_utf8();
                            break;
                        }
                    } else if seen == k {
                        pos = j;
                        break;
                    }
                    seen += 1;
                }
            }
            ed.set_point(retained_space.unwrap_or(start + pos));
        }
        None if pt > old_end => ed.set_point((pt as isize + delta) as usize),
        None => ed.set_point(pt),
    }
    if let Some((r, quotes, indent)) = p.docstring {
        pep257_close(
            ed,
            (r.end as isize + delta) as usize - quotes,
            &indent,
            false,
        )?;
    }
    Ok(())
}

/// Puts a docstring's closing quotes, which start at `close`, on a line of
/// their own after a blank one.
fn pep257_close(ed: &mut Editor, close: usize, indent: &str, unchanged: bool) -> CmdResult {
    let t = &ed.cur().text;
    let mut ws = close;
    while matches!(t.char_before(ws), Some(' ' | '\t' | '\n')) {
        ws -= 1;
    }
    let want = format!("\n\n{indent}");
    let pt = ed.point();
    let old = t.slice_string(ws..close);
    if old != want {
        // With only a line break to remove, undo restores the join
        // position before inserting the closing quotes' new margin.
        if unchanged && old == "\n" {
            ed.cur_mut().text.set_point_before_command(Some(ws));
        }
        ed.replace(ws..close, &want)?;
    } else if unchanged {
        ed.cur_mut().text.record_unchanged(pt, ws);
        ed.cancel_amalgamation();
        ed.deactivate_mark = true;
    }
    if pt >= ws && pt <= close {
        ed.set_point(ws);
    }
    Ok(())
}

pub fn fill_paragraph(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if let Some(scan) = ed.mini_scan() {
        if ed.region_active()
            && let Some(mark) = scan.mark
            && mark != scan.point
        {
            let start = mark.min(scan.point);
            let end = mark.max(scan.point);
            if end <= scan.input {
                // A region ending in the prompt can only be filled
                // unchanged. Trimming its trailing padding would edit it.
                let region = scan.text.slice_string(start..end);
                let trimmed = region.trim_end();
                if !trimmed.is_empty() && trimmed.len() < region.len() {
                    scan.set_point(ed, start + trimmed.len());
                    return Err(CmdError::user("Text is read-only"));
                }
                return Ok(());
            }
        }
        // Ordinary filling narrows to the editable input.
        if scan.point < scan.input {
            ed.set_point(0);
        }
    }
    // Filling comment text also sets up comment-start-skip for the
    // next prog-fill-reindent-defun in this SQL buffer.
    if ed.cur().mode.lang() == Some(Lang::Sql) {
        ed.cur_mut().sql_comments_normalized = true;
    }
    if let Some(r) = ed.cur().region()
        && !r.is_empty()
    {
        return fill_region(ed, r.start, r.end);
    }
    fill_paragraph_at_point(ed)
}

/// [`fill_paragraph`] called with no region to fill: the paragraph at
/// point, though the mark is active.
pub(super) fn fill_paragraph_at_point(ed: &mut Editor) -> CmdResult {
    let pt = ed.point();
    // SQL recognizes /* */ syntactically, but only -- introduces a
    // comment paragraph. On the first line the search for that
    // delimiter fails before any changes are made.
    if ed.cur().mode.lang() == Some(Lang::Sql)
        && let Some((Context::Comment, range)) = ed.structure().literal_at(pt)
        && ed.cur().text.starts_with_at(range.start, "/*")
    {
        if ed.cur().text.line_beginning(pt) == ed.point_min() {
            return Err(CmdError::user("Beginning of buffer"));
        }
        return fill_text_paragraph(ed);
    }
    if ed.cur().mode.lang() == Some(Lang::Yaml)
        && let Some(body) = ed.structure().yaml_scalar_body(pt)
    {
        // yaml-ts-mode fills all paragraphs of the scalar. At the end
        // of its header, point moves inside the temporary restriction.
        ed.set_point(pt.clamp(body.start, body.end));
        return fill_region(ed, body.start, body.end);
    }
    // Make fills comments, assignments and continued lines. A
    // comment marker after a continuation starts a text paragraph.
    if ed.cur().mode.lang() == Some(Lang::Make) {
        let t = &ed.cur().text;
        let start = t.line_beginning(ed.point());
        if t.char_at(skip_whitespace(t, start, t.line_limit(start))) != Some('#') {
            return fill_make_line(ed);
        }
        if start > t.point_min() && t.char_before(start - 1) == Some('\\') {
            return fill_text_paragraph(ed);
        }
    }
    // Markdown's filling is its own (`fill-paragraph-function`).
    if let Some(r) = super::mdfill::fill_paragraph(ed) {
        return r;
    }
    // In MHTML the guest language decides whether M-q reindents code
    // or fills text. The actual paragraph still belongs to the HTML
    // buffer, until a script comment command installs its own filler.
    if ed.cur().mode.lang() == Some(Lang::Mhtml) && !ed.cur().script_comment_breaks {
        return fill_text_paragraph(ed);
    }
    if ed.cur().mode.lang() == Some(Lang::Css) {
        let st = ed.structure();
        let t = st.text;
        if let Some(open) = st.unfinished_block_comment(t.line_limit(pt)) {
            // With no closer there is no comment to narrow to. A bare
            // opener at the end of the buffer has no paragraph either.
            if skip_blanks(t, open + 2) == t.point_max() {
                return Ok(());
            }
            return fill_text_paragraph(ed);
        }
        if st.tree.is_some_and(|tree| tree.root_node().has_error())
            && st
                .comment_between(t.line_beginning(pt), t.line_limit(pt))
                .is_none()
            && st.open_quote_on_line(pt, "\"'").is_some()
        {
            return fill_text_paragraph(ed);
        }
    }
    // CSS's filling (`css-fill-paragraph`): fills `/* */` comments and
    // reformats `{ ... }` declaration blocks, and leaves the rest to
    // what follows.
    if matches!(ed.lang_at(ed.point()), Some(Lang::Css | Lang::Scss))
        && super::css::fill_paragraph(ed)?
    {
        return Ok(());
    }
    if ed.cur().mode.lang() == Some(Lang::Python) {
        let st = ed.structure();
        if let Some(range) = st.python_fill_statement(pt)
            && st.open_damaged_string(range.clone()).is_some()
        {
            return fill_unclosed_python_statement(ed, range.start);
        }
    }
    if let Some(p) = code_paragraph(ed) {
        return match p {
            Some(p) => refill(ed, p),
            None => Ok(()),
        };
    }
    fill_text_paragraph(ed)
}

/// With an unclosed string the apparent closing bracket is text.
/// Fill up to the next paragraph break, then reindent the blank
/// lines in the unfinished statement, including a final empty line.
fn fill_unclosed_python_statement(ed: &mut Editor, start: usize) -> CmdResult {
    let t = &ed.cur().text;
    let margin = t.slice_string(start..skip_blanks(t, start));
    let mut texts = Vec::new();
    let mut end = start;
    let mut line = start;
    let margin_width = margin.width();
    loop {
        let first = skip_blanks(t, line);
        let limit = t.line_limit(line);
        if first >= limit || t.slice_string(line..first).width() < margin_width {
            break;
        }
        texts.push(first..trim_end(t, first, limit));
        end = limit;
        if end == t.point_max() {
            break;
        }
        line = end + 1;
    }
    if texts.is_empty() {
        return Ok(());
    }
    let opener = t.slice_string(start..t.line_limit(start));
    let continuation = opener
        .find(['(', '[', '{'])
        .map_or_else(|| margin.clone(), |i| " ".repeat(opener[..i].width() + 2));
    refill(
        ed,
        Paragraph {
            range: start..end,
            texts,
            first_prefix: margin.clone(),
            rest_prefix: continuation.clone(),
            suffix: String::new(),
            docstring: None,
        },
    )?;
    let t = &ed.cur().text;
    let mut bol = t.line_limit(start);
    let mut prefix = margin;
    while bol < ed.text_len() {
        bol += 1;
        let end = ed.cur().text.line_limit(bol);
        let first = skip_blanks(&ed.cur().text, bol);
        if first == end {
            let pt = ed.point();
            if ed.cur().text.slice_string(bol..end) != prefix {
                ed.replace(bol..end, &prefix)?;
            }
            if (bol..=end).contains(&pt) {
                ed.set_point(bol + prefix.len());
            }
            bol += prefix.len();
        } else {
            // A later definition at an outer margin isn't part of
            // this paragraph. Preserve its body and trailing blanks.
            if ed.cur().text.slice_string(bol..first).width() < margin_width {
                break;
            }
            if ed.cur().text.starts_with_at(bol, &continuation) {
                prefix.clone_from(&continuation);
            }
            bol = end;
        }
    }
    Ok(())
}

/// Match an assignment even when a partially edited variable name
/// leaves the Make parser without an assignment node.
fn make_assignment(line: &str) -> bool {
    let line = ["export", "override"]
        .iter()
        .find_map(|keyword| {
            line.strip_prefix(keyword)
                .filter(|rest| rest.starts_with([' ', '\t']))
        })
        .unwrap_or(line)
        .trim_start_matches([' ', '\t']);
    let Some((lhs, _)) = line.split_once('=') else {
        return false;
    };
    let lhs = ["::", ":?", "+:", "+?", "*:", "*?", "!", "*", ":", "+", "?"]
        .iter()
        .find_map(|op| lhs.strip_suffix(op))
        .unwrap_or(lhs);
    let name = lhs.trim_end_matches([' ', '\t']);
    !name.is_empty() && !name.contains([' ', '\t', ':', '#'])
}

/// Fill a Make assignment or any run of continued lines. Strip the
/// continuation padding first so that a marker on a backslash stays
/// with the preceding word. Put the backslashes back after wrapping.
fn fill_make_line(ed: &mut Editor) -> CmdResult {
    let t = &ed.cur().text;
    let pt = ed.point();
    let mut start = t.line_beginning(pt);
    while start > t.point_min() && t.char_before(start - 1) == Some('\\') {
        start = t.line_beginning(start - 1);
    }
    let mut line = start;
    let mut breaks = Vec::new();
    let end = loop {
        let eol = t.line_limit(line);
        if eol == line || eol == t.point_max() || t.char_before(eol) != Some('\\') {
            break eol;
        }
        let mut pad = eol - 1;
        while pad > line && matches!(t.char_before(pad), Some(' ' | '\t')) {
            pad -= 1;
        }
        breaks.push(pad..eol);
        line = eol + 1;
    };
    if breaks.is_empty() && !make_assignment(&t.slice_string(start..end)) {
        return Ok(());
    }
    // With an empty final line, the last backslash belongs to
    // the text. The extra newline goes away.
    let empty = line == end && line > start;
    let tail = t.len() - end;
    if empty {
        breaks.pop();
        ed.delete_region(end - 1..end)?;
    }
    for gap in breaks.into_iter().rev() {
        ed.delete_region(gap)?;
    }
    let t = &ed.cur().text;
    let end = t.len() - tail;
    // A line of just blanks separates paragraphs and keeps its
    // indentation, including at the end of the continued region.
    let mut from = start;
    let mut to = end;
    let mut p = start;
    while p < end {
        let eol = t.line_limit(p);
        if skip_whitespace(t, p, eol) == eol {
            if p > ed.point() {
                to = p - 1;
                break;
            }
            from = eol + 1;
        }
        p = eol + 1;
    }
    if from < to {
        fill_text_range(ed, from, to, &[], 1)?;
    }
    let t = &ed.cur().text;
    let mut line = t.line_beginning(t.len() - tail);
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let mut slashes = Vec::new();
    let mut column = 48;
    while line > start {
        let eol = line - 1;
        line = t.line_beginning(eol);
        let col = width(&t.slice_string(line..eol), 0, tw);
        column = column.max((col / tw + 1) * tw);
        slashes.push((eol, col));
    }
    let mut shift = 0;
    for (eol, col) in slashes.into_iter().rev() {
        let eol = eol + shift;
        let mut pad = super::indent::indent_string(ed, col, column);
        pad.push('\\');
        ed.insert_at(eol, &pad)?;
        shift += pad.len();
    }
    Ok(())
}

/// Fill a CSS `/* ... */` comment at point (used by `css::fill_paragraph`).
pub(super) fn fill_css_comment(ed: &mut Editor, range: Range<usize>) -> CmdResult {
    // css-fill-paragraph narrows to the comment. On a single line
    // this excludes indentation and any code before or after it.
    // Treat both delimiters as words, even in an empty comment.
    let t = &ed.cur().text;
    if ed.cur().mode.lang() == Some(Lang::Css)
        && t.line_of(range.start) == t.line_of(range.end)
        && range.end >= range.start + 4
        && t.starts_with_at(range.end - 2, "*/")
    {
        let marker = range.start + 2;
        let text = skip_blanks(t, marker);
        let tw = ed.get::<s::TabWidth>().max(1) as usize;
        let col = 2 + width(&t.slice_string(marker..text), 0, tw);
        return refill(
            ed,
            Paragraph {
                texts: std::iter::once(range.clone()).collect(),
                range,
                first_prefix: String::new(),
                rest_prefix: " ".repeat(col),
                suffix: String::new(),
                docstring: None,
            },
        );
    }
    match code_paragraph(ed) {
        Some(Some(mut p)) => {
            if ed.cur().mode.lang() == Some(Lang::Css)
                && ed.cur().text.starts_with_at(p.texts[0].start, "/*")
            {
                p.range.start = p.texts[0].start;
                p.first_prefix.clear();
            }
            refill(ed, p)
        }
        _ => Ok(()),
    }
}

/// `fill-region`: each paragraph between `start` and `end` is filled by
/// itself, the first from `start` on and the last as far as `end`.
fn fill_region(ed: &mut Editor, start: usize, end: usize) -> CmdResult {
    if let Some(r) = super::mdfill::fill_region(ed, start, end) {
        return r;
    }
    let style = Paragraphs::of(ed.cur().mode);
    let t = &ed.cur().text;
    let mut paragraphs = Vec::new();
    let mut p = t.line_beginning(start);
    while p < end {
        let next = forward_paragraph_in(t, p, 1, style);
        let to = next.min(end);
        let from = forward_paragraph_in(t, next, -1, style).max(start);
        if from >= p && from < to {
            paragraphs.push(from..to);
        }
        if to <= p {
            break;
        }
        p = to;
    }
    // Undo returns to the first paragraph and redo to the last.
    // Visit them in order, accounting for earlier changes in byte length.
    let original_len = ed.cur().len();
    for r in paragraphs {
        let shift = ed.cur().len() as isize - original_len as isize;
        fill_text_range(
            ed,
            r.start.saturating_add_signed(shift),
            r.end.saturating_add_signed(shift),
            &[],
            0,
        )?;
    }
    Ok(())
}

/// Fills `start..end` as one paragraph of text. `starters` are the
/// comment starters that start a paragraph, as they do for `M-q`.
fn fill_text_range(
    ed: &mut Editor,
    start: usize,
    end: usize,
    starters: &[&str],
    reserve: usize,
) -> CmdResult {
    let t = &ed.cur().text;
    let mut s = start;
    while s < end && matches!(t.char_at(s), Some('\n')) {
        s += 1;
    }
    let mut e = end;
    while e > s && matches!(t.char_before(e), Some('\n')) {
        e -= 1;
    }
    if s >= e {
        return Ok(());
    }
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let mut lines = Vec::new();
    let mut bol = s;
    while bol < e {
        let eol = t.line_limit(bol).min(e);
        lines.push((bol, t.slice_string(bol..eol)));
        bol = eol + 1;
    }
    let prefix: fn(&str) -> &str = match ed.cur().mode.lang() {
        Some(Lang::C | Lang::Cpp) => cpp_prefix,
        Some(Lang::Java | Lang::TypeScript | Lang::JavaScript) => slash_prefix,
        Some(l) if l.is_markup() => leading_blanks,
        _ => adaptive_prefix,
    };
    let mut first = prefix(&lines[0].1).to_string();
    // A prefix with a comment starter isn't one to fill with, where the
    // starter starts a paragraph: of a paragraph of one line it is
    // turned down as one that would start a paragraph with text after
    // it (`fill-context-prefix`), and a line after the first has none.
    // The starter is then a word of the text.
    let blanks = leading_blanks(&first).len();
    if starters.iter().any(|s| first[blanks..].starts_with(s)) {
        first.truncate(blanks);
    }
    let second = lines.get(1).map(|l| prefix(&l.1));
    let rest = if ed.cur().mode.lang() == Some(Lang::JavaScript)
        && let Some(p) = second
        && p.trim_start().starts_with("/*")
    {
        // A block opener on line two stays in the text. Wrapped
        // lines get a space for each character before its body.
        " ".repeat(p.len())
    } else if ed.cur().mode.lang() == Some(Lang::JavaScript)
        && first.trim_start().starts_with("/*")
        && let Some(p) = second
        && p.trim_start().starts_with("//")
    {
        leading_blanks(p).to_string()
    } else if ed.cur().mode.lang() == Some(Lang::Css) && lines[0].1.trim_start().starts_with("/*") {
        // In a region, the second line's opener supplies the
        // indentation of continuation stars. A one-line comment
        // wraps under the first word instead.
        match lines.get(1) {
            Some((_, second)) if second.trim_start().starts_with("/*") => {
                format!("{} * ", leading_blanks(second))
            }
            Some((_, second)) if second.trim_start().starts_with('*') => {
                format!("{}* ", leading_blanks(second))
            }
            None => " ".repeat(width(&lines[0].1[..blanks], 0, tw) + 3),
            second => context_prefix(&first, second.map(|l| prefix(&l.1)), tw),
        }
    } else {
        context_prefix(&first, second, tw)
    };
    let texts = lines
        .iter()
        .enumerate()
        .map(|(i, (bol, line))| {
            let skip = match i {
                0 => first.len(),
                _ if line.starts_with(rest.as_str()) => rest.len(),
                _ => loose_prefix_len(line, &rest),
            };
            bol + skip..bol + line.len()
        })
        .collect();
    if lines.len() > 1 && first.len() == lines[0].1.len() && !first.ends_with([' ', '\t']) {
        first.push(' ');
    }
    // A region may start partway across the first line.
    let initial = crate::display::layout::current_column(t, s, tw);
    refill_from(
        ed,
        Paragraph {
            range: s..e,
            texts,
            first_prefix: first,
            rest_prefix: rest,
            suffix: String::new(),
            docstring: None,
        },
        initial,
        reserve,
    )
}

/// How much of `line` is the fill prefix `prefix` written another way,
/// as `fill-delete-prefix` takes it off a line: with other blanks, or
/// none, where the prefix has some, so a comment line with only its
/// marker, `--`, has the prefix `-- `. None of it when it isn't there.
pub(super) fn loose_prefix_len(line: &str, prefix: &str) -> usize {
    let blanks = |s: &str| s.len() - s.trim_start_matches([' ', '\t']).len();
    let mut at = 0;
    let mut pieces = 0;
    for piece in prefix.split([' ', '\t']).filter(|p| !p.is_empty()) {
        at += blanks(&line[at..]);
        if !line[at..].starts_with(piece) {
            return 0;
        }
        at += piece.len();
        pieces += 1;
    }
    if pieces == 0 {
        return 0;
    }
    at + blanks(&line[at..])
}

/// `fill-paragraph` in text: the paragraph at or after point, refilled
/// with the first line's indentation.
fn fill_text_paragraph(ed: &mut Editor) -> CmdResult {
    let pt = ed.point();
    // Comment commands set up the active paragraph delimiters for
    // the whole page. Entering embedded CSS or JS alone doesn't.
    let starters = if ed.cur().mode.lang() == Some(Lang::Mhtml) {
        if ed.cur().style_comment_starts {
            &["/*"][..]
        } else {
            &["<!--"][..]
        }
    } else {
        comment_starters(ed)
    };
    let style = Paragraphs::of(ed.cur().mode);
    let t = &ed.cur().text;
    // A custom comment starter at the margin separates this line
    // from the plain text below it, including a literal tab starter.
    if let Some(starter) = ed.cur().comment_start.as_deref()
        && t.starts_with_at(t.line_beginning(pt), starter)
        && !t.starts_with_at(t.next_char_pos(t.line_limit(pt)), starter)
    {
        return Ok(());
    }
    // `fill-paragraph` goes to the left margin and forward a paragraph,
    // and gives up if there is none to cross: at the end of the buffer.
    if t.line_beginning(pt) == t.point_max() {
        return Ok(());
    }
    let mut end = forward_paragraph_in(t, pt, 1, style);
    let paragraph_start = forward_paragraph_in(t, end, -1, style);
    let mut start = paragraph_start;
    // Strip leading and trailing paragraph-separator lines (e.g. `</div>`,
    // `</html>`, blank lines) so `M-q` on a separator at EOF does nothing
    // and never merges a closing tag into the preceding paragraph.
    let next_line = |pos: usize| t.clip(t.next_char_pos(t.line_limit(pos)));
    if style.is_separator(t, t.line_beginning(pt)) {
        let mut l = t.line_beginning(pt);
        while l < end && style.is_separator(t, l) {
            let n = next_line(l);
            if n <= l {
                break;
            }
            l = n;
        }
        if l >= end {
            return Ok(());
        }
    }
    while start < end && style.is_separator(t, t.line_beginning(start)) {
        let n = next_line(start);
        if n <= start {
            break;
        }
        start = n;
    }
    while end > start {
        let last_bol = t.line_beginning(t.prev_char_pos(end));
        if style.is_separator(t, last_bol) {
            end = last_bol;
        } else {
            break;
        }
    }
    if start >= end {
        return Ok(());
    }
    // A tag at the paragraph boundary followed by a space and a
    // comment leaves no prose for HEEx to refill. After an empty
    // line the boundary is on that line, before the tag.
    if ed.cur().mode.lang() == Some(Lang::Heex)
        && start == paragraph_start
        && let Some(after) = super::motion::sgml_tag_end(t, skip_blanks(t, start))
        && after < pt
        && matches!(t.char_at(after), Some(' ' | '\t'))
        && t.starts_with_at(after + 1, "<!--")
    {
        return Ok(());
    }
    // In a mode with comments, a line that starts with one starts a
    // paragraph, so that code and comments aren't filled together.
    let comment_line = |bol: usize| {
        let m = skip_blanks(t, bol);
        starters.iter().any(|s| t.starts_with_at(m, s))
    };
    if !starters.is_empty() {
        // From the paragraph's first line, which is after point's when
        // point is on a line that separates paragraphs.
        let mut l = next_line(pt.max(start));
        while l < end {
            if comment_line(l) {
                end = l;
                break;
            }
            l = next_line(l);
        }
        let mut l = t.line_beginning(t.prev_char_pos(end));
        while l > start {
            if comment_line(l) {
                start = l;
                break;
            }
            l = t.line_beginning(l - 1);
        }
        // And a comment line that starts the paragraph before point's
        // line is left out, when it starts at the left margin: the
        // code after it is filled without it.
        let first = if t.char_at(start) == Some('\n') {
            start + 1
        } else {
            start
        };
        // In HTML a tag and one blank can introduce the comment
        // at the paragraph start, e.g. `</p> <!-- note -->`.
        let after_tag = matches!(ed.cur().mode.lang(), Some(Lang::Html | Lang::Mhtml))
            && starters.contains(&"<!--")
            // A preceding empty line starts the paragraph before
            // the tag, so the first line participates in filling.
            && !(first > t.point_min() && t.line_beginning(first - 1) == first - 1)
            && super::motion::sgml_tag_end(t, skip_blanks(t, first)).is_some_and(|after| {
                matches!(t.char_at(after), Some(' ' | '\t')) && t.starts_with_at(after + 1, "<!--")
            });
        if start < pt && (after_tag || starters.iter().any(|s| t.starts_with_at(first, s))) {
            start = next_line(first);
        }
    }
    // Once a comment command has set up script paragraphs,
    // filling at the opening tag stops before the script.
    if ed.cur().script_comment_breaks {
        // Inside a trailing HTML comment, only its own words are
        // filled. Preserve the spacing between it and the tag.
        if let Some((Context::Comment, r)) = ed.cur().structure().literal_at(pt)
            && r.start >= t.point_min()
            && r.end <= t.point_max()
            && t.starts_with_at(r.start, "<!--")
            && r.end <= t.line_limit(r.start)
        {
            return fill_text_range(ed, r.start, r.end, &[], 0);
        }
        return Ok(());
    }
    // Joining the lines leaves the last internal newline matched,
    // even when the replacement moves the words that follow it.
    if ed.cur().mode.lang() == Some(Lang::Sql) && end > start {
        let last = t.line_beginning(t.prev_char_pos(end));
        if last > start {
            super::sql::remember_search(ed.cur_mut(), last - 1..last);
        }
    }
    fill_text_range(ed, start, end, starters, 0)
}

/// Leading spaces and tabs (`sgml-mode`'s `adaptive-fill-regexp`).
fn leading_blanks(line: &str) -> &str {
    let n = line.len() - line.trim_start_matches([' ', '\t']).len();
    &line[..n]
}

/// What starts a comment in the buffer's mode at `pos`, as its
/// `comment-start-skip` has it: none in a mode without comments.
fn comment_starters(ed: &mut Editor) -> &'static [&'static str] {
    comment_starters_at(ed, ed.point())
}

fn comment_starters_at(ed: &mut Editor, pos: usize) -> &'static [&'static str] {
    ed.update_syntax();
    let lang = super::comment::comment_lang(ed.cur(), pos);
    if lang == Some(Lang::Php) {
        return &["//", "/*", "#"];
    }
    // C defaults to inserting block comments, but both starters
    // select comment filling even before point reaches their text.
    if lang == Some(Lang::C) {
        return &["//", "/*"];
    }
    match lang.and_then(|l| l.info().comment_start) {
        Some(s) if s.starts_with('#') => &["#"],
        Some(s) if s.starts_with("--") => &["--"],
        Some(s) if s.starts_with(';') => &[";"],
        Some(s) if s.starts_with("<!--") => &["<!--"],
        Some(s) if s.starts_with("/*") => &["/*"],
        Some(s) if s.starts_with('/') => &["//", "/*"],
        _ => &[],
    }
}

fn elixir_hash(t: &Text, pos: usize) -> Option<usize> {
    let end = t.line_limit(pos);
    t.chars_from(t.line_beginning(pos))
        .take_while(|&(p, _)| p < end)
        .find_map(|(p, c)| (c == '#').then_some(p))
}

/// Whether `pos` is in text, as `prog-fill-reindent-defun` asks
/// (`prog--text-at-point-p`): in a string or a comment, or on a line
/// whose first comment starter is in one, as the starter of a comment
/// after code is, and one that a string holds.
fn text_at(ed: &mut Editor, pos: usize) -> bool {
    let starters = comment_starters_at(ed, pos);
    let php_html = ed.cur().mode.lang() == Some(Lang::Php) && ed.lang_at(pos) == Some(Lang::Html);
    let lua = ed.cur().mode.lang() == Some(Lang::Lua);
    let sql_comments = ed.cur().sql_comments_normalized;
    // Before a guest's comment settings have been installed, point
    // must already be inside the comment or string. Merely sharing a
    // line with one still selects reindentation.
    if ed.cur().mode.lang() == Some(Lang::Mhtml)
        && match ed.lang_at(pos) {
            Some(Lang::JavaScript) => !ed.cur().script_comment_breaks,
            Some(Lang::Css) => !ed.cur().style_comment_starts,
            _ => false,
        }
    {
        let st = ed.structure();
        return st.literal_at(pos).is_some_and(|(kind, r)| {
            if kind == Context::Comment {
                // JavaScript's parser accepts legacy HTML comments.
                // Only its own two comment forms enter the text path.
                pos >= r.start + 2
                    && (st.text.starts_with_at(r.start, "//")
                        || (pos < r.end && st.text.starts_with_at(r.start, "/*")))
            } else {
                pos > r.start && pos < r.end
            }
        });
    }
    let st = ed.structure();
    let t = st.text;
    if st.lang == Some(Lang::Proto) {
        // Only a double quote enters string syntax, even on a line
        // the parser calls a // comment or inside single quotes.
        return st.open_damaged_string(t.point_min()..pos).is_some();
    }
    if st.shell_variable_redirect(pos) {
        let end = t.line_limit(pos);
        return st.open_quote_on_line(pos, "\"'").is_some()
            || t.chars_from(t.line_beginning(pos))
                .take_while(|&(p, _)| p < end)
                .any(|(p, ch)| ch == '#' && !st.shell_symbol_hash(p));
    }
    if st.ruby_heredoc_code(pos) {
        return st.open_quote_on_line(pos, "\"'`").is_some()
            || st
                .comment_between(t.line_beginning(pos), t.line_limit(pos))
                .is_some();
    }
    if php_html {
        // The HTML tree recognizes <!-- -->. prog-fill-reindent-defun
        // instead uses the PHP syntax table throughout the buffer.
        let end = t.line_limit(pos);
        return st.open_quote_on_line(pos, "\"'").is_some()
            || t.chars_from(t.line_beginning(pos))
                .take_while(|&(p, _)| p < end)
                .any(|(p, ch)| match ch {
                    '/' => t.starts_with_at(p, "//") || t.starts_with_at(p, "/*"),
                    '#' => !t.starts_with_at(p, "#["),
                    _ => false,
                });
    }
    // lua-ts-mode's syntax table knows no long brackets: a `--[[`
    // comment is one as far as its first line goes, and a `[[` string
    // none. In those `M-q` reindents, as there, which leaves their
    // lines alone.
    let literal_at = |p: usize| {
        st.literal_at(p).filter(|(kind, r)| {
            if *kind == Context::Comment && st.shell_symbol_hash(r.start) {
                return false;
            }
            !lua || match kind {
                Context::Comment => t.line_of(r.start) == t.line_of(p),
                _ => !t.starts_with_at(r.start, "["),
            }
        })
    };
    // Elixir's hash selects filling anywhere on the line, whether it
    // opens a comment or introduces an interpolation inside a string.
    if st.lang == Some(Lang::Elixir) && elixir_hash(t, pos).is_some() {
        return true;
    }
    if let Some(quoted) = super::comment::elixir_quote_at(&st, pos) {
        return quoted;
    }
    if literal_at(pos).is_some()
        || st.fill_quoted(pos)
        || st.python_fill_statement(pos).is_some()
        || (matches!(st.lang, Some(Lang::Go | Lang::C | Lang::Cpp)) && st.open_quote_on_line(pos, "\"'").is_some())
        // The shell tree puts a parameter expansion back in code.
        // The syntax table still sees the surrounding quotes there.
        || (st.lang == Some(Lang::Bash) && st.open_quote_on_line(pos, "\"'").is_some())
        || st.open_damaged_string(t.point_min()..pos).is_some()
        || st.shell_string_continuation(pos)
    {
        return true;
    }
    // Until a comment command initializes comment-start-skip, a --
    // later on the line does not make the SQL before it comment text.
    if st.lang == Some(Lang::Sql) && !sql_comments {
        return false;
    }
    let eol = t.line_limit(pos);
    let mut p = t.line_beginning(pos);
    if st.lang == Some(Lang::Css)
        && (st.unfinished_block_comment(eol).is_some()
            || st.open_quote_on_line(pos, "\"'").is_some())
    {
        return true;
    }
    // The grammar may lose an unclosed block comment altogether.
    // A break or transposition can leave point on a subsequent line.
    if matches!(
        st.lang,
        Some(Lang::C | Lang::Cpp | Lang::Go | Lang::Java | Lang::Tsx | Lang::JavaScript)
    ) && st.tree.is_some_and(|tree| tree.root_node().has_error())
    {
        for (at, ch) in t
            .chars_before(eol)
            .take_while(|(at, _)| *at >= t.point_min())
        {
            if ch == '*' && t.starts_with_at(at, "*/") {
                break;
            }
            if ch == '/' && t.starts_with_at(at, "/*") && literal_at(at).is_none() {
                return true;
            }
        }
    }
    while p < eol {
        if let Some(s) = starters.iter().find(|s| t.starts_with_at(p, s)) {
            if st.lang == Some(Lang::Bash) {
                return !st.shell_symbol_hash(p);
            }
            // A comment starter in a Go raw literal selects filling.
            // The parsed node is still a string, so there is no
            // comment paragraph to reflow.
            if st.go_raw_literal(p).is_some() {
                return true;
            }
            // At the edge of an HTML fragment point can be in PHP even
            // though the comment marker is in the embedded range.
            if st.lang == Some(Lang::Php)
                && st.mhtml.is_some_and(|page| page.embedded_at(p).is_some())
                && !t.starts_with_at(p, "#[")
            {
                return true;
            }
            // Ruby's syntax table sees the interpolation
            // introducer inside a string. The tree has already
            // switched to embedded code at the following brace.
            if st.fill_quoted(p + s.len()) {
                return true;
            }
            // In unfinished C and C++, a comment starter inside a string
            // still selects text filling on the whole line.
            return literal_at(p + s.len()).is_some()
                || (matches!(st.lang, Some(Lang::C | Lang::Cpp))
                    && st.open_quote_on_line(p, "\"'").is_some());
        }
        p = t.next_char_pos(p);
    }
    false
}

/// `prog-fill-reindent-defun`, `M-q` in programming modes: in a string or
/// comment, or on a line with a comment, fill, and so too when the other
/// end of the region is in one; otherwise reindent the defun around or
/// before point, or in a tree-sitter mode the one around point, whatever
/// the region.
pub fn prog_fill_reindent_defun(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let pt = ed.point();
    let mark = ed
        .cur()
        .region()
        .filter(|r| !r.is_empty() && ed.get::<s::TransientMarkMode>())
        .map(|r| if r.start == pt { r.end } else { r.start });
    if text_at(ed, pt) || mark.is_some_and(|m| text_at(ed, m)) {
        return fill_paragraph(ed, arg);
    }
    // Tree-sitter modes with defuns reindent the one around point.
    let treesit = ed.cur().mode.treesit() && noel_syntax::things(ed.cur().mode.lang()).is_some();
    let st = ed.structure();
    if treesit {
        return match st.defun_at(pt) {
            Some(r) => indent_region_lines(ed, r),
            None => Err(CmdError::user("No defun detected at point")),
        };
    }
    if matches!(st.lang, Some(Lang::Hcl | Lang::Terraform)) {
        // The HCL commands choose a block by its opening brace, even
        // when point is on the header of the next declaration.
        let range = st
            .hcl_reindent(pt)
            .ok_or_else(|| CmdError::user("End of buffer"))?;
        return indent_region_lines(ed, range);
    }
    let range = st
        .defun_to_reindent(pt)
        .map_err(|e| CmdError::user(e.message))?;
    if st.lang == Some(Lang::Sql) {
        super::sql::remember_defun(ed.cur_mut(), &range);
    }
    indent_region_lines(ed, range)
}

/// `c-fill-paragraph`, `M-q` in C: fills a comment or string
/// as `fill-paragraph` does, and does nothing in code.
pub fn c_fill_paragraph(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let Some(Some(p)) = code_paragraph(ed) else {
        return Ok(());
    };
    // The explicit CC Mode command replaces the padding before the
    // closing delimiter even when the words already fit. This is the
    // first edit of the fill, so undo returns point to the delimiter.
    let closer = p.suffix.trim_start_matches([' ', '\t']);
    if closer.starts_with("*/") && closer.len() < p.suffix.len() {
        let end = p.range.end - closer.len();
        let start = p.range.end - p.suffix.len();
        let padding = &p.suffix[..end - start];
        ed.replace(start..end, padding)?;
    }
    refill(ed, p)
}

/// In a buffer with a syntax tree, the paragraph to fill of the comment
/// or string at point, or of the comment on point's line: `Some(None)` if
/// there is one but no paragraph in it to fill. `None` outside of them.
fn code_paragraph(ed: &mut Editor) -> Option<Option<Paragraph>> {
    let pt = ed.point();
    ed.update_syntax();
    let lang = super::comment::comment_lang(ed.cur(), pt)?;
    // JavaScript also recognizes an HTML comment after the script
    // opener. Leave the markup in place when filling the script.
    if ed.cur().mode.lang() == Some(Lang::Mhtml) && lang == Lang::JavaScript {
        let t = &ed.cur().text;
        let bol = t.line_beginning(pt);
        if let Some(after) = super::motion::sgml_tag_end(t, skip_blanks(t, bol))
            && after < pt
            && matches!(t.char_at(after), Some(' ' | '\t'))
            && t.starts_with_at(after + 1, "<!--")
        {
            return Some(None);
        }
    }
    if lang == Lang::Html && ed.cur().mode.lang() == Some(Lang::Php) {
        // c-ts-common has no PHP comment node to fill in the HTML tree.
        return Some(None);
    }
    // In HTML the text paragraph rules decide whether to
    // include the first line, even when it's an empty comment.
    if lang == Lang::Html && matches!(ed.cur().mode.lang(), Some(Lang::Html | Lang::Mhtml)) {
        return None;
    }
    let tw = ed.get::<s::TabWidth>().max(1) as usize;
    let tabs = ed.get::<s::IndentTabsMode>();
    let st = ed.structure();
    st.tree?;
    let t = st.text;
    if lang.is_markup()
        && lang != Lang::Heex
        && (t.starts_with_at(t.bol(pt), "<!--") || st.context_at(pt) == Context::Comment)
    {
        let line = t.slice_string(t.line_beginning(pt)..t.line_limit(pt));
        // Preserve both delimiters' padding in empty markup comments.
        if let Some(body) = line
            .trim()
            .strip_prefix("<!--")
            .and_then(|s| s.strip_suffix("-->"))
            && body.trim().is_empty()
        {
            return Some(None);
        }
    }
    // HTML has no special code-comment paragraph filler beyond standard text
    // filling with `Paragraphs::Html` (except `<!--` comments fill as text).
    if matches!(lang, Lang::Html | Lang::Heex) {
        return None;
    }
    if let Some(range) = st.python_fill_statement(pt) {
        let texts = (t.line_of(range.start)..=t.line_of(range.end))
            .map(|line| {
                let start = skip_blanks(t, t.line_start(line));
                start..trim_end(t, start, t.line_end(line))
            })
            .collect();
        return Some(Some(Paragraph {
            range,
            texts,
            first_prefix: String::new(),
            rest_prefix: String::new(),
            suffix: String::new(),
            docstring: None,
        }));
    }
    // In an Elixir heredoc or unquoted sigil, a hash introduces a
    // line comment for filling even if the parser sees interpolation.
    let literal = if st.shell_variable_redirect(pt) {
        st.comment_between(t.line_beginning(pt), t.line_limit(pt))
            .map(|r| (Context::Comment, r))
    } else if lang == Lang::Elixir
        && let Some(hash) = elixir_hash(t, pt)
        && super::comment::elixir_quote_at(&st, hash) == Some(false)
    {
        Some((Context::Comment, hash..t.line_limit(pt)))
    } else {
        st.literal_at(pt)
    };
    let (kind, r) = match literal {
        // The Rust grammar gives the third slash or exclamation mark
        // of a doc comment its own marker node, outside its prose.
        Some((Context::Comment, ref r))
            if lang == Lang::Rust
                && pt == r.start + 2
                && (t.starts_with_at(r.start, "//!")
                    || (t.starts_with_at(r.start, "///")
                        && !t.starts_with_at(r.start, "////"))) =>
        {
            return Some(None);
        }
        // A missing brace or semicolon can follow a line comment at
        // exactly its end. The cursor sees the missing token instead.
        Some((Context::Comment, ref r))
            if matches!(lang, Lang::JavaScript | Lang::Rust)
                && pt == r.end
                && st.comment_leaf_at(pt).is_none() =>
        {
            return Some(None);
        }
        // These modes fill a comment on this line only when the
        // tree-sitter cursor is in it. YAML block scalars are above.
        _ if matches!(lang, Lang::Yaml | Lang::GoMod) => {
            let on_line = st.comment_between(t.bol(pt), t.eol(pt));
            match st.comment_leaf_at(pt).and(on_line) {
                Some(r) => (Context::Comment, r),
                None => return Some(None),
            }
        }
        // JSON is filled as text, but for a `//` comment on point's
        // line: json-ts-mode has no filling of its own.
        _ if lang == Lang::Json => {
            let r = st.comment_between(t.bol(pt), t.eol(pt));
            (
                Context::Comment,
                r.filter(|r| t.starts_with_at(r.start, "//"))?,
            )
        }
        // c-ts-common's filling takes only the comment that the node at
        // point is, and YAML's too: nothing in a string.
        Some((Context::String, _)) if c_ts_common(lang) => return Some(None),
        // A mode without filling of its own knows no strings: it fills
        // the comment on point's line, or the paragraph as text.
        Some((Context::String, _)) if plain_fill(lang) => {
            (Context::Comment, st.comment_between(t.bol(pt), t.eol(pt))?)
        }
        Some(lit) => lit,
        // In code, the modes with a filling function of their own fill
        // nothing: python-fill-paragraph, and the two above.
        None if lang == Lang::Python => return Some(None),
        None if c_ts_common(lang) => match st.comment_leaf_at(pt) {
            Some(r) => (Context::Comment, r),
            None => return Some(None),
        },
        // The others fill the comment on point's line, wherever point
        // is on it (`fill-comment-paragraph`).
        None if lang == Lang::Bash && st.tree?.root_node().has_error() => {
            let bol = t.line_beginning(pt);
            let end = t.line_limit(pt);
            let first = skip_blanks(t, bol);
            // A compound command followed by stray punctuation can
            // leave a line's leading hash inside an ERROR node.
            let r = st.comment_between(bol, end).or_else(|| {
                (t.char_at(first) == Some('#') && !st.shell_string_continuation(first))
                    .then_some(first..end)
            })?;
            (Context::Comment, r)
        }
        None => (Context::Comment, st.comment_between(t.bol(pt), t.eol(pt))?),
    };
    // A damaged JSON string can contain what the parser took
    // for a trailing // comment. Fill it with the surrounding text.
    if kind == Context::Comment
        && lang == Lang::Json
        && st.open_damaged_string(t.point_min()..r.start).is_some()
    {
        return None;
    }
    if kind == Context::Comment && st.fill_quoted(r.start) {
        if lang == Lang::Ruby && !st.ruby_heredoc_code(r.start) {
            // A hash in a multiline string starts no comment paragraph.
            return None;
        }
        if lang == Lang::TypeScript && st.tree?.root_node().has_error() {
            // A stray quote can leave apparent line comments inside
            // string text. TypeScript doesn't reflow such a string.
            return Some(None);
        }
    }
    let indent = |col: usize| {
        let mut s = String::new();
        let mut c = 0;
        if tabs {
            while c + tw <= col {
                s.push('\t');
                c += tw;
            }
        }
        s.push_str(&" ".repeat(col - c));
        s
    };
    let column = |pos: usize| width(&t.slice_string(t.bol(pos)..pos), 0, tw);
    Some(match kind {
        Context::Comment if r.len() >= 2 && t.starts_with_at(r.start, "/*") => {
            // Filling an empty C block comment leaves the padding
            // untouched but moves point to the start of that padding.
            let mut p = block_comment(t, &r, pt, lang);
            if lang == Lang::JavaScript && t.starts_with_at(r.start, "/**") && r.contains(&pt) {
                return Some(p.and_then(|p| jsdoc_description(t, &r, pt, p)));
            }
            if c_ts_common(lang)
                && r.len() >= 4
                && t.starts_with_at(r.end - 2, "*/")
                && t.line_of(r.start) == t.line_of(r.end)
            {
                let mut open = r.start + 2;
                while open < r.end - 2 && matches!(t.char_at(open), Some('*' | '!')) {
                    open += 1;
                }
                if let Some(p) = &mut p {
                    let opening_tab = fills_padding(lang) && t.char_at(open) == Some('\t');
                    // In TSX the trailing padding belongs to the
                    // delimiter. Filling leaves point after the text.
                    if lang == Lang::Tsx && pt > p.texts[0].end && pt <= r.end - 2 {
                        ed.set_point(p.texts[0].end);
                    }
                    if p.texts[0].start > open + 1 || opening_tab {
                        p.first_prefix.truncate(open - p.range.start);
                        p.first_prefix.push(' ');
                        // At the first deleted blank point is already
                        // where it belongs after normalizing the gap.
                        // Advancing it would make undo insert backward.
                        if pt > open
                            && pt < p.texts[0].start
                            && !(matches!(
                                lang,
                                Lang::CSharp | Lang::Java | Lang::JavaScript | Lang::TypeScript
                            ) && pt == open + 1)
                        {
                            ed.set_point(p.texts[0].start);
                        }
                    }
                } else if fills_padding(lang) && open < r.end - 2 {
                    // In a padded empty block the entire gap belongs
                    // to the closer. It still participates in undo.
                    p = Some(Paragraph {
                        range: r.clone(),
                        texts: std::iter::once(open..open).collect(),
                        first_prefix: t.slice_string(r.start..open),
                        rest_prefix: String::new(),
                        suffix: t.slice_string(open..r.end),
                        docstring: None,
                    });
                } else if (open..=r.end - 2).contains(&pt) {
                    ed.set_point(open);
                }
            }
            p
        }
        Context::Comment => line_comment(&st, &r, &indent, &column),
        _ => string(&st, &r, pt, lang),
    })
}

/// The languages whose modes fill with `c-ts-common--fill-paragraph`.
fn c_ts_common(lang: Lang) -> bool {
    use Lang::*;
    matches!(
        lang,
        C | Cpp
            | CSharp
            | Dart
            | Scala
            | Scss
            | Prisma
            | Typst
            | Gleam
            | Java
            | Kotlin
            | Php
            | Rust
            | JavaScript
            | TypeScript
            | Tsx
            | Go
            | Swift
            | Odin
            | Glsl
            | Wgsl
            | Cue
    )
}

/// The languages whose modes have no filling function of their own, and
/// fill with `fill-comment-paragraph` or as text. CSS's is here for what
/// its own leaves alone (`css::fill_paragraph`).
fn plain_fill(lang: Lang) -> bool {
    use Lang::*;
    matches!(
        lang,
        Bash | Sql
            | Hcl
            | Terraform
            | Cmake
            | Starlark
            | Proto
            | GoWork
            | Dockerfile
            | Toml
            | Lua
            | Css
            | Ruby
            | Elixir
            | Nix
            | Graphql
            | Latex
            | Haskell
            | Ocaml
            | OcamlInterface
            | Clojure
            | Erlang
            | Fish
            | Nu
            | Rego
    )
}

fn skip_blanks(t: &Text, mut pos: usize) -> usize {
    while matches!(t.char_at(pos), Some(' ' | '\t')) {
        pos += 1;
    }
    pos
}

/// The end of the text on a line before trailing blanks, from `start`
/// to `end`.
fn trim_end(t: &Text, start: usize, mut end: usize) -> usize {
    while end > start && matches!(t.char_before(end), Some(' ' | '\t')) {
        end -= 1;
    }
    end
}

/// A line comment's marker at `pos`: `//`, `///`, `#`, `--`. It is the
/// starter's character as often as it is repeated, as
/// `fill-comment-paragraph` takes it: a line continues a comment's
/// paragraph if it starts with the same marker and anything else, so
/// `---@param` continues one of `---` lines, and `//!` one of `//`.
fn marker_at(t: &Text, pos: usize) -> String {
    let first = t.char_at(pos);
    t.chars_from(pos)
        .map(|(_, c)| c)
        .take_while(|c| {
            Some(*c) == first
                && !c.is_alphanumeric()
                && !c.is_whitespace()
                && !"\"'`([{".contains(*c)
        })
        .take(4)
        .collect()
}

/// The paragraph of the line comment `r` that point's line is in, as
/// `fill-comment-paragraph` finds it: the lines around it that hold
/// only a comment with the same marker, in whatever column, up to one
/// with nothing after its marker, and the line of code above them that
/// such a comment ends, which the paragraph starts on.
fn line_comment(
    st: &noel_syntax::Structure,
    r: &Range<usize>,
    indent: &dyn Fn(usize) -> String,
    column: &dyn Fn(usize) -> usize,
) -> Option<Paragraph> {
    let t = st.text;
    let marker = marker_at(t, r.start);
    let col = column(r.start);
    let line = t.line_of(r.start);
    let code_before = skip_blanks(t, t.bol(r.start)) < r.start;
    let lookup = st.comment_lookup();
    let comment_between = |bol, eol| {
        lookup(bol, eol).or_else(|| {
            (st.lang == Some(Lang::Elixir) && bol <= r.start && r.start < eol).then(|| r.clone())
        })
    };
    // A line with only the comment: where its marker starts and where
    // its text does, which is the line's end when it has none.
    let comment_line = |l: usize| -> Option<(usize, usize)> {
        let bol = t.line_start(l);
        let eol = t.line_end(l);
        let m = skip_blanks(t, bol);
        if marker_at(t, m) != marker {
            return None;
        }
        // The syntax scanner sees a backslashed Make comment as
        // one token. Each physical line still has its own prefix.
        let continued = st.lang == Some(Lang::Make)
            && bol > t.point_min()
            && t.char_before(bol - 1) == Some('\\');
        // A // line above a script's first comment can include the
        // opening tag itself, outside the JavaScript syntax tree.
        let slash_prefix = matches!(st.lang, Some(Lang::Php | Lang::Mhtml)) && marker == "//";
        if !continued && !slash_prefix && comment_between(m, eol).is_none_or(|c| c.start != m) {
            return None;
        }
        Some((m, skip_blanks(t, m + marker.len())))
    };
    // A line of code that the comment ends: the same of it, but that
    // a comment with no text ends at its marker, the blanks after it
    // being the paragraph's last, which filling drops.
    let code_line = |l: usize| -> Option<(usize, usize)> {
        let bol = t.line_start(l);
        let eol = t.line_end(l);
        let first = comment_between(bol, eol)?;
        let mut m = first.start;
        // Adjacent block and line comments on a C or C++ line share a
        // fill prefix. Keep any intervening code outside the fill.
        if matches!(st.lang, Some(Lang::C | Lang::Cpp))
            && l == line
            && t.starts_with_at(m, "/*")
            && first.end <= r.start
        {
            if t.slice_string(first.end..r.start).trim().is_empty() {
                return Some((m, skip_blanks(t, m + 2)));
            }
            m = r.start;
        }
        // Once there is a comment to fill, these modes' prefix
        // ends at the first hash, including one inside quotes.
        if matches!(st.lang, Some(Lang::Elixir | Lang::Cmake | Lang::Ruby))
            && marker == "#"
            && let Some((hash, _)) = t
                .chars_from(bol)
                .take_while(|&(p, _)| p < m)
                .find(|&(_, c)| c == '#')
        {
            m = hash;
        }
        if skip_blanks(t, bol) >= m || marker_at(t, m) != marker {
            return None;
        }
        let after = m + marker.len();
        let ts = skip_blanks(t, after);
        // Some modes keep the padding of an otherwise empty comment
        // before a continuation. The join adds a space after that prefix.
        let continued = ts == eol
            && matches!(
                st.lang,
                Some(
                    Lang::Go
                        | Lang::GoMod
                        | Lang::Elixir
                        | Lang::Php
                        | Lang::JavaScript
                        | Lang::Bash
                )
            )
            && l + 1 < t.line_count()
            && comment_line(l + 1).is_some_and(|(_, text)| text < t.line_end(l + 1));
        Some((m, if ts < eol || continued { ts } else { after }))
    };
    // The line of code the comment starts on, if it does: point's, or
    // the one above the comment's own lines.
    let code_top = if code_before {
        Some(line)
    } else {
        let mut first = line;
        while first > 0 && comment_line(first - 1).is_some() {
            first -= 1;
        }
        (first > 0 && code_line(first - 1).is_some()).then(|| first - 1)
    };
    let top = code_top.unwrap_or(0);
    // A line with text, and one without, which separates paragraphs.
    // The line of code is never one without: its code is text to
    // Emacs's paragraphs.
    let member = |l: usize| {
        if Some(l) == code_top {
            code_line(l)
        } else {
            comment_line(l).filter(|&(_, ts)| ts < t.line_end(l))
        }
    };
    let empty = |l: usize| {
        Some(l) != code_top && comment_line(l).is_some_and(|(_, ts)| ts >= t.line_end(l))
    };
    let eol = t.line_end(line);
    let (mut start, mut ts) = match code_top {
        Some(l) if l == line => code_line(l)?,
        _ => (r.start, skip_blanks(t, r.start + marker.len())),
    };
    let mut line = line;
    if ts >= eol && !code_before {
        // On a line without text, the paragraph is the one after it,
        // as `forward-paragraph` finds it.
        let mut next = line + 1;
        while next < t.line_count() && empty(next) {
            next += 1;
        }
        let after = (next < t.line_count()).then(|| member(next)).flatten();
        match after {
            Some((m, text)) => (line, start, ts) = (next, m, text),
            // With none after it, the one before, which takes in the
            // lines without text and so loses them; or those lines
            // alone, of which the first one's marker is left.
            None => {
                let end = t.line_end(next - 1);
                let mut blank = line;
                while blank > top && empty(blank - 1) {
                    blank -= 1;
                }
                let mut first = blank;
                while first > top && member(first - 1).is_some() {
                    first -= 1;
                }
                let after_marker = match comment_line(blank) {
                    Some((m, _)) => m + marker.len(),
                    None => r.start + marker.len(),
                };
                let texts: Vec<Range<usize>> = if first < blank {
                    (first..blank)
                        .map(|l| member(l).unwrap().1)
                        .map(|s| s..trim_end(t, s, t.line_end(t.line_of(s))))
                        .collect()
                } else {
                    std::iter::once(after_marker..after_marker).collect()
                };
                let rest_prefix = if blank - first > 1 {
                    t.slice_string(t.line_start(first + 1)..texts[1].start)
                } else {
                    format!("{}{marker} ", indent(col))
                };
                return Some(Paragraph {
                    range: t.line_start(first)..end,
                    first_prefix: t.slice_string(t.line_start(first)..texts[0].start),
                    texts,
                    rest_prefix,
                    suffix: String::new(),
                    docstring: None,
                });
            }
        }
    }
    let mut first = line;
    while first > top && member(first - 1).is_some() {
        first -= 1;
    }
    let mut last = line;
    while last + 1 < t.line_count() && member(last + 1).is_some() {
        last += 1;
    }
    // The ! in inner Rust documentation repeats as part of the
    // paragraph's prefix only when the first line supplied one.
    let inner_doc = st.lang == Some(Lang::Rust)
        && marker == "//"
        && t.starts_with_at(
            if first == line {
                start
            } else {
                member(first)?.0
            },
            "//!",
        );
    // An Elixir comment can carry another quotation or list prefix
    // after its hash. Preserve its padding and repeat it on wraps.
    // A continuation with a shorter prefix limits what is repeated.
    let marker_text = |l| {
        if l == line {
            (start, ts)
        } else {
            member(l).unwrap()
        }
    };
    // Bazel uses the whole repeated prefix, including the comment
    // marker. A line missing its second hash contributes the first
    // hash as paragraph text.
    let bazel_prefix = (st.lang == Some(Lang::Starlark) && Some(first) != code_top && first < last)
        .then(|| {
            let marks = |l| {
                let body = t.slice_string(t.line_start(l)..t.line_end(l));
                adaptive_prefix(&body).to_owned()
            };
            context_prefix(&marks(first), Some(&marks(first + 1)), 8)
        })
        .filter(|s| s.split_whitespace().count() > 1);
    let elixir_prefix = (st.lang == Some(Lang::Elixir) && Some(first) != code_top)
        .then(|| {
            let marks = |l| {
                let (_, at) = marker_text(l);
                let body = t.slice_string(at..t.line_end(l));
                adaptive_prefix(&body).trim_end().to_owned()
            };
            let prefix = marks(first);
            if first < last {
                context_prefix(&prefix, Some(&marks(first + 1)), 8)
            } else {
                prefix
            }
        })
        .filter(|s| !s.is_empty());
    let text_start = |l: usize| {
        let (m, at) = marker_text(l);
        if let Some(prefix) = &bazel_prefix {
            m + loose_prefix_len(&t.slice_string(m..t.line_end(l)), prefix)
        } else if inner_doc && t.starts_with_at(m, "//!") {
            skip_blanks(t, m + 3)
        } else if let Some(prefix) = &elixir_prefix
            && (l != first || !prefix.starts_with('*'))
        {
            at + loose_prefix_len(&t.slice_string(at..t.line_end(l)), prefix)
        } else {
            at
        }
    };
    let texts: Vec<Range<usize>> = (first..=last)
        .map(|l| text_start(l)..trim_end(t, text_start(l), t.line_end(l)))
        .collect();
    let mut first_prefix = t.slice_string(t.line_start(first)..text_start(first));
    // A comment with no text after code is joined to the text below it
    // with a blank, as any two lines are.
    if texts[0].is_empty() && texts.len() > 1 {
        first_prefix.push(' ');
    }
    let rest_prefix = if let Some(prefix) = bazel_prefix {
        prefix
    } else if let Some(prefix) = &elixir_prefix {
        let (_, at) = marker_text(first);
        let end = at + loose_prefix_len(&t.slice_string(at..t.line_end(first)), prefix);
        t.slice_string(t.line_start(first)..end)
    } else if last > first && st.lang != Some(Lang::Elixir) {
        t.slice_string(t.line_start(first + 1)..text_start(first + 1))
    } else {
        // With what follows the marker, which may be nothing.
        // The first hash can introduce a Ruby interpolation. Wrap
        // using the spacing after the actual trailing comment marker.
        let gap = if st.lang == Some(Lang::Ruby) && start < r.start {
            let after = r.start + marker.len();
            t.slice_string(after..skip_blanks(t, after))
        } else {
            t.slice_string(start + marker.len()..ts)
        };
        format!("{}{marker}{gap}", indent(col))
    };
    Some(Paragraph {
        range: t.line_start(first)..t.line_end(last),
        texts,
        first_prefix,
        rest_prefix,
        suffix: String::new(),
        docstring: None,
    })
}

/// JSDoc fills one description. The tag, optional type, parameter
/// name and their padding stay outside the editable text.
fn jsdoc_description(t: &Text, r: &Range<usize>, pt: usize, mut p: Paragraph) -> Option<Paragraph> {
    let text = &mut p.texts[0];
    let mut start = text.start;
    // The first padding space belongs to the opener. Later
    // paragraphs can also be filled from the separator before them.
    let mut from = if t.line_of(start) > t.line_of(r.start) + 1 {
        r.start
    } else {
        t.chars_before(start)
            .take_while(|&(_, c)| matches!(c, ' ' | '\t'))
            .last()
            .map_or(start, |(pos, _)| pos + 1)
    };
    if t.char_at(start) == Some('@') {
        let next_word = |at| {
            t.chars_from(at)
                .take_while(|&(pos, _)| pos < text.end)
                .find(|&(_, ch)| ch.is_whitespace())
                .map(|(pos, ch)| (pos + ch.len_utf8(), skip_blanks(t, pos)))
        };
        let tag = start;
        (from, start) = next_word(start)?;
        let param = matches!(
            t.slice_string(tag..start).trim_end(),
            "@param" | "@arg" | "@argument"
        );
        if t.char_at(start) == Some('{') {
            let (close, _) = t
                .chars_from(start)
                .take_while(|&(pos, _)| pos < text.end)
                .find(|&(_, c)| c == '}')?;
            (from, start) = next_word(close)?;
        }
        if param {
            (from, start) = next_word(start)?;
        }
    }
    if pt < from || pt > r.end - 2 || start >= text.end {
        return None;
    }
    p.first_prefix = t.slice_string(p.range.start..start);
    text.start = start;
    // A closer sharing the last line is part of the filled text.
    if t.line_of(p.range.end) == t.line_of(r.end) {
        p.texts.last_mut()?.end = r.end;
        p.range.end = r.end;
        p.suffix.clear();
    }
    Some(p)
}

/// The paragraph of block comment `r` (`/* ... */`) around point's line:
/// its lines with text, after `/*` on the first line and an optional `*`
/// on the others, up to the closing `*/`. With `delimiters`, as
/// `css-fill-paragraph` fills, which narrows to the comment and fills it
/// as text: the `/*` and the `*/` are words of the paragraph they are in,
/// a blank apart from the others and moved to a new line with them, and
/// from a line without text the paragraph is the next one.
fn block_comment(t: &Text, r: &Range<usize>, pt: usize, lang: Lang) -> Option<Paragraph> {
    let delimiters = lang == Lang::Css;
    let jsdoc = lang == Lang::JavaScript && t.starts_with_at(r.start, "/**");
    let (first_line, last_line) = (t.line_of(r.start), t.line_of(r.end - 1));
    let close = r.end - 2;
    // Where each line's text starts and ends.
    let text = |l: usize| -> Range<usize> {
        let bol = t.line_start(l);
        let mut ts = if l == first_line {
            let mut p = r.start + 2;
            // In JavaScript a leading ! is sentence punctuation.
            while p < close
                && (t.char_at(p) == Some('*')
                    || (lang != Lang::JavaScript && t.char_at(p) == Some('!')))
            {
                p += 1;
            }
            skip_blanks(t, p)
        } else {
            let m = skip_blanks(t, bol);
            if t.char_at(m) == Some('*') && m < close {
                skip_blanks(t, m + 1)
            } else {
                m
            }
        };
        let end = if l == last_line { close } else { t.line_end(l) };
        ts = ts.min(end);
        ts..trim_end(t, ts, end)
    };
    let mut line = t.line_of(pt).clamp(first_line, last_line);
    while (delimiters || (jsdoc && line > first_line)) && line < last_line && text(line).is_empty()
    {
        line += 1;
    }
    // C#, Java and TypeScript fill from a delimiter on its own line. Use the paragraph
    // beginning on the next line, or the one above a trailing separator.
    if matches!(lang, Lang::CSharp | Lang::Java | Lang::TypeScript) && text(line).is_empty() {
        if line < last_line && !text(line + 1).is_empty() {
            line += 1;
        } else {
            while line > first_line && text(line).is_empty() {
                line -= 1;
            }
        }
    }
    if text(line).is_empty() {
        return None;
    }
    // Each JSDoc tag begins a paragraph, including continuation
    // lines up to the next tag.
    let tag = |l| jsdoc && t.char_at(text(l).start) == Some('@');
    let mut first = line;
    while first > first_line && !tag(first) && !text(first - 1).is_empty() {
        first -= 1;
    }
    let mut last = line;
    while last < last_line && !tag(last + 1) && !text(last + 1).is_empty() {
        last += 1;
    }
    let mut texts: Vec<Range<usize>> = (first..=last).map(text).collect();
    let prefix = |l: usize| t.slice_string(t.line_start(l)..text(l).start);
    let rest_prefix = if last > first {
        prefix(first + 1)
    } else if let Some(l) = (first_line + 1..=last_line).find(|&l| {
        let m = skip_blanks(t, t.line_start(l));
        t.char_at(m) == Some('*') && m < close
    }) {
        let m = skip_blanks(t, t.line_start(l));
        let p = prefix(l);
        if text(l).is_empty() {
            format!("{} ", t.slice_string(t.line_start(l)..m + 1))
        } else {
            p
        }
    } else {
        " ".repeat(texts[0].start - t.line_start(first))
    };
    let mut first_prefix = prefix(first);
    if lang == Lang::CSharp && first == first_line && last > first {
        let opener = first_prefix.trim_end_matches([' ', '\t']).len();
        if first_prefix.len() > opener {
            first_prefix.truncate(opener);
            first_prefix.push(' ');
        }
    }
    // In Java and TypeScript, joining comment lines puts a space
    // after the opener. A long first word may break there too.
    let wrap_opener = matches!(lang, Lang::Java | Lang::TypeScript) && last > first;
    if (delimiters || wrap_opener) && first == first_line {
        texts[0].start = r.start;
        first_prefix = t.slice_string(t.line_start(first)..r.start);
    }
    if delimiters && last == last_line {
        texts.last_mut().unwrap().end = r.end;
    }
    let end = texts.last().unwrap().end;
    let line_end = t.line_end(last);
    Some(Paragraph {
        range: t.line_start(first)..line_end,
        first_prefix,
        rest_prefix,
        // Blanks that end the paragraph go, unless the comment's end
        // follows them on the line.
        suffix: if last == last_line {
            t.slice_string(end..line_end)
        } else {
            String::new()
        },
        texts,
        docstring: None,
    })
}

/// The paragraph of string `r` around point's line: lines with text,
/// separated by blank ones, inside its quotes. Only strings on more than
/// one line are filled, and Python's triple-quoted ones.
fn string(
    st: &noel_syntax::Structure,
    r: &Range<usize>,
    pt: usize,
    lang: Lang,
) -> Option<Paragraph> {
    let t = st.text;
    let raw = t.slice_string(r.clone());
    let lead = raw.find(['"', '\'', '`'])?;
    let q = raw[lead..].chars().next()?;
    let quotes = if raw[lead..].starts_with(&q.to_string().repeat(3)) && raw.len() >= lead + 6 {
        3
    } else {
        1
    };
    let open = r.start + lead + quotes;
    // A string the parser ended without its closing quotes, at the end
    // of the buffer, goes on to its last character, which may be more
    // than a byte.
    let closed = raw.len() >= lead + 2 * quotes && raw.ends_with(&q.to_string().repeat(quotes));
    let (first_line, last_line) = (t.line_of(r.start), t.line_of(t.prev_char_pos(r.end)));
    // Nor past the end of its last line, when the newline is its last
    // character.
    let close = if closed {
        r.end - quotes
    } else {
        r.end.min(t.line_end(last_line))
    };
    let python = lang == Lang::Python;
    if first_line == last_line && !(python && quotes == 3) {
        return None;
    }
    let text = |l: usize| -> Range<usize> {
        let start = if l == first_line {
            open
        } else {
            t.line_start(l)
        };
        let end = if l == last_line { close } else { t.line_end(l) };
        let ts = skip_blanks(t, start).min(end);
        ts..trim_end(t, ts, end)
    };
    // Only an actual closing delimiter can be moved. A missing
    // delimiter can leave the last bytes inside a Unicode character.
    let doc = python && closed && first_line < last_line && st.docstring(r.start);
    let line = t.line_of(pt).clamp(first_line, last_line);
    if text(line).is_empty() {
        if !doc {
            return None;
        }
        let bol = t.line_start(line);
        return Some(Paragraph {
            range: bol..bol,
            texts: Vec::new(),
            first_prefix: String::new(),
            rest_prefix: String::new(),
            suffix: String::new(),
            docstring: Some((
                r.clone(),
                quotes,
                t.slice_string(t.line_start(first_line)..r.start),
            )),
        });
    }
    let mut first = line;
    while first > first_line && !text(first - 1).is_empty() {
        first -= 1;
    }
    let mut last = line;
    while last < last_line && !text(last + 1).is_empty() {
        last += 1;
    }
    let texts: Vec<Range<usize>> = (first..=last).map(text).collect();
    let indent_of = |l: usize| {
        let bol = t.line_start(l);
        t.slice_string(bol..skip_blanks(t, bol))
    };
    let rest_prefix = if last > first {
        t.slice_string(t.line_start(first + 1)..texts[1].start)
    } else {
        indent_of(first)
    };
    let end = texts.last().unwrap().end;
    let line_end = t.line_end(last);
    let docstring = doc.then(|| (r.clone(), quotes, indent_of(first_line)));
    Some(Paragraph {
        range: t.line_start(first)..line_end,
        first_prefix: t.slice_string(t.line_start(first)..texts[0].start),
        rest_prefix,
        suffix: t.slice_string(end..line_end),
        texts,
        docstring,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Emacs can indent the next function and its entire body to
    // the unclosed string's margin. As in Python region indentation,
    // preserve the meaning of statements outside the edited paragraph.
    #[test]
    fn filling_unclosed_python_string_preserves_the_next_function() {
        let tail = "def other():\n    if x:\n        return x\n    return 0\n";
        let source = format!("def labels():\n    d = [\n        \"unfinished\n    ]\n\n{tail}");
        let mut h = crate::testing::Harness::new().file("a.py", &source);
        h.type_keys("C-n C-n C-e M-q");
        assert_eq!(
            h.text(),
            format!("def labels():\n    d = [ \"unfinished ]\n    \n{tail}")
        );
        h.type_keys("C-/");
        assert_eq!(h.text(), source);
    }

    // The oracle records point but can't see noel's change log.
    #[test]
    fn refilling_unchanged_text_has_an_undo_step_without_edits() {
        let mut h = crate::testing::Harness::new()
            .set("fill-column", "7")
            .file("a.txt", "abc def\nghi jkl\nxyz\n");
        let tick = h.ed.cur().text.tick();
        h.type_keys("M-q C-/");
        assert_eq!(h.point(), 7);
        h.type_keys("C-?");
        assert_eq!(h.point(), 16);
        assert_eq!(h.ed.cur().text.tick(), tick);
        assert!(!h.ed.cur().is_modified());
    }

    // A parser can include the last newline in an unfinished string.
    // Exercise that range directly. The original broken Terraform
    // header is code to the major mode (fuzz-bhc-hcl-terraform-broken-header).
    #[test]
    fn a_string_that_ends_with_its_newline_is_filled() {
        let src = "\"first line\nsecond line\n";
        let mut h = crate::testing::Harness::new().file("a.tf", src);
        let paragraph = string(&h.ed.structure(), &(0..src.len()), 1, Lang::Terraform).unwrap();
        refill(&mut h.ed, paragraph).unwrap();
        assert_eq!(h.text(), "\"first line second line\n");
    }

    /// Outside lists, Markdown uses the same adaptive fill prefix
    /// as text mode, including punctuation attached to the first word.
    #[test]
    fn markdown_emphasis_uses_text_prefixes() {
        for src in [
            "*Note*: the quick brown fox jumps over the lazy dog and runs off again.\n",
            "*One* is the first of them all.\n*Two* comes after it, and then the quick brown fox jumps over the dog.\n",
        ] {
            let fill = |name: &str| {
                let mut h = crate::testing::Harness::new().file(name, src);
                h.type_keys("M-q");
                h.text()
            };
            assert_eq!(fill("a.md"), fill("a.txt"));
        }
    }

    #[test]
    fn fills() {
        assert_eq!(fill_text("a b c d", 3, true), "a b\nc d");
        assert_eq!(fill_text("One.  Two", 20, true), "One.  Two");
        assert_eq!(fill_text("One.\nTwo", 20, true), "One.  Two");
        // One space after a period isn't a sentence end, so no line ends
        // there: the word with the period goes to the next line too,
        assert_eq!(fill_text("e.g. this", 20, true), "e.g. this");
        assert_eq!(fill_text("aa bb cc. dd", 9, true), "aa bb\ncc. dd");
        // unless it is the line's first word. A sentence's end may end
        // a line, and so may any period where one space ends a sentence.
        assert_eq!(fill_text("aa. bb. cc", 6, true), "aa. bb. cc");
        assert_eq!(fill_text("aa bb cc.  dd", 9, true), "aa bb cc.\ndd");
        assert_eq!(fill_text("aa bb cc. dd", 9, false), "aa bb cc.\ndd");
        assert_eq!(fill_text("  x y", 4, true), "  x\n  y");
        // Later lines take the second line's prefix.
        assert_eq!(fill_text("  a b\nc d", 4, true), "  a\nb c\nd");
        assert_eq!(fill_text("- a b c\n  d", 6, true), "- a b\n  c d");
        assert_eq!(fill_text("> a b\n> c", 5, true), "> a b\n> c");
        // One line: its prefix as blanks.
        assert_eq!(fill_text("- a b c", 5, true), "- a b\n  c");
    }
}
