//! Colors in compilation output (design §18): SGR escape sequences become
//! faces, and other escape sequences are removed.
//!
//! [`SgrFilter`] works on output as it arrives, in chunks that can split
//! an escape sequence, and keeps the attributes from one chunk and line to
//! the next. SGR sequences are read the way the oracle Emacs's `ansi-color` reads
//! them in `ansi-color-compilation-filter`: the same codes set and clear
//! the same attributes, and the colors are those of its `ansi-color-*`
//! faces. Emacs doesn't use that filter in compilation buffers unless
//! `compilation-filter-hook` names it, and it leaves escape sequences other
//! than `ESC [`...`]` in the text; noel always filters, and removes those
//! too. `tests/compile/sgr.jsonl` checks this against Emacs.

use std::ops::Range;

use smallvec::SmallVec;

use crate::color::{Rgb, xterm_palette};
use crate::face::{Face, Faces};

const ESC: u8 = 0x1b;

/// A color set by an SGR sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SgrColor {
    /// One of the 16 standard colors, 0 to 7 normal and 8 to 15 bright, as
    /// `ESC[31m` and `ESC[91m` set them, which shows as the color of an
    /// `ansi-color-*` face.
    Standard(u8),
    /// A color from the 256-color palette above the standard ones,
    /// `ESC[38;5;Nm`.
    Indexed(u8),
    /// `ESC[38;2;R;G;Bm`.
    Rgb(u8, u8, u8),
}

/// The faces whose colors the 16 standard colors show as: foreground for
/// `ESC[3Xm`, background for `ESC[4Xm`.
const COLOR_FACES: [&str; 16] = [
    "ansi-color-black",
    "ansi-color-red",
    "ansi-color-green",
    "ansi-color-yellow",
    "ansi-color-blue",
    "ansi-color-magenta",
    "ansi-color-cyan",
    "ansi-color-white",
    "ansi-color-bright-black",
    "ansi-color-bright-red",
    "ansi-color-bright-green",
    "ansi-color-bright-yellow",
    "ansi-color-bright-blue",
    "ansi-color-bright-magenta",
    "ansi-color-bright-cyan",
    "ansi-color-bright-white",
];

/// The faces of SGR codes 1 to 7, by code.
const BASIC_FACES: [&str; 8] = [
    "",
    "ansi-color-bold",
    "ansi-color-faint",
    "ansi-color-italic",
    "ansi-color-underline",
    "ansi-color-slow-blink",
    "ansi-color-fast-blink",
    "ansi-color-inverse",
];

impl SgrColor {
    /// The face whose color a standard color shows as.
    pub fn face(self) -> Option<&'static str> {
        match self {
            SgrColor::Standard(n) => COLOR_FACES.get(n as usize).copied(),
            _ => None,
        }
    }

    /// The color as RGB: a standard color's from its face (its background
    /// for a background color), the others as xterm's palette has them,
    /// which is how Emacs reads them too.
    pub fn rgb(self, faces: &Faces, background: bool) -> Option<Rgb> {
        match self {
            SgrColor::Standard(_) => {
                let f = faces.face(self.face()?);
                if background { f.bg } else { f.fg }
            }
            SgrColor::Indexed(n) => Some(xterm_palette()[n as usize]),
            SgrColor::Rgb(r, g, b) => Some((r, g, b)),
        }
    }
}

/// Text attributes that SGR sequences set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Attrs {
    /// Which of codes 1 to 7 are on: bold, faint, italic, underline, slow
    /// blink, fast blink and inverse, as bit N for code N.
    basic: u8,
    pub fg: Option<SgrColor>,
    pub bg: Option<SgrColor>,
}

impl Attrs {
    pub fn is_empty(&self) -> bool {
        *self == Attrs::default()
    }

    pub fn bold(&self) -> bool {
        self.has(1)
    }

    pub fn italic(&self) -> bool {
        self.has(3)
    }

    pub fn underline(&self) -> bool {
        self.has(4)
    }

    pub fn inverse(&self) -> bool {
        self.has(7)
    }

    fn has(&self, code: u8) -> bool {
        self.basic & (1 << code) != 0
    }

    fn set(&mut self, code: u8, on: bool) {
        if on {
            self.basic |= 1 << code;
        } else {
            self.basic &= !(1 << code);
        }
    }

    /// The faces of the attributes other than colors (`ansi-color-bold`
    /// and the like), in Emacs's order. Emacs puts them before the colors
    /// in the text's face list.
    pub fn basic_faces(&self) -> SmallVec<[&'static str; 4]> {
        (1..8)
            .filter(|&c| self.has(c))
            .map(|c| BASIC_FACES[c as usize])
            .collect()
    }

    /// The face text with these attributes shows.
    pub fn face(&self, faces: &Faces) -> Face {
        let mut f = Face::default();
        // Emacs gives the text a face list of the attribute faces, the
        // background and the foreground, the first taking precedence, so
        // merge from the last.
        if let Some(c) = self.fg {
            f.fg = c.rgb(faces, false);
            if let Some(name) = c.face() {
                f.fg_index = faces.face(name).fg_index;
            }
        }
        if let Some(c) = self.bg {
            f.bg = c.rgb(faces, true);
            if let Some(name) = c.face() {
                f.bg_index = faces.face(name).bg_index;
            }
        }
        for name in self.basic_faces().iter().rev() {
            f = f.merge(&faces.face(name));
        }
        f
    }

    /// Applies an SGR sequence's codes, as Emacs's
    /// `ansi-color--update-face-vec` does: 1 to 7 set an attribute, 21 to
    /// 27 clear some, 30 to 37 and 90 to 97 set the foreground, 40 to 47 and
    /// 100 to 107 the background, 38 and 48 an extended color, 39 and 49
    /// the default, and any other code clears everything.
    fn apply(&mut self, codes: &mut impl Iterator<Item = u64>) {
        while let Some(code) = codes.next() {
            let mut clear = false;
            match code / 10 {
                0 => match code {
                    0 | 8 | 9 => clear = true,
                    c => self.set(c as u8, true),
                },
                2 => match code {
                    20 | 26 | 28 | 29 => clear = true,
                    c => {
                        self.set((c - 20) as u8, false);
                        match c {
                            22 => self.set(1, false),
                            25 => self.set(6, false),
                            _ => {}
                        }
                    }
                },
                q @ (3 | 4 | 9 | 10) => {
                    let fg = q == 3 || q == 9;
                    let cell = match code % 10 {
                        8 => match codes.next() {
                            Some(5) => match codes.next() {
                                Some(n @ 0..=15) => Some(SgrColor::Standard(n as u8)),
                                Some(n @ 16..=255) => Some(SgrColor::Indexed(n as u8)),
                                _ => {
                                    clear = true;
                                    None
                                }
                            },
                            Some(2) => {
                                let rgb = match (codes.next(), codes.next(), codes.next()) {
                                    (Some(r), Some(g), Some(b)) => r
                                        .checked_mul(0x10000)
                                        .and_then(|r| r.checked_add(g.checked_mul(0x100)?))
                                        .and_then(|v| v.checked_add(b))
                                        .filter(|&v| v <= 0xFF_FFFF),
                                    _ => None,
                                };
                                match rgb {
                                    Some(v) => Some(SgrColor::Rgb(
                                        (v >> 16) as u8,
                                        (v >> 8) as u8,
                                        v as u8,
                                    )),
                                    None => {
                                        clear = true;
                                        None
                                    }
                                }
                            }
                            _ => {
                                clear = true;
                                None
                            }
                        },
                        9 => None,
                        r => {
                            let bright = if q == 9 || q == 10 { 8 } else { 0 };
                            Some(SgrColor::Standard(bright + r as u8))
                        }
                    };
                    if fg {
                        self.fg = cell;
                    } else {
                        self.bg = cell;
                    }
                }
                _ => clear = true,
            }
            if clear {
                *self = Attrs::default();
            }
        }
    }
}

/// Output with its escape sequences taken out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filtered {
    pub text: String,
    /// The attributes of runs of `text`, as sorted byte ranges that don't
    /// overlap. Text not in a run has none.
    pub runs: Vec<(Range<usize>, Attrs)>,
}

impl Filtered {
    fn push(&mut self, s: &str, attrs: Attrs) {
        if s.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(s);
        if attrs.is_empty() {
            return;
        }
        match self.runs.last_mut() {
            Some((r, a)) if r.end == start && *a == attrs => r.end = self.text.len(),
            _ => self.runs.push((start..self.text.len(), attrs)),
        }
    }
}

/// Removes escape sequences from output that arrives in chunks, and gives
/// the attributes SGR sequences set to the text between them.
#[derive(Clone, Debug, Default)]
pub struct SgrFilter {
    attrs: Attrs,
    /// The start of an escape sequence that the next chunk may finish.
    pending: String,
}

/// The longest unfinished control string kept for the next chunk; a
/// longer one is dropped.
const MAX_PENDING: usize = 4096;

/// What an escape sequence at the start of some text is.
enum Escape {
    /// A whole sequence of this many bytes; `true` for SGR.
    Done(usize, bool),
    /// The text ends inside a sequence.
    Unfinished,
}

impl SgrFilter {
    pub fn new() -> SgrFilter {
        SgrFilter::default()
    }

    /// The attributes in effect at the end of the output so far.
    pub fn attrs(&self) -> Attrs {
        self.attrs
    }

    /// Filters the next chunk of output. An escape sequence the chunk ends
    /// in is kept back until the next chunk finishes it.
    pub fn push(&mut self, chunk: &str) -> Filtered {
        let input = std::mem::take(&mut self.pending) + chunk;
        let b = input.as_bytes();
        let mut out = Filtered::default();
        let mut i = 0;
        while let Some(e) = b[i..].iter().position(|&c| c == ESC).map(|e| e + i) {
            out.push(&input[i..e], self.attrs);
            match escape(&input[e..]) {
                Escape::Done(n, sgr) => {
                    if sgr {
                        self.attrs.apply(&mut sgr_codes(&b[e..e + n]));
                    }
                    i = e + n;
                }
                Escape::Unfinished if input.len() - e > MAX_PENDING => {
                    i = input.len();
                }
                Escape::Unfinished => {
                    self.pending = input[e..].to_string();
                    return out;
                }
            }
        }
        out.push(&input[i..], self.attrs);
        out
    }

    /// Ends the output. An escape sequence it ended inside stays in the
    /// text unfiltered, as in Emacs.
    pub fn finish(&mut self) -> Filtered {
        let mut out = Filtered::default();
        out.push(&std::mem::take(&mut self.pending), Attrs::default());
        out
    }
}

/// The escape sequence at the start of `s`, which starts with ESC.
fn escape(s: &str) -> Escape {
    let b = s.as_bytes();
    let Some(&kind) = b.get(1) else {
        return Escape::Unfinished;
    };
    match kind {
        // CSI: parameters, intermediates, then a final byte.
        b'[' => {
            let mut j = 2;
            while b.get(j).is_some_and(|c| (0x30..=0x3f).contains(c)) {
                j += 1;
            }
            while b.get(j).is_some_and(|c| (0x20..=0x2f).contains(c)) {
                j += 1;
            }
            match b.get(j) {
                None => Escape::Unfinished,
                Some(&c) if (0x40..=0x7e).contains(&c) => Escape::Done(j + 1, c == b'm'),
                // Not a sequence; drop what there is of it.
                Some(_) => Escape::Done(j, false),
            }
        }
        // OSC, DCS, SOS, PM and APC: a string up to BEL or ST (`ESC \`).
        // Another ESC or a newline ends it too.
        b']' | b'P' | b'X' | b'^' | b'_' => {
            match b[2..].iter().position(|&c| matches!(c, 0x07 | ESC | b'\n')) {
                None => Escape::Unfinished,
                Some(k) => match b[2 + k] {
                    0x07 => Escape::Done(2 + k + 1, false),
                    ESC => match b.get(2 + k + 1) {
                        None => Escape::Unfinished,
                        Some(b'\\') => Escape::Done(2 + k + 2, false),
                        Some(_) => Escape::Done(2 + k, false),
                    },
                    _ => Escape::Done(2 + k, false),
                },
            }
        }
        // Other escape sequences: intermediates, then a final byte.
        _ => {
            let mut j = 1;
            while b.get(j).is_some_and(|c| (0x20..=0x2f).contains(c)) {
                j += 1;
            }
            match b.get(j) {
                None => Escape::Unfinished,
                Some(&c) if (0x30..=0x7e).contains(&c) => Escape::Done(j + 1, false),
                Some(_) => Escape::Done(j, false),
            }
        }
    }
}

/// The codes of an SGR sequence, `ESC[...m`, read as Emacs does: each run
/// of digits ended by `;` or `m`, an empty one being 0. Other runs, such
/// as those ended by `:`, are skipped.
fn sgr_codes(seq: &[u8]) -> impl Iterator<Item = u64> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        let mut s = at;
        while s < seq.len() {
            let d = s + seq[s..].iter().take_while(|c| c.is_ascii_digit()).count();
            if matches!(seq.get(d), Some(b';' | b'm')) {
                at = d + 1;
                return Some(seq[s..d].iter().fold(0u64, |n, &c| {
                    n.saturating_mul(10).saturating_add((c - b'0') as u64)
                }));
            }
            s += 1;
        }
        at = seq.len();
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(chunks: &[&str]) -> Filtered {
        let mut f = SgrFilter::new();
        let mut out = Filtered::default();
        for c in chunks.iter() {
            let part = f.push(c);
            for (r, a) in part.runs {
                let base = out.text.len();
                out.runs.push((base + r.start..base + r.end, a));
            }
            out.text.push_str(&part.text);
        }
        out.text.push_str(&f.finish().text);
        out
    }

    #[test]
    fn colors_carry_across_chunks() {
        let out = filter(&["a\x1b[3", "1mred\x1b", "[0m b"]);
        assert_eq!(out.text, "ared b");
        assert_eq!(out.runs.len(), 1);
        assert_eq!(out.runs[0].0, 1..4);
        assert_eq!(out.runs[0].1.fg, Some(SgrColor::Standard(1)));
    }

    #[test]
    fn codes() {
        let mut a = Attrs::default();
        a.apply(&mut sgr_codes(b"\x1b[1;38;5;196;48;2;1;2;3m"));
        assert!(a.bold());
        assert_eq!(a.fg, Some(SgrColor::Indexed(196)));
        assert_eq!(a.bg, Some(SgrColor::Rgb(1, 2, 3)));
        assert_eq!(xterm_palette()[196], (0xff, 0, 0));
        assert_eq!(xterm_palette()[244], (0x80, 0x80, 0x80));
        a.apply(&mut sgr_codes(b"\x1b[22;39m"));
        assert!(!a.bold());
        assert_eq!(a.fg, None);
        a.apply(&mut sgr_codes(b"\x1b[m"));
        assert!(a.is_empty());
    }

    #[test]
    fn other_sequences_are_removed() {
        let out = filter(&["\x1b]0;title\x07x\x1b(B\x1b[2Ky\x1b]8;;u\x1b\\z"]);
        assert_eq!(out.text, "xyz");
        assert!(out.runs.is_empty());
        // An unfinished sequence at the end of the output stays.
        assert_eq!(filter(&["a\x1b[1"]).text, "a\x1b[1");
    }
}
