//! CSS color parsing and fontification, as css-ts-mode and mhtml-ts-mode
//! colorize CSS color values with their own background and a contrasting
//! foreground. Also provides the CSS Color 4 named-color table and
//! format converters for `css-cycle-color-format`.

use std::ops::Range;

use noel_text::Text;
use tree_sitter::Tree;

use crate::Lang;
use crate::parse::SyntaxState;

pub type Rgb = (u8, u8, u8);

/// A CSS color in the text, shown on itself: the bytes, the color as
/// their background, and black or white, whichever reads better on it,
/// as their foreground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swatch {
    pub range: Range<usize>,
    pub bg: Rgb,
    pub fg: Rgb,
}

/// The colors in `range` that `css-fontify-colors` (CSS) or
/// `mhtml-ts-mode-css-fontify-colors` (a `<style>` element's) shows:
/// sorted, not overlapping, and within `range`. They go over the faces
/// of [`crate::highlight`], which doesn't know of them.
pub fn color_swatches(state: &SyntaxState, text: &Text, range: Range<usize>) -> Vec<Swatch> {
    let range = range.start.min(text.len())..range.end.min(text.len());
    match state.lang() {
        Lang::Css | Lang::Scss => state
            .tree()
            .map(|tree| css_swatches(state.lang(), tree, text, &range))
            .unwrap_or_default(),
        lang if lang.is_page() => {
            let Some(m) = state.mhtml_trees() else {
                return Vec::new();
            };
            // A token can run from one `<style>` into the next: only
            // what is in one is CSS/SCSS.
            let mut out = Vec::new();
            if let Some(css) = &m.css {
                for sw in mhtml_css_swatches(css, text, &range) {
                    for r in &m.css_ranges {
                        let (start, end) = (sw.range.start.max(r.start), sw.range.end.min(r.end));
                        if start < end {
                            out.push(Swatch {
                                range: start..end,
                                ..sw.clone()
                            });
                        }
                    }
                }
            }
            if let Some(scss) = &m.scss {
                for sw in css_swatches(Lang::Scss, scss, text, &range) {
                    for r in &m.scss_ranges {
                        let (start, end) = (sw.range.start.max(r.start), sw.range.end.min(r.end));
                        if start < end {
                            out.push(Swatch {
                                range: start..end,
                                ..sw.clone()
                            });
                        }
                    }
                }
            }
            out.sort_by_key(|s| s.range.start);
            out
        }
        _ => Vec::new(),
    }
}

/// The 148 standard W3C CSS Color Module Level 4 named colors, with
/// primary aliases (`fuchsia`, `aqua`, `gray`) before their synonyms so
/// reverse lookup by RGB picks the standard canonical name.
pub const NAMED_COLORS: &[(&str, Rgb)] = &[
    ("black", (0x00, 0x00, 0x00)),
    ("silver", (0xc0, 0xc0, 0xc0)),
    ("gray", (0x80, 0x80, 0x80)),
    ("white", (0xff, 0xff, 0xff)),
    ("maroon", (0x80, 0x00, 0x00)),
    ("red", (0xff, 0x00, 0x00)),
    ("purple", (0x80, 0x00, 0x80)),
    ("fuchsia", (0xff, 0x00, 0xff)),
    ("magenta", (0xff, 0x00, 0xff)),
    ("green", (0x00, 0x80, 0x00)),
    ("lime", (0x00, 0xff, 0x00)),
    ("olive", (0x80, 0x80, 0x00)),
    ("yellow", (0xff, 0xff, 0x00)),
    ("navy", (0x00, 0x00, 0x80)),
    ("blue", (0x00, 0x00, 0xff)),
    ("teal", (0x00, 0x80, 0x80)),
    ("aqua", (0x00, 0xff, 0xff)),
    ("cyan", (0x00, 0xff, 0xff)),
    ("orange", (0xff, 0xa5, 0x00)),
    ("aliceblue", (0xf0, 0xf8, 0xff)),
    ("antiquewhite", (0xfa, 0xeb, 0xd7)),
    ("aquamarine", (0x7f, 0xff, 0xd4)),
    ("azure", (0xf0, 0xff, 0xff)),
    ("beige", (0xf5, 0xf5, 0xdc)),
    ("bisque", (0xff, 0xe4, 0xc4)),
    ("blanchedalmond", (0xff, 0xeb, 0xcd)),
    ("blueviolet", (0x8a, 0x2b, 0xe2)),
    ("brown", (0xa5, 0x2a, 0x2a)),
    ("burlywood", (0xde, 0xb8, 0x87)),
    ("cadetblue", (0x5f, 0x9e, 0xa0)),
    ("chartreuse", (0x7f, 0xff, 0x00)),
    ("chocolate", (0xd2, 0x69, 0x1e)),
    ("coral", (0xff, 0x7f, 0x50)),
    ("cornflowerblue", (0x64, 0x95, 0xed)),
    ("cornsilk", (0xff, 0xf8, 0xdc)),
    ("crimson", (0xdc, 0x14, 0x3c)),
    ("darkblue", (0x00, 0x00, 0x8b)),
    ("darkcyan", (0x00, 0x8b, 0x8b)),
    ("darkgoldenrod", (0xb8, 0x86, 0x0b)),
    ("darkgray", (0xa9, 0xa9, 0xa9)),
    ("darkgreen", (0x00, 0x64, 0x00)),
    ("darkgrey", (0xa9, 0xa9, 0xa9)),
    ("darkkhaki", (0xbd, 0xb7, 0x6b)),
    ("darkmagenta", (0x8b, 0x00, 0x8b)),
    ("darkolivegreen", (0x55, 0x6b, 0x2f)),
    ("darkorange", (0xff, 0x8c, 0x00)),
    ("darkorchid", (0x99, 0x32, 0xcc)),
    ("darkred", (0x8b, 0x00, 0x00)),
    ("darksalmon", (0xe9, 0x96, 0x7a)),
    ("darkseagreen", (0x8f, 0xbc, 0x8f)),
    ("darkslateblue", (0x48, 0x3d, 0x8b)),
    ("darkslategray", (0x2f, 0x4f, 0x4f)),
    ("darkslategrey", (0x2f, 0x4f, 0x4f)),
    ("darkturquoise", (0x00, 0xce, 0xd1)),
    ("darkviolet", (0x94, 0x00, 0xd3)),
    ("deeppink", (0xff, 0x14, 0x93)),
    ("deepskyblue", (0x00, 0xbf, 0xff)),
    ("dimgray", (0x69, 0x69, 0x69)),
    ("dimgrey", (0x69, 0x69, 0x69)),
    ("dodgerblue", (0x1e, 0x90, 0xff)),
    ("firebrick", (0xb2, 0x22, 0x22)),
    ("floralwhite", (0xff, 0xfa, 0xf0)),
    ("forestgreen", (0x22, 0x8b, 0x22)),
    ("gainsboro", (0xdc, 0xdc, 0xdc)),
    ("ghostwhite", (0xf8, 0xf8, 0xff)),
    ("gold", (0xff, 0xd7, 0x00)),
    ("goldenrod", (0xda, 0xa5, 0x20)),
    ("greenyellow", (0xad, 0xff, 0x2f)),
    ("grey", (0x80, 0x80, 0x80)),
    ("honeydew", (0xf0, 0xff, 0xf0)),
    ("hotpink", (0xff, 0x69, 0xb4)),
    ("indianred", (0xcd, 0x5c, 0x5c)),
    ("indigo", (0x4b, 0x00, 0x82)),
    ("ivory", (0xff, 0xff, 0xf0)),
    ("khaki", (0xf0, 0xe6, 0x8c)),
    ("lavender", (0xe6, 0xe6, 0xfa)),
    ("lavenderblush", (0xff, 0xf0, 0xf5)),
    ("lawngreen", (0x7c, 0xfc, 0x00)),
    ("lemonchiffon", (0xff, 0xfa, 0xcd)),
    ("lightblue", (0xad, 0xd8, 0xe6)),
    ("lightcoral", (0xf0, 0x80, 0x80)),
    ("lightcyan", (0xe0, 0xff, 0xff)),
    ("lightgoldenrodyellow", (0xfa, 0xfa, 0xd2)),
    ("lightgray", (0xd3, 0xd3, 0xd3)),
    ("lightgreen", (0x90, 0xee, 0x90)),
    ("lightgrey", (0xd3, 0xd3, 0xd3)),
    ("lightpink", (0xff, 0xb6, 0xc1)),
    ("lightsalmon", (0xff, 0xa0, 0x7a)),
    ("lightseagreen", (0x20, 0xb2, 0xaa)),
    ("lightskyblue", (0x87, 0xce, 0xfa)),
    ("lightslategray", (0x77, 0x88, 0x99)),
    ("lightslategrey", (0x77, 0x88, 0x99)),
    ("lightsteelblue", (0xb0, 0xc4, 0xde)),
    ("lightyellow", (0xff, 0xff, 0xe0)),
    ("limegreen", (0x32, 0xcd, 0x32)),
    ("linen", (0xfa, 0xf0, 0xe6)),
    ("mediumaquamarine", (0x66, 0xcd, 0xaa)),
    ("mediumblue", (0x00, 0x00, 0xcd)),
    ("mediumorchid", (0xba, 0x55, 0xd3)),
    ("mediumpurple", (0x93, 0x70, 0xdb)),
    ("mediumseagreen", (0x3c, 0xb3, 0x71)),
    ("mediumslateblue", (0x7b, 0x68, 0xee)),
    ("mediumspringgreen", (0x00, 0xfa, 0x9a)),
    ("mediumturquoise", (0x48, 0xd1, 0xcc)),
    ("mediumvioletred", (0xc7, 0x15, 0x85)),
    ("midnightblue", (0x19, 0x19, 0x70)),
    ("mintcream", (0xf5, 0xff, 0xfa)),
    ("mistyrose", (0xff, 0xe4, 0xe1)),
    ("moccasin", (0xff, 0xe4, 0xb5)),
    ("navajowhite", (0xff, 0xde, 0xad)),
    ("oldlace", (0xfd, 0xf5, 0xe6)),
    ("olivedrab", (0x6b, 0x8e, 0x23)),
    ("orangered", (0xff, 0x45, 0x00)),
    ("orchid", (0xda, 0x70, 0xd6)),
    ("palegoldenrod", (0xee, 0xe8, 0xaa)),
    ("palegreen", (0x98, 0xfb, 0x98)),
    ("paleturquoise", (0xaf, 0xee, 0xee)),
    ("palevioletred", (0xdb, 0x70, 0x93)),
    ("papayawhip", (0xff, 0xef, 0xd5)),
    ("peachpuff", (0xff, 0xda, 0xb9)),
    ("peru", (0xcd, 0x85, 0x3f)),
    ("pink", (0xff, 0xc0, 0xcb)),
    ("plum", (0xdd, 0xa0, 0xdd)),
    ("powderblue", (0xb0, 0xe0, 0xe6)),
    ("rosybrown", (0xbc, 0x8f, 0x8f)),
    ("royalblue", (0x41, 0x69, 0xe1)),
    ("saddlebrown", (0x8b, 0x45, 0x13)),
    ("salmon", (0xfa, 0x80, 0x72)),
    ("sandybrown", (0xf4, 0xa4, 0x60)),
    ("seagreen", (0x2e, 0x8b, 0x57)),
    ("seashell", (0xff, 0xf5, 0xee)),
    ("sienna", (0xa0, 0x52, 0x2d)),
    ("skyblue", (0x87, 0xce, 0xeb)),
    ("slateblue", (0x6a, 0x5a, 0xcd)),
    ("slategray", (0x70, 0x80, 0x90)),
    ("slategrey", (0x70, 0x80, 0x90)),
    ("snow", (0xff, 0xfa, 0xfa)),
    ("springgreen", (0x00, 0xff, 0x7f)),
    ("steelblue", (0x46, 0x82, 0xb4)),
    ("tan", (0xd2, 0xb4, 0x8c)),
    ("thistle", (0xd8, 0xbf, 0xd8)),
    ("tomato", (0xff, 0x63, 0x47)),
    ("turquoise", (0x40, 0xe0, 0xd0)),
    ("violet", (0xee, 0x82, 0xee)),
    ("wheat", (0xf5, 0xde, 0xb3)),
    ("whitesmoke", (0xf5, 0xf5, 0xf5)),
    ("yellowgreen", (0x9a, 0xcd, 0x32)),
    ("rebeccapurple", (0x66, 0x33, 0x99)),
];

/// Look up a CSS named color (exact lowercase match, as Emacs's `css--named-color`).
pub fn lookup_named(name: &str) -> Option<Rgb> {
    NAMED_COLORS
        .iter()
        .find(|&&(k, _)| k == name)
        .map(|&(_, rgb)| rgb)
}

/// Find the canonical CSS color name for `rgb`, if one exists.
pub fn name_for_rgb(rgb: Rgb) -> Option<&'static str> {
    NAMED_COLORS
        .iter()
        .find(|&&(_, c)| c == rgb)
        .map(|&(k, _)| k)
}

/// Contrasting foreground (white or black) for background `bg`, using
/// sRGB relative luminance with the 0.325 dark cut-off (`readable-foreground-color`).
pub fn readable_foreground(bg: Rgb) -> Rgb {
    let r = (bg.0 as f64 / 255.0).powf(2.2);
    let g = (bg.1 as f64 / 255.0).powf(2.2);
    let b = (bg.2 as f64 / 255.0).powf(2.2);
    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if lum < 0.325 {
        (255, 255, 255)
    } else {
        (0, 0, 0)
    }
}

/// Parse a `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` CSS hex color into
/// its RGB and optional alpha in `[0.0, 1.0]`.
pub fn parse_hex(s: &str) -> Option<(Rgb, Option<f64>)> {
    let hex = s.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let val = |chunk: &str| u8::from_str_radix(chunk, 16).ok();
    match hex.len() {
        3 => Some((
            (
                val(&hex[0..1])? * 17,
                val(&hex[1..2])? * 17,
                val(&hex[2..3])? * 17,
            ),
            None,
        )),
        4 => Some((
            (
                val(&hex[0..1])? * 17,
                val(&hex[1..2])? * 17,
                val(&hex[2..3])? * 17,
            ),
            Some(val(&hex[3..4])? as f64 / 15.0),
        )),
        6 => Some(((val(&hex[0..2])?, val(&hex[2..4])?, val(&hex[4..6])?), None)),
        8 => Some((
            (val(&hex[0..2])?, val(&hex[2..4])?, val(&hex[4..6])?),
            Some(val(&hex[6..8])? as f64 / 255.0),
        )),
        _ => None,
    }
}

/// Format an RGB (and optional alpha byte) as a shortened CSS hex string
/// (`#rgb` when each channel repeats its hex digit and there is no alpha,
/// else `#rrggbb` or `#rrggbbaa`).
pub fn format_hex(rgb: Rgb, alpha: Option<u8>) -> String {
    let hex = match alpha {
        Some(a) => format!("#{:02x}{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2, a),
        None => format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2),
    };
    let bytes = hex.as_bytes();
    if bytes.len() == 7 && bytes[1] == bytes[2] && bytes[3] == bytes[4] && bytes[5] == bytes[6] {
        format!(
            "#{}{}{}",
            bytes[1] as char, bytes[3] as char, bytes[5] as char
        )
    } else if bytes.len() == 9
        && bytes[1] == bytes[2]
        && bytes[3] == bytes[4]
        && bytes[5] == bytes[6]
        && bytes[7] == bytes[8]
    {
        format!(
            "#{}{}{}{}",
            bytes[1] as char, bytes[3] as char, bytes[5] as char, bytes[7] as char
        )
    } else {
        hex
    }
}

/// Skip CSS whitespace and `/* ... */` comments starting at byte offset `i`.
fn skip_blanks_and_comments(s: &str, mut i: usize) -> usize {
    let bytes = s.as_bytes();
    loop {
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0c) {
            i += 1;
        }
        if bytes.get(i..i + 2) == Some(b"/*") {
            match s[i + 2..].find("*/") {
                Some(end) => i += 2 + end + 2,
                None => return bytes.len(),
            }
        } else {
            return i;
        }
    }
}

/// Parse a CSS number (`123`, `.5`, `12.3e2`) at `s[i..]`, returning
/// `(value, next_offset)`.
fn parse_number(s: &str, i: usize) -> Option<(f64, usize)> {
    let bytes = s.as_bytes();
    let mut j = i;
    while j < bytes.len() && bytes[j].is_ascii_digit() {
        j += 1;
    }
    if j < bytes.len() && bytes[j] == b'.' && bytes.get(j + 1).is_some_and(u8::is_ascii_digit) {
        j += 1;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j < bytes.len()
            && matches!(bytes[j], b'e' | b'E')
            && bytes.get(j + 1).is_some_and(u8::is_ascii_digit)
        {
            j += 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
        }
    }
    if j == i {
        return None;
    }
    Some((s[i..j].parse::<f64>().ok()?, j))
}

/// Parse an integer percentage (`50%`) at `s[i..]`, returning `(value, next_offset)`.
fn parse_percent(s: &str, i: usize) -> Option<(f64, usize)> {
    let bytes = s.as_bytes();
    let mut j = i;
    while j < bytes.len() && bytes[j].is_ascii_digit() {
        j += 1;
    }
    if j > i && bytes.get(j) == Some(&b'%') {
        Some((s[i..j].parse::<f64>().ok()?, j + 1))
    } else {
        None
    }
}

/// Parse a number or integer percentage at `s[i..]`, returning `(value, is_percent, next_offset)`.
fn parse_number_or_percent(s: &str, i: usize) -> Option<(f64, bool, usize)> {
    if let Some((v, next)) = parse_percent(s, i) {
        Some((v, true, next))
    } else {
        let (v, next) = parse_number(s, i)?;
        Some((v, false, next))
    }
}

/// Parse the argument list of `rgb(...)` or `rgba(...)` starting right
/// after `(`, returning `(rgb, optional_alpha_byte, end_offset_after_close_paren)`.
pub fn parse_rgb_args(s: &str, mut i: usize) -> Option<(Rgb, Option<u8>, usize)> {
    let mut vals = Vec::with_capacity(4);
    let mut iter = 0;
    while iter < 4 {
        i = skip_blanks_and_comments(s, i);
        let (mut n, is_pct, next) = parse_number_or_percent(s, i)?;
        if is_pct {
            n = 255.0 * (n / 100.0);
        } else if iter == 3 {
            n *= 255.0;
        }
        // Emacs's `round`, which takes a half to the even number.
        vals.push(n.round_ties_even().clamp(0.0, 255.0) as u8);
        i = skip_blanks_and_comments(s, next);
        iter += 1;
        let sep_start = i;
        while i < s.len() && matches!(s.as_bytes()[i], b',' | b'/') {
            i += 1;
        }
        if i == sep_start && iter == 3 {
            // Optional alpha omitted.
            iter += 1;
        }
        i = skip_blanks_and_comments(s, i);
    }
    if s.as_bytes().get(i) != Some(&b')') {
        return None;
    }
    let alpha = vals.get(3).copied();
    Some(((vals[0], vals[1], vals[2]), alpha, i + 1))
}

/// Parse the argument list of `hsl(...)` or `hsla(...)` starting right
/// after `(`, returning `(rgb, end_offset_after_close_paren)`.
pub fn parse_hsl_args(s: &str, mut i: usize) -> Option<(Rgb, usize)> {
    i = skip_blanks_and_comments(s, i);
    let (mut hue, next) = parse_number(s, i)?;
    i = next;
    let unit = ["deg", "grad", "rad", "turn"]
        .into_iter()
        .find(|u| s[i..].starts_with(u));
    if let Some(u) = unit {
        i += u.len();
    }
    match unit {
        None | Some("deg") => hue /= 360.0,
        Some("grad") => hue /= 400.0,
        Some("rad") => hue /= 2.0 * std::f64::consts::PI,
        Some("turn") => {}
        _ => {}
    }
    let h = hue.rem_euclid(1.0);
    let mut sl = [0.0f64; 2];
    for slot in &mut sl {
        while i < s.len() && s.as_bytes()[i] == b',' {
            i += 1;
        }
        i = skip_blanks_and_comments(s, i);
        let (pct, next) = parse_percent(s, i)?;
        *slot = (pct / 100.0).clamp(0.0, 1.0);
        i = skip_blanks_and_comments(s, next);
    }
    let sep_start = i;
    while i < s.len() && matches!(s.as_bytes()[i], b',' | b'/') {
        i += 1;
    }
    if i > sep_start {
        i = skip_blanks_and_comments(s, i);
        let (_, _, next) = parse_number_or_percent(s, i)?;
        i = skip_blanks_and_comments(s, next);
    }
    if s.as_bytes().get(i) != Some(&b')') {
        return None;
    }
    Some((hsl_to_rgb(h, sl[0], sl[1]), i + 1))
}

/// `color-hsl-to-rgb` and then `color-rgb-to-hex` with two digits, in
/// the order Emacs does the arithmetic: its `%02x` cuts a channel's
/// fraction off, so `hsl(120, 100%, 25%)` is `#007f00`, and the last bit
/// of a product can decide which side of a whole number it is on.
fn hsl_to_rgb(h: f64, s: f64, l: f64) -> Rgb {
    let hex = |v: f64| (v * 255.0) as u8;
    if s == 0.0 {
        return (hex(l), hex(l), hex(l));
    }
    let m2 = if l <= 0.5 {
        l * (1.0 + s)
    } else {
        (l + s) - l * s
    };
    let m1 = 2.0 * l - m2;
    let chan = |h: f64| {
        hex(if h < 1.0 / 6.0 {
            m1 + (m2 - m1) * h * 6.0
        } else if h < 0.5 {
            m2
        } else if h < 2.0 / 3.0 {
            m1 + (m2 - m1) * (2.0 / 3.0 - h) * 6.0
        } else {
            m1
        })
    };
    (
        chan((h + 1.0 / 3.0).rem_euclid(1.0)),
        chan(h),
        chan((h - 1.0 / 3.0).rem_euclid(1.0)),
    )
}

/// Whether `c` is a symbol constituent in `css-mode-syntax-table`
/// (alphanumeric or `#-.@_|`).
pub fn is_css_symbol(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '#' | '-' | '.' | '@' | '_' | '|')
}

/// Whether `start` is immediately preceded (ignoring blanks/comments) by
/// `@mixin` or `@include`, where CSS named colors are skipped.
fn after_scss_directive(src: &str, start: usize) -> bool {
    let mut i = start;
    let bytes = src.as_bytes();
    loop {
        while i > 0 && matches!(bytes[i - 1], b' ' | b'\t' | b'\n' | b'\r' | 0x0c) {
            i -= 1;
        }
        if i >= 2 && &bytes[i - 2..i] == b"*/" {
            match src[..i - 2].rfind("/*") {
                Some(open) => i = open,
                None => break,
            }
        } else {
            break;
        }
    }
    let end = i;
    while i > 0 && (bytes[i - 1].is_ascii_alphabetic() || bytes[i - 1] == b'@') {
        i -= 1;
    }
    matches!(&src[i..end], "@mixin" | "@include")
}

/// Collect byte ranges of strings and comments in `tree` that overlap `range`.
fn string_and_comment_ranges(tree: &Tree, range: &Range<usize>) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        let r = n.byte_range();
        if r.end <= range.start || r.start >= range.end {
            continue;
        }
        if matches!(n.kind(), "comment" | "js_comment" | "string_value") {
            out.push(r);
            continue;
        }
        let mut c = n.walk();
        let kids: Vec<_> = n.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
    out.sort_by_key(|r| r.start);
    out
}

fn inside_any(ranges: &[Range<usize>], pos: usize) -> Option<usize> {
    let idx = ranges.partition_point(|r| r.end <= pos);
    ranges
        .get(idx)
        .filter(|r| r.start <= pos && pos < r.end)
        .map(|r| r.end)
}

/// Color swatches for `css-ts-mode` (`css--fontify-region`) and `scss-ts-mode`:
/// named colors, hex colors, `rgb()`/`rgba()`, and `hsl()`/`hsla()` outside
/// comments and strings.
fn css_swatches(lang: Lang, tree: &Tree, text: &Text, range: &Range<usize>) -> Vec<Swatch> {
    if range.is_empty() {
        return Vec::new();
    }
    // Scan a slightly wider window so colors crossing `range`'s edges (including
    // multi-line `rgb(...)` / `hsl(...)` calls) are still recognized cleanly,
    // then clip to `range`.
    let mut scan_start = text.bol(range.start);
    let mut scan_end = text.eol(range.end.min(text.len()));
    for pos in [range.start, range.end.saturating_sub(1)] {
        let mut n = tree.root_node().descendant_for_byte_range(pos, pos);
        while let Some(cur) = n {
            if cur.kind() == "call_expression" {
                scan_start = scan_start.min(text.bol(cur.start_byte()));
                scan_end = scan_end.max(text.eol(cur.end_byte().min(text.len())));
            }
            n = cur.parent();
        }
    }
    let src = text.slice_string(scan_start..scan_end);
    let skipped = string_and_comment_ranges(tree, &(scan_start..scan_end));
    let mut spans = Vec::new();
    let mut i = 0;
    let bytes = src.as_bytes();
    while i < bytes.len() {
        let abs = scan_start + i;
        if let Some(end) = inside_any(&skipped, abs) {
            i = end.min(scan_end) - scan_start;
            continue;
        }
        let b = bytes[i];
        // Hex color: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa` followed by word boundary.
        if b == b'#' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_hexdigit() {
                j += 1;
            }
            let len = j - (i + 1);
            let word_end = src[j..].chars().next().is_none_or(|c| !c.is_alphanumeric());
            if matches!(len, 3 | 4 | 6 | 8)
                && word_end
                && let Some((rgb, _)) = parse_hex(&src[i..j])
            {
                push_swatch(&mut spans, scan_start + i..scan_start + j, range, rgb);
                i = j;
                continue;
            }
            i += 1;
            continue;
        }
        // Symbol-bounded identifier: named color or rgb/rgba/hsl/hsla call.
        if b.is_ascii_alphabetic() {
            let prev_sym = src[..i].chars().next_back().is_some_and(|c| {
                is_css_symbol(c) || (lang == Lang::Scss && matches!(c, '$' | '%'))
            });
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                j += 1;
            }
            if !prev_sym {
                let word = &src[i..j];
                if bytes.get(j) == Some(&b'(') {
                    let parsed = match word {
                        "rgb" | "rgba" => parse_rgb_args(&src, j + 1).map(|(rgb, _, e)| (rgb, e)),
                        "hsl" | "hsla" => parse_hsl_args(&src, j + 1),
                        _ => None,
                    };
                    if let Some((rgb, end)) = parsed {
                        push_swatch(&mut spans, scan_start + i..scan_start + end, range, rgb);
                        i = end;
                        continue;
                    }
                } else {
                    let next_sym = src[j..].chars().next().is_some_and(is_css_symbol);
                    if !next_sym
                        && let Some(rgb) = lookup_named(word)
                        && !after_scss_directive(&src, i)
                    {
                        push_swatch(&mut spans, scan_start + i..scan_start + j, range, rgb);
                        i = j;
                        continue;
                    }
                }
            }
            i = j;
            continue;
        }
        let ch = src[i..].chars().next().unwrap();
        i += ch.len_utf8();
    }
    spans
}

/// Color swatches for `mhtml-ts-mode`'s embedded CSS
/// (`mhtml-ts-mode--colorize-css-value`): only `plain_value` (named colors)
/// and `color_value` (hex colors).
fn mhtml_css_swatches(css_tree: &Tree, text: &Text, range: &Range<usize>) -> Vec<Swatch> {
    let mut spans = Vec::new();
    let mut stack = vec![css_tree.root_node()];
    while let Some(n) = stack.pop() {
        let r = n.byte_range();
        if r.end <= range.start || r.start >= range.end {
            continue;
        }
        match n.kind() {
            "plain_value" => {
                let s = text.slice_string(r.clone());
                if let Some(rgb) = lookup_named(&s) {
                    push_swatch(&mut spans, r, range, rgb);
                }
            }
            "color_value" => {
                let s = text.slice_string(r.clone());
                if let Some((rgb, _)) = parse_hex(&s) {
                    push_swatch(&mut spans, r, range, rgb);
                }
            }
            _ => {
                let mut c = n.walk();
                let kids: Vec<_> = n.children(&mut c).collect();
                stack.extend(kids.into_iter().rev());
            }
        }
    }
    spans.sort_by_key(|s| s.range.start);
    spans
}

fn push_swatch(spans: &mut Vec<Swatch>, r: Range<usize>, clip: &Range<usize>, bg: Rgb) {
    let start = r.start.max(clip.start);
    let end = r.end.min(clip.end);
    if start < end {
        spans.push(Swatch {
            range: start..end,
            bg,
            fg: readable_foreground(bg),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_and_formats() {
        assert_eq!(parse_hex("#0f0"), Some(((0, 255, 0), None)));
        assert_eq!(parse_hex("#ff0000"), Some(((255, 0, 0), None)));
        assert_eq!(
            parse_hex("#00ff0080"),
            Some(((0, 255, 0), Some(128.0 / 255.0)))
        );
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(format_hex((0, 255, 0), None), "#0f0");
        assert_eq!(format_hex((10, 20, 30), None), "#0a141e");
    }

    #[test]
    fn parses_rgb_and_hsl() {
        assert_eq!(
            parse_rgb_args("10, 20, 30)", 0),
            Some(((10, 20, 30), None, 11))
        );
        assert_eq!(
            parse_rgb_args("100% 0% 50% / 0.5)", 0),
            Some(((255, 0, 128), Some(128), 18))
        );
        assert_eq!(
            parse_hsl_args("120, 100%, 50%)", 0),
            Some(((0, 255, 0), 15))
        );
    }

    /// The colors Emacs's `css--compute-color` gives: `round` takes a
    /// half to the even number, and an hsl channel's fraction is cut off,
    /// so cyan as `hsl(0.5turn, 100%, 50%)` is a step short of it.
    #[test]
    fn colors_are_emacs_s() {
        let hex = |src: &str| {
            let open = src.find('(').unwrap() + 1;
            let rgb = if src.starts_with("hsl") {
                parse_hsl_args(src, open).map(|(rgb, _)| rgb)
            } else {
                parse_rgb_args(src, open).map(|(rgb, _, _)| rgb)
            };
            rgb.map(|(r, g, b)| format!("#{r:02x}{g:02x}{b:02x}"))
        };
        for (src, emacs) in [
            ("hsl(0.5turn, 100%, 50%)", Some("#00feff")),
            ("hsl(120, 100%, 50%)", Some("#00ff00")),
            ("hsl(120, 100%, 25%)", Some("#007f00")),
            ("hsl(210deg, 80%, 50%)", Some("#197fe5")),
            ("hsl(30, 0%, 50%)", Some("#7f7f7f")),
            ("hsl(300, 50%, 75%)", Some("#df9fdf")),
            ("hsl(-30, 40%, 20%)", None),
            ("hsl(200grad, 33%, 66%)", Some("#8bc4c4")),
            ("hsl(1rad, 10%, 90%)", Some("#e8e7e2")),
            ("hsl(60, 100%, 50%, 0.5)", Some("#feff00")),
            ("rgb(30%, 0, 0)", Some("#4c0000")),
            ("rgb(0.5, 1.5, 2.5)", Some("#000202")),
            ("rgb(10% 50% 90%)", Some("#1a80e6")),
            ("rgba(1, 2, 3, 0.5)", Some("#010203")),
            ("rgb(300, -1, 0)", None),
            ("rgb(12.5%, 0, 0)", None),
        ] {
            assert_eq!(hex(src).as_deref(), emacs, "{src}");
        }
    }

    #[test]
    fn readable_contrast_matches_emacs() {
        assert_eq!(readable_foreground((255, 0, 0)), (255, 255, 255));
        assert_eq!(readable_foreground((0, 255, 0)), (0, 0, 0));
        assert_eq!(readable_foreground((102, 51, 153)), (255, 255, 255));
        assert_eq!(readable_foreground((10, 20, 30)), (255, 255, 255));
    }

    #[test]
    fn scss_and_astro_scss_swatches_skip_variables_and_line_comments() {
        use std::time::Duration;
        let scss = "// red #fff\n$red: #00ff00;\n.a { color: $red; background: tomato; }\n";
        let text = Text::from_str(scss);
        let mut state = SyntaxState::new(Lang::Scss);
        state.update(&text, Duration::from_secs(5));
        let got: Vec<_> = color_swatches(&state, &text, 0..text.len())
            .into_iter()
            .map(|sw| (scss[sw.range].to_string(), sw.bg))
            .collect();
        assert_eq!(
            got,
            [
                ("#00ff00".to_string(), (0, 255, 0)),
                ("tomato".to_string(), (255, 99, 71)),
            ]
        );

        let astro = "<p>red</p>\n<style lang=\"scss\">$blue: #0000ff; p { color: $blue; border-color: gold; }</style>\n";
        let text = Text::from_str(astro);
        let mut state = SyntaxState::new(Lang::Astro);
        state.update(&text, Duration::from_secs(5));
        let got: Vec<_> = color_swatches(&state, &text, 0..text.len())
            .into_iter()
            .map(|sw| (astro[sw.range].to_string(), sw.bg))
            .collect();
        assert_eq!(
            got,
            [
                ("#0000ff".to_string(), (0, 0, 255)),
                ("gold".to_string(), (255, 215, 0)),
            ]
        );
    }
}
