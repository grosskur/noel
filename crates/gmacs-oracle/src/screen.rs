//! Screens as the terminal oracle records them (design §24.5).
//!
//! `NAME.expected.txt` holds the screen after the case's last key:
//!
//! ```text
//! hello
//!
//! -UU-:----  t.txt          All (1,0)      (Text) <time> -------------------
//!
//! --- cursor 0 0
//! --- attrs
//! 2 0-79 fg=16 bg=250
//! ```
//!
//! - One line per screen row, exactly as many as the terminal has rows,
//!   with trailing spaces removed and a wide character written once. This
//!   is what `Grid::to_text()` produces, and what [`screen_text`] makes from
//!   a list of rows. The clock and load average are masked by
//!   [`mask_screen`].
//! - `--- cursor COL ROW`: the cursor position, 0-based.
//! - `--- attrs`: one line `ROW START-END ATTRS` per run of cells (columns
//!   `START` to `END` inclusive, 0-based, counting both cells of a wide
//!   character) whose attributes are not the terminal's defaults. `ATTRS`
//!   are space-separated: `fg=N` and `bg=N` for xterm palette indexes
//!   (`fg=#rrggbb` for 24-bit colors), then any of `bold`, `dim`,
//!   `italic`, `underline`, `inverse`.

use std::fmt;

/// A run of cells on one row with the same non-default attributes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttrRun {
    pub row: u16,
    pub start: u16,
    /// Inclusive.
    pub end: u16,
    pub attrs: String,
}

/// A parsed `NAME.expected.txt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TtyExpected {
    /// The masked screen text, one line per row, each ending in `\n`.
    pub screen: String,
    /// `(col, row)`, 0-based.
    pub cursor: (u16, u16),
    pub attrs: Vec<AttrRun>,
}

impl TtyExpected {
    pub fn parse(src: &str) -> Result<TtyExpected, String> {
        let mut lines = src.lines().enumerate();
        let mut screen = String::new();
        let mut cursor = None;
        for (_, line) in lines.by_ref() {
            if let Some(rest) = line.strip_prefix("--- cursor ") {
                let parsed = rest
                    .split_once(' ')
                    .and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)));
                cursor = Some(parsed.ok_or_else(|| format!("bad cursor line {line:?}"))?);
                break;
            }
            screen.push_str(line);
            screen.push('\n');
        }
        let cursor = cursor.ok_or("no `--- cursor` line")?;
        let mut attrs = Vec::new();
        let mut in_attrs = false;
        for (i, line) in lines {
            let bad = || format!("line {}: bad attrs line {line:?}", i + 1);
            if line == "--- attrs" {
                in_attrs = true;
                continue;
            }
            if !in_attrs {
                if line.trim().is_empty() {
                    continue;
                }
                return Err(format!("line {}: unexpected {line:?}", i + 1));
            }
            let mut parts = line.splitn(3, ' ');
            let row = parts.next().and_then(|r| r.parse().ok()).ok_or_else(bad)?;
            let (start, end) = parts
                .next()
                .and_then(|r| r.split_once('-'))
                .and_then(|(s, e)| Some((s.parse().ok()?, e.parse().ok()?)))
                .ok_or_else(bad)?;
            let a = parts.next().unwrap_or("").to_string();
            if a.is_empty() {
                return Err(bad());
            }
            attrs.push(AttrRun {
                row,
                start,
                end,
                attrs: a,
            });
        }
        Ok(TtyExpected {
            screen,
            cursor,
            attrs,
        })
    }

    /// The screen's rows.
    pub fn rows(&self) -> impl Iterator<Item = &str> {
        self.screen.lines()
    }
}

impl fmt::Display for TtyExpected {
    /// The `NAME.expected.txt` format.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.screen)?;
        writeln!(f, "--- cursor {} {}", self.cursor.0, self.cursor.1)?;
        if !self.attrs.is_empty() {
            writeln!(f, "--- attrs")?;
            for r in &self.attrs {
                writeln!(f, "{} {}-{} {}", r.row, r.start, r.end, r.attrs)?;
            }
        }
        Ok(())
    }
}

/// Joins screen rows into the expected-file form: each row with trailing
/// whitespace removed, followed by `\n`. This matches `Grid::to_text()`.
pub fn screen_text(rows: &[String]) -> String {
    let mut out = String::new();
    for r in rows {
        out.push_str(r.trim_end());
        out.push('\n');
    }
    out
}

/// What [`mask_screen`] puts in place of the clock and load average.
pub const TIME_MASK: &str = "<time>";

/// Masks the clock and 1-minute load average that `display-time-mode`
/// shows in every mode line (`... (Text) 6:33PM 0.93 -------`), so screens
/// recorded at different times compare equal. The load average is absent
/// when it's low.
///
/// The masked span starts at the clock, which follows the major mode's
/// closing parenthesis and a space, and runs through the load average and
/// the dashes after it. A window that is too narrow may cut the span
/// anywhere, so a prefix of it also counts if the window ends right after
/// it.
///
/// - If the span reaches the end of the row, it and everything after it
///   become [`TIME_MASK`].
/// - If it ends at a `|` window divider (a mode line of a window with a
///   neighbor to its right), it becomes [`TIME_MASK`], a space and dashes,
///   cut to the span's length, so the divider and the next window's mode
///   line stay in place.
///
/// The clock's width varies (`9:59AM`, `10:00AM`), and so does the load
/// average's (`0.93`, `12.05`), but the span always ends at the window's
/// edge, so in both cases the result doesn't depend on the time.
///
/// The times and durations in `*compilation*`'s header and footer
/// (`Compilation started at Mon Oct 26 10:00:00`, `, duration 0.05 s`)
/// become `<time>` and `<duration>`.
pub fn mask_screen(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (row, nl) = match line.strip_suffix('\n') {
            Some(r) => (r, "\n"),
            None => (line, ""),
        };
        let row = mask_compilation_times(row);
        mask_row(&row, &mut out);
        out.push_str(nl);
    }
    out
}

/// Masks `at Www Mmm dd hh:mm:ss` and `, duration N s` on a line that
/// starts with `Compilation `.
fn mask_compilation_times(row: &str) -> String {
    if !row.starts_with("Compilation ") {
        return row.to_string();
    }
    let mut out = String::new();
    let mut rest = row;
    while let Some(i) = rest.find(" at ") {
        out.push_str(&rest[..i + 4]);
        let tail = &rest[i + 4..];
        let b = tail.as_bytes();
        let stamp = b.len() >= 19
            && b[3] == b' '
            && b[7] == b' '
            && b[13] == b':'
            && b[16] == b':'
            && tail.is_char_boundary(19);
        if stamp {
            out.push_str("<time>");
            rest = &tail[19..];
        } else {
            rest = tail;
        }
    }
    out.push_str(rest);
    if let Some(i) = out.find(", duration ") {
        let after = &out[i + ", duration ".len()..];
        let end = after.find(" s").map_or(after.len(), |j| j + 2);
        out = format!("{}, duration <duration>{}", &out[..i], &after[end..]);
    }
    out
}

fn mask_row(row: &str, out: &mut String) {
    let chars: Vec<char> = row.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if i >= 2
            && chars[i - 2] == ')'
            && chars[i - 1] == ' '
            && let Some(len) = time_span(&chars[i..])
        {
            if i + len == chars.len() {
                out.push_str(TIME_MASK);
            } else {
                let fill = TIME_MASK.chars().chain([' ']).chain(std::iter::repeat('-'));
                out.extend(fill.take(len));
            }
            i += len;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
}

/// The length of the `TIME LOAD -----` span at the start of `s`, or of a
/// prefix of it that ends at the end of `s` or at a `|`.
fn time_span(s: &[char]) -> Option<usize> {
    let c = |j: usize| s.get(j).copied();
    let digit = |j: usize| c(j).is_some_and(|ch| ch.is_ascii_digit());
    // A cut-off span only counts at the window's edge.
    let cut = |j: usize| matches!(c(j), None | Some('|')).then_some(j);
    let mut j = 0;
    if !digit(j) {
        return None;
    }
    j += 1;
    if digit(j) {
        j += 1;
    }
    for want in [':', '#', '#', 'A', 'M'] {
        let ok = match want {
            '#' => digit(j),
            'A' => matches!(c(j), Some('A' | 'P')),
            _ => c(j) == Some(want),
        };
        if !ok {
            return cut(j);
        }
        j += 1;
    }
    // The load average is missing while it's below
    // `display-time-load-average-threshold`.
    if c(j) == Some(' ') && (digit(j + 1) || cut(j + 1).is_some()) {
        j += 1;
        while digit(j) {
            j += 1;
        }
        for want in ['.', '#', '#'] {
            let ok = if want == '#' {
                digit(j)
            } else {
                c(j) == Some(want)
            };
            if !ok {
                return cut(j);
            }
            j += 1;
        }
    }
    if c(j) == Some(' ') {
        j += 1;
        while c(j) == Some('-') {
            j += 1;
        }
    }
    // The dashes run to the window's edge.
    cut(j)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ML: &str = "-UU-:---  F1  t.txt          All   (1,0)      (Text) ";

    #[test]
    fn masks_time_and_load() {
        for time in [
            "6:33PM 0.93 -------",
            "12:33PM 0.93 ------",
            "9:05AM 10.25 -----",
            "8:43AM ------------",
        ] {
            assert_eq!(
                mask_screen(&format!("{ML}{time}\n")),
                format!("{ML}<time>\n")
            );
        }
        // Trailing spaces were trimmed: the load average reached the edge.
        assert_eq!(
            mask_screen(&format!("{ML}12:33PM 10.93")),
            format!("{ML}<time>")
        );
    }

    #[test]
    fn keeps_dividers_in_place() {
        let right = "|-UUU:---  F1  b.txt    All";
        for time in [
            "6:33PM 0.93 ---",
            "12:33PM 0.93 --",
            "12:33PM 10.93 -",
            "6:33PM --------",
        ] {
            assert_eq!(
                mask_screen(&format!("{ML}{time}{right}")),
                format!("{ML}<time> --------{right}")
            );
        }
        // Cut off by the window's edge.
        for time in ["6:3", "12:"] {
            assert_eq!(
                mask_screen(&format!("{ML}{time}{right}")),
                format!("{ML}<ti{right}")
            );
        }
        for time in ["6:33PM 0.", "12:33PM 0"] {
            assert_eq!(
                mask_screen(&format!("{ML}{time}\n")),
                format!("{ML}<time>\n")
            );
        }
    }

    #[test]
    fn masks_compilation_times() {
        assert_eq!(
            mask_screen("Compilation started at Mon Oct 26 10:00:00\n"),
            "Compilation started at <time>\n"
        );
        assert_eq!(
            mask_screen("Compilation finished at Mon Oct 26 10:00:00, duration 12.5 s\n"),
            "Compilation finished at <time>, duration <duration>\n"
        );
        assert_eq!(
            mask_screen("a.c at Mon Oct 26 10:00:00\n"),
            "a.c at Mon Oct 26 10:00:00\n"
        );
    }

    #[test]
    fn leaves_other_text_alone() {
        for s in [
            "(see note) 12 apples\n",
            "f(x) 10:30 meeting\n",
            "f(x) 10:30AM meeting\n",
            "f(x) 10:30AM 0.93 meeting\n",
            "(1,0) 12:30PM\n",
            "no parens 6:33PM 0.93 ---\n",
        ] {
            let want = if s.starts_with("(1,0)") {
                "(1,0) <time>\n"
            } else {
                s
            };
            assert_eq!(mask_screen(s), want, "{s}");
        }
    }

    #[test]
    fn parses_and_prints_expected() {
        let src = "hello\n\n-UU-:---  F1  t.txt  (Text) <time>\n\n--- cursor 3 0\n--- attrs\n2 0-79 fg=0 bg=250\n2 14-25 fg=0 bg=250 bold\n";
        let e = TtyExpected::parse(src).unwrap();
        assert_eq!(e.screen, "hello\n\n-UU-:---  F1  t.txt  (Text) <time>\n\n");
        assert_eq!(e.cursor, (3, 0));
        assert_eq!(e.attrs.len(), 2);
        assert_eq!(e.attrs[1].start, 14);
        assert_eq!(e.attrs[1].attrs, "fg=0 bg=250 bold");
        assert_eq!(e.rows().count(), 4);
        assert_eq!(e.to_string(), src);
        assert!(TtyExpected::parse("a\nb\n").is_err());
        assert!(TtyExpected::parse("a\n--- cursor x 1\n").is_err());
    }

    #[test]
    fn screen_text_trims_rows() {
        let rows = vec!["ab  ".to_string(), String::new(), " c".to_string()];
        assert_eq!(screen_text(&rows), "ab\n\n c\n");
    }
}
