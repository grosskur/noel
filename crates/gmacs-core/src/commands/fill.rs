//! Filling text (`M-q`). Phase 5 adds comment-aware filling; this fills
//! plain text paragraphs.

use crate::cmd;
use crate::command::{CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::commands::motion::forward_paragraph;
use crate::editor::Editor;
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    vec![cmd!(
        "fill-paragraph",
        fill_paragraph,
        CmdFlags::CHANGES,
        "&optional JUSTIFY REGION",
        "Fill the paragraph at or after point to `fill-column'.\nWords are rejoined into lines no longer than `fill-column', keeping\nthe first line's indentation."
    )]
}

/// Refills `text` (one paragraph, without its final newline) to `width`
/// columns, keeping two spaces after sentence ends when
/// `sentence-end-double-space` is on.
pub fn fill_text(text: &str, width: usize, double_space: bool) -> String {
    let indent: String = text
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out = String::new();
    let mut line = indent.clone();
    let mut line_has_word = false;
    let mut prev_end_sentence = false;
    for w in words {
        let sep = if !line_has_word {
            ""
        } else if prev_end_sentence && double_space {
            "  "
        } else {
            " "
        };
        let candidate_len = unicode_width::UnicodeWidthStr::width(line.as_str())
            + sep.len()
            + unicode_width::UnicodeWidthStr::width(w);
        if line_has_word && candidate_len > width {
            out.push_str(&line);
            out.push('\n');
            line = indent.clone();
            line.push_str(w);
        } else {
            line.push_str(sep);
            line.push_str(w);
        }
        line_has_word = true;
        prev_end_sentence = w.ends_with(['.', '?', '!']);
    }
    out.push_str(&line);
    out
}

pub fn fill_paragraph(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let pt = ed.point();
    let t = &ed.cur().text;
    // The paragraph at or after point.
    let end = forward_paragraph(t, pt, 1);
    let start = forward_paragraph(t, end, -1);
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
    let old = t.slice_string(s..e);
    let width = ed.get::<s::FillColumn>().max(1) as usize;
    let new = fill_text(&old, width, ed.get::<s::SentenceEndDoubleSpace>());
    if new != old {
        let offset = pt.saturating_sub(s).min(new.len());
        ed.replace(s..e, &new)?;
        let p = (s + offset).min(s + new.len());
        let mut p = p;
        while !ed.cur().text.is_valid_pos(p) {
            p -= 1;
        }
        ed.set_point(if pt >= e { s + new.len() } else { p });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills() {
        assert_eq!(fill_text("a b c d", 3, true), "a b\nc d");
        assert_eq!(fill_text("One. Two", 20, true), "One.  Two");
        assert_eq!(fill_text("  x y", 4, true), "  x\n  y");
    }
}
