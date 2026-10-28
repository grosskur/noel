//! Commands on the lines of the region, as Emacs's sort.el has them:
//! `sort-lines`, `sort-fields`, `sort-numeric-fields`, `reverse-region`
//! and `delete-duplicate-lines`.

use std::collections::HashSet;

use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;

pub fn commands() -> Vec<CommandSpec> {
    let n = CmdFlags::NONE;
    vec![
        cmd!(
            "sort-lines",
            sort_lines,
            n,
            "REVERSE BEG END",
            "Sort the lines in the region alphabetically, by character code.\nWith a prefix argument, sort in reverse order. Lines that compare equal\nkeep their order."
        ),
        cmd!(
            "sort-fields",
            sort_fields,
            n,
            "FIELD BEG END",
            "Sort lines in region lexicographically by the ARGth field of each line.\nFields are separated by whitespace and numbered from 1 up.\nWith a negative arg, sorts by the ARGth field counted from the right."
        ),
        cmd!(
            "sort-numeric-fields",
            sort_numeric_fields,
            n,
            "FIELD BEG END",
            "Sort lines in region numerically by the ARGth field of each line.\nFields are separated by whitespace and numbered from 1 up.\nSpecified field must contain a number in each line of the region,\nwhich may begin with \"0x\" or \"0\" for hexadecimal and octal values.\nWith a negative arg, sorts by the ARGth field counted from the right."
        ),
        cmd!(
            "reverse-region",
            reverse_region,
            n,
            "BEG END",
            "Reverse the order of the lines in the region.\nOnly whole lines are reversed: a partial first or last line stays put."
        ),
        cmd!(
            "delete-duplicate-lines",
            delete_duplicate_lines,
            CmdFlags::CHANGES,
            "BEG END &optional REVERSE ADJACENT KEEP-BLANKS INTERACTIVE",
            "Delete all but the first copy of each line in the region.\nWith \\[universal-argument], keep the last copy instead; with two, delete only\nadjacent copies; with three, keep repeated blank lines."
        ),
    ]
}

/// The position of the start of the line after the one at `pos`, or the
/// end of the text (`forward-line`).
fn next_line(t: &gmacs_text::Text, pos: usize) -> usize {
    let e = t.eol(pos);
    if e < t.len() { e + 1 } else { e }
}

pub fn sort_lines(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let r = ed.region_or_error()?;
    if r.is_empty() {
        return Ok(());
    }
    ed.barf_if_read_only()?;
    // The region is taken as it is: a partial first or last line is a
    // line of its own. Each line is a record; the newlines between them
    // stay where they are.
    let t = &ed.cur().text;
    let mut lines = Vec::new();
    let mut pos = r.start;
    while pos < r.end {
        let e = t.eol(pos).min(r.end);
        lines.push(t.slice_string(pos..e));
        pos = if e < r.end { e + 1 } else { e };
    }
    let mut sorted = lines.clone();
    // A stable sort by character code; reversed, equal lines still keep
    // their order.
    if arg.is_none() {
        sorted.sort();
    } else {
        sorted.sort_by(|a, b| b.cmp(a));
    }
    let mut new = sorted.join("\n");
    if t.slice_string(r.start..r.end).ends_with('\n') {
        new.push('\n');
    }
    // Emacs replaces the text even when the order doesn't change, but then
    // leaves an unmodified buffer unmodified.
    let unchanged = sorted == lines;
    let was_modified = ed.cur().text.is_modified();
    ed.replace(r, &new)?;
    if unchanged && !was_modified {
        ed.cur_mut().text.set_modified(false);
    }
    Ok(())
}

pub fn reverse_region(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let r = ed.region_or_error()?;
    let t = &ed.cur().text;
    // Whole lines only: the first starts at or after the region's start,
    // and the last ends at or before its end. A region ending at the start
    // of an empty line leaves that line out.
    let beg = if t.bol(r.start) == r.start {
        r.start
    } else {
        next_line(t, r.start)
    };
    let end = if t.eol(r.end) == r.end && t.bol(r.end) != r.end {
        r.end
    } else {
        // The end of the line before, or of the first line.
        t.eol(t.bol(r.end).saturating_sub(1))
    };
    if end <= beg {
        return Err(CmdError::user("There are no full lines in the region"));
    }
    let text = t.slice_string(beg..end);
    let new: Vec<&str> = text.split('\n').rev().collect();
    ed.replace(beg..end, &new.join("\n"))
}

pub fn delete_duplicate_lines(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let r = ed.region_or_error()?;
    let reverse = arg == PrefixArg::Raw(4);
    let adjacent = arg == PrefixArg::Raw(16);
    let keep_blanks = arg == PrefixArg::Raw(64);
    // Backward from a region ending at the start of the buffer, Emacs's
    // step back onto the line before fails.
    if reverse && r.end == 0 {
        return Err(CmdError::user("Beginning of buffer"));
    }
    let b = ed.cur_mut();
    let beg = b
        .text
        .add_marker(r.start, gmacs_text::Insertion::StayBefore);
    let end = b.text.add_marker(r.end, gmacs_text::Insertion::StayBefore);
    let mut seen = HashSet::new();
    let mut prev: Option<String> = None;
    let mut count = 0;
    let result = (|| -> CmdResult {
        let t = &ed.cur().text;
        // Backward, the walk starts on the line before the region's end
        // if that's at the start of a line, and ends after the line where
        // the region starts.
        let mut pos = if reverse {
            let e = t.marker_pos(end);
            if t.bol(e) == e { e - 1 } else { e }
        } else {
            t.marker_pos(beg)
        };
        loop {
            let t = &ed.cur().text;
            let last = if reverse {
                pos <= t.marker_pos(beg) || pos == 0
            } else {
                if pos >= t.marker_pos(end) || pos >= t.len() {
                    break;
                }
                false
            };
            let bol = t.bol(pos);
            let line = t.slice_string(bol..t.eol(pos));
            let duplicate = if keep_blanks && line.is_empty() {
                None
            } else if adjacent {
                Some(prev.as_ref() == Some(&line))
            } else {
                Some(seen.contains(&line))
            };
            match duplicate {
                Some(true) => {
                    let next = next_line(t, pos);
                    ed.delete_region(bol..next)?;
                    count += 1;
                    if reverse {
                        pos = ed.cur().text.bol(bol.saturating_sub(1));
                    } else {
                        pos = bol;
                    }
                }
                found => {
                    if found.is_some() {
                        if adjacent {
                            prev = Some(line);
                        } else {
                            seen.insert(line);
                        }
                    }
                    pos = if reverse {
                        t.bol(bol.saturating_sub(1))
                    } else {
                        next_line(t, pos)
                    };
                }
            }
            if last {
                break;
            }
        }
        Ok(())
    })();
    let b = ed.cur_mut();
    b.text.remove_marker(beg);
    b.text.remove_marker(end);
    result?;
    ed.message(format!(
        "Deleted {count} {}duplicate line{}{}",
        if adjacent { "adjacent " } else { "" },
        if count == 1 { "" } else { "s" },
        if reverse { " backward" } else { "" }
    ));
    Ok(())
}

pub fn sort_fields(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    sort_by_field(ed, arg.count(), false)
}

pub fn sort_numeric_fields(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    sort_by_field(ed, arg.count(), true)
}

/// A field's number, as `string-to-number` reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Number {
    Int(i128),
    Float(f64),
}

impl Number {
    fn value(self) -> f64 {
        match self {
            Number::Int(n) => n as f64,
            Number::Float(f) => f,
        }
    }

    /// `<` on numbers, an integer and a float compared by value.
    fn less(self, other: Number) -> bool {
        match (self, other) {
            (Number::Int(a), Number::Int(b)) => a < b,
            (a, b) => a.value() < b.value(),
        }
    }
}

/// A line's sort key: its field's text, or the field's number.
enum Key<'a> {
    Text(&'a str),
    Number(Number),
}

impl Key<'_> {
    /// `string<` on texts, by character code, or `<` on numbers.
    fn cmp(&self, other: &Key) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        match (self, other) {
            (Key::Text(a), Key::Text(b)) => a.cmp(b),
            (Key::Number(a), Key::Number(b)) if a.less(*b) => Less,
            (Key::Number(a), Key::Number(b)) if b.less(*a) => Greater,
            _ => Equal,
        }
    }
}

/// `sort-fields-1`: sorts the lines of the region, taken as it is, by
/// field `field` of each (1 if 0), its text or with `numeric` its number.
/// The sort is stable, and a buffer left as it was stays unmodified.
fn sort_by_field(ed: &mut Editor, field: i64, numeric: bool) -> CmdResult {
    let r = ed.region_or_error()?;
    let field = if field == 0 { 1 } else { field };
    let t = &ed.cur().text;
    let region = t.slice_string(r.clone());
    // The records: each line, the last perhaps without its newline.
    let lines: Vec<&str> = region
        .split_inclusive('\n')
        .map(|l| l.trim_end_matches('\n'))
        .collect();
    let mut keys = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let key = if numeric {
            Key::Number(numeric_key(line, field)?)
        } else {
            Key::Text(field_text(line, field)?)
        };
        keys.push((i, key));
    }
    if keys.is_empty() {
        return Ok(());
    }
    keys.sort_by(|(_, a), (_, b)| a.cmp(b));
    let sorted: Vec<&str> = keys.iter().map(|&(i, _)| lines[i]).collect();
    let mut new = sorted.join("\n");
    if region.ends_with('\n') {
        new.push('\n');
    }
    let unchanged = new == region;
    let was_modified = ed.cur().text.is_modified();
    ed.replace(r.clone(), &new)?;
    if unchanged && !was_modified {
        ed.cur_mut().text.set_modified(false);
    }
    // `sort-subr`'s progress messages, for a big region.
    if ed.cur().text.char_index(r.end) - ed.cur().text.char_index(r.start) > 50000 {
        ed.message("Reordering buffer... Done");
    }
    Ok(())
}

/// Where field `n` of `line` starts (`sort-skip-fields`): after `n - 1`
/// fields and the blank space after them, or for a negative `n`, counted
/// from the end. An error for a line with too few.
fn field_start(line: &str, n: i64) -> Result<usize, CmdError> {
    let blank = |c: char| c == ' ' || c == '\t';
    let too_few = || CmdError::user(format!("Line has too few fields: {line}"));
    let mut pos = 0;
    if n > 0 {
        for _ in 1..n {
            pos += line[pos..].len() - line[pos..].trim_start_matches(blank).len();
            pos += line[pos..].find(blank).unwrap_or(line.len() - pos);
        }
        pos += line[pos..].len() - line[pos..].trim_start_matches(blank).len();
        if pos == line.len() {
            return Err(too_few());
        }
        Ok(pos)
    } else {
        let mut end = line.len();
        for _ in 1..-n {
            end = line[..end].trim_end_matches(blank).len();
            end = line[..end].rfind(blank).map_or(0, |i| i + 1);
        }
        end = line[..end].trim_end_matches(blank).len();
        if end == 0 {
            return Err(too_few());
        }
        Ok(line[..end].rfind(blank).map_or(0, |i| i + 1))
    }
}

/// Field `n` of `line`: from its start up to blank space.
fn field_text(line: &str, n: i64) -> Result<&str, CmdError> {
    let start = field_start(line, n)?;
    let rest = &line[start..];
    Ok(&rest[..rest.find([' ', '\t']).unwrap_or(rest.len())])
}

/// The number in field `n` of `line`, 0 for a blank line: hexadecimal
/// after `0x`, octal after a `0` and an octal digit, else decimal, as
/// `string-to-number` reads it up to blank space.
fn numeric_key(line: &str, n: i64) -> Result<Number, CmdError> {
    if line.trim_matches([' ', '\t']).is_empty() {
        return Ok(Number::Int(0));
    }
    let mut text = field_text(line, n)?;
    let lower = text.to_ascii_lowercase();
    let mut base = 10;
    if lower.starts_with("0x") && lower[2..].starts_with(|c: char| c.is_ascii_hexdigit()) {
        text = &text[2..];
        base = 16;
    } else if lower.starts_with('0') && lower[1..].starts_with(|c: char| ('0'..='7').contains(&c)) {
        text = &text[1..];
        base = 8;
    }
    Ok(string_to_number(text, base))
}

/// `string-to-number`: the number `s` starts with, after blank space and
/// a sign, or 0. In base 10 a fraction or exponent makes it a float.
fn string_to_number(s: &str, base: u32) -> Number {
    let s = s.trim_start_matches([' ', '\t', '\n', '\r', '\x0c']);
    let (neg, s) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let digits = |s: &str, base: u32| s.chars().take_while(|c| c.is_digit(base)).count();
    if base == 10 {
        let int = digits(s, 10);
        let rest = &s[int..];
        let dot = rest.starts_with('.');
        let frac = rest.strip_prefix('.').map_or(0, |r| digits(r, 10));
        let mut len = int;
        let mut float = false;
        if frac > 0 {
            len += 1 + frac;
            float = true;
        } else if dot && int > 0 && rest[1..].starts_with(['e', 'E']) {
            // `1.e3`: the dot goes with an exponent after it.
            len += 1;
        }
        if int + frac > 0 {
            let after = &s[len..];
            if let Some(e) = after.strip_prefix(['e', 'E']) {
                let signed = e.strip_prefix(['+', '-']).unwrap_or(e);
                let exp = digits(signed, 10);
                if exp > 0 {
                    len += 1 + (e.len() - signed.len()) + exp;
                    float = true;
                }
            }
        }
        if float {
            let v: f64 = s[..len].parse().unwrap_or(0.0);
            return Number::Float(if neg { -v } else { v });
        }
        // Past an i128, as a bignum would be, the float nearest it.
        return match s[..int].parse::<i128>() {
            Ok(v) => Number::Int(if neg { -v } else { v }),
            Err(_) => {
                let v: f64 = s[..int].parse().unwrap_or(0.0);
                Number::Float(if neg { -v } else { v })
            }
        };
    }
    let n = digits(s, base);
    let v = i128::from_str_radix(&s[..n], base).unwrap_or(0);
    Number::Int(if neg { -v } else { v })
}
