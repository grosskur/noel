//! Colors: X11 color names, the xterm palette, and approximating a color
//! to what a terminal can show, as Emacs's `tty-color-approximate` does
//! (design §13.5).

use crate::frontend::ColorDepth;
use crate::grid::Color;

pub type Rgb = (u8, u8, u8);

/// X11 colors used by noel's faces, plus common names for user config.
/// Names are matched case-insensitively, ignoring spaces, and `gray` and
/// `grey` are interchangeable.
static NAMES: &[(&str, Rgb)] = &[
    ("black", (0, 0, 0)),
    ("white", (255, 255, 255)),
    ("red", (255, 0, 0)),
    ("red1", (255, 0, 0)),
    ("red2", (238, 0, 0)),
    ("red3", (205, 0, 0)),
    ("red4", (139, 0, 0)),
    ("green", (0, 255, 0)),
    ("green1", (0, 255, 0)),
    ("green2", (0, 238, 0)),
    ("green3", (0, 205, 0)),
    ("green4", (0, 139, 0)),
    ("blue", (0, 0, 255)),
    ("blue1", (0, 0, 255)),
    ("blue2", (0, 0, 238)),
    ("blue3", (0, 0, 205)),
    ("blue4", (0, 0, 139)),
    ("yellow", (255, 255, 0)),
    ("yellow1", (255, 255, 0)),
    ("yellow2", (238, 238, 0)),
    ("yellow3", (205, 205, 0)),
    ("yellow4", (139, 139, 0)),
    ("cyan", (0, 255, 255)),
    ("cyan1", (0, 255, 255)),
    ("cyan2", (0, 238, 238)),
    ("cyan3", (0, 205, 205)),
    ("cyan4", (0, 139, 139)),
    ("magenta", (255, 0, 255)),
    ("magenta1", (255, 0, 255)),
    ("magenta2", (238, 0, 238)),
    ("magenta3", (205, 0, 205)),
    ("magenta4", (139, 0, 139)),
    ("gray", (190, 190, 190)),
    ("darkgray", (169, 169, 169)),
    ("dimgray", (105, 105, 105)),
    ("lightgray", (211, 211, 211)),
    ("mediumblue", (0, 0, 205)),
    ("darkblue", (0, 0, 139)),
    ("navy", (0, 0, 128)),
    ("brown", (165, 42, 42)),
    ("brown4", (139, 35, 35)),
    ("pink", (255, 192, 203)),
    ("orange", (255, 165, 0)),
    ("darkorange", (255, 140, 0)),
    ("forestgreen", (34, 139, 34)),
    ("darkgreen", (0, 100, 0)),
    ("darkseagreen2", (180, 238, 180)),
    ("darkolivegreen", (85, 107, 47)),
    ("royalblue3", (58, 95, 205)),
    ("violet", (238, 130, 238)),
    ("lightblue", (173, 216, 230)),
    ("lightgoldenrod", (238, 221, 130)),
    ("lightgoldenrod2", (238, 220, 130)),
    ("palevioletred1", (255, 130, 171)),
    ("rosybrown", (188, 143, 143)),
    ("palevioletred2", (238, 121, 159)),
    ("palevioletred3", (205, 104, 137)),
    ("khaki1", (255, 246, 143)),
    ("lightskyblue", (135, 206, 250)),
    ("lightskyblue1", (176, 226, 255)),
    ("paleturquoise", (175, 238, 238)),
    ("paleturquoise4", (102, 139, 139)),
    ("turquoise", (64, 224, 208)),
    ("turquoise3", (0, 197, 205)),
    ("rosybrown1", (255, 193, 193)),
    ("steelblue3", (79, 148, 205)),
    ("purple", (160, 32, 240)),
    ("chocolate1", (255, 127, 36)),
    ("lightsalmon", (255, 160, 122)),
    ("lightsteelblue", (176, 196, 222)),
    ("palegreen", (152, 251, 152)),
    ("aquamarine", (127, 255, 212)),
    ("firebrick", (178, 34, 34)),
    ("firebrick2", (238, 44, 44)),
    ("lightgreen", (144, 238, 144)),
    ("violetred4", (139, 34, 82)),
    ("darkcyan", (0, 139, 139)),
    ("sienna", (160, 82, 45)),
    ("darkgoldenrod", (184, 134, 11)),
    ("orchid", (218, 112, 214)),
    ("darkslateblue", (72, 61, 139)),
    ("cadetblue", (95, 158, 160)),
    ("skyblue4", (74, 112, 139)),
    ("lightcyan", (224, 255, 255)),
    ("gold", (255, 215, 0)),
    ("salmon", (250, 128, 114)),
    ("tan1", (255, 165, 79)),
    ("tomato", (255, 99, 71)),
    ("orangered", (255, 69, 0)),
    ("deepskyblue", (0, 191, 255)),
    ("dodgerblue", (30, 144, 255)),
    ("slateblue", (106, 90, 205)),
    ("seagreen", (46, 139, 87)),
    ("limegreen", (50, 205, 50)),
    ("khaki", (240, 230, 140)),
    ("wheat", (245, 222, 179)),
    ("tan", (210, 180, 140)),
    ("beige", (245, 245, 220)),
    ("ivory", (255, 255, 240)),
    ("lavender", (230, 230, 250)),
    ("maroon", (176, 48, 96)),
    ("coral", (255, 127, 80)),
    ("plum", (221, 160, 221)),
    ("thistle", (216, 191, 216)),
];

/// Parses an X11 color name, `#rgb`, `#rrggbb`, or `grayN`/`greyN`.
pub fn parse_color(name: &str) -> Option<Rgb> {
    let n: String = name
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    if let Some(hex) = n.strip_prefix('#') {
        let v = u32::from_str_radix(hex, 16).ok()?;
        return match hex.len() {
            3 => Some((
                ((v >> 8) & 0xf) as u8 * 17,
                ((v >> 4) & 0xf) as u8 * 17,
                (v & 0xf) as u8 * 17,
            )),
            6 => Some(((v >> 16) as u8, (v >> 8) as u8, v as u8)),
            _ => None,
        };
    }
    let n = n.replace("grey", "gray");
    if let Some(pct) = n.strip_prefix("gray")
        && let Ok(p) = pct.parse::<u32>()
        && p <= 100
    {
        // X11's grayN is round(N * 2.55), except that gray50 and gray90
        // round down (rgb.txt, and Emacs's tty-colors.el).
        let v = match p {
            50 => 127,
            90 => 229,
            _ => ((p * 255 + 50) / 100) as u8,
        };
        return Some((v, v, v));
    }
    NAMES.iter().find(|(k, _)| *k == n).map(|(_, rgb)| *rgb)
}

/// The xterm palette as Emacs's `term/xterm.el` defines it.
pub fn xterm_palette() -> [Rgb; 256] {
    let mut p = [(0u8, 0u8, 0u8); 256];
    let base: [Rgb; 16] = [
        (0, 0, 0),
        (205, 0, 0),
        (0, 205, 0),
        (205, 205, 0),
        (0, 0, 238),
        (205, 0, 205),
        (0, 205, 205),
        (229, 229, 229),
        (127, 127, 127),
        (255, 0, 0),
        (0, 255, 0),
        (255, 255, 0),
        (92, 92, 255),
        (255, 0, 255),
        (0, 255, 255),
        (255, 255, 255),
    ];
    p[..16].copy_from_slice(&base);
    let level = |i: usize| if i == 0 { 0 } else { (55 + 40 * i) as u8 };
    for r in 0..6 {
        for g in 0..6 {
            for b in 0..6 {
                p[16 + 36 * r + 6 * g + b] = (level(r), level(g), level(b));
            }
        }
    }
    for i in 0..24 {
        let v = (8 + 10 * i) as u8;
        p[232 + i] = (v, v, v);
    }
    p
}

/// Emacs's `color_distance` (xfaces.c): a cheap perceptual metric.
pub fn color_distance(a: Rgb, b: Rgb) -> i64 {
    let (ar, ag, ab) = (a.0 as i64 * 257, a.1 as i64 * 257, a.2 as i64 * 257);
    let (br, bg, bb) = (b.0 as i64 * 257, b.1 as i64 * 257, b.2 as i64 * 257);
    let r = (ar - br) >> 8;
    let g = (ag - bg) >> 8;
    let bl = (ab - bb) >> 8;
    let r_mean = (ar + br) >> 9;
    (((2 * 512 + r_mean) * r * r) >> 8) + 4 * g * g + (((2 * 512 + 255 - r_mean) * bl * bl) >> 8)
}

/// Approximates `rgb` to what a terminal of `depth` can show.
/// The xterm palette index of one of the 16 standard color names
/// (`cyan`, `brightred`), which Emacs uses as is on an indexed terminal
/// instead of approximating the name's RGB value.
pub fn tty_standard_index(name: &str) -> Option<u8> {
    const NAMES: [&str; 8] = [
        "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
    ];
    let n = name.to_ascii_lowercase();
    let (base, bright) = match n.strip_prefix("bright") {
        Some(rest) => (rest.to_string(), 8),
        None => (n, 0),
    };
    NAMES
        .iter()
        .position(|&c| c == base)
        .map(|i| (i + bright) as u8)
}

pub fn approximate(rgb: Rgb, depth: ColorDepth) -> Color {
    let n = match depth {
        ColorDepth::TrueColor => return Color::Rgb(rgb.0, rgb.1, rgb.2),
        ColorDepth::TwoFiftySix => 256,
        ColorDepth::Sixteen => 16,
        ColorDepth::Eight => 8,
    };
    // Adjacent glyphs usually use the same small set of faces. Keep
    // palette searches bounded even for a file full of CSS swatches.
    static PALETTE: std::sync::LazyLock<[Rgb; 256]> = std::sync::LazyLock::new(xterm_palette);
    type Entry = std::cell::Cell<Option<(Rgb, ColorDepth, u8)>>;
    thread_local! {
        static CACHE: [Entry; 256] = const { [const { Entry::new(None) }; 256] };
    }
    CACHE.with(|cache| {
        let slot = &cache[(rgb.0 ^ rgb.1.rotate_left(2) ^ rgb.2.rotate_left(5)) as usize];
        if let Some((color, terminal, index)) = slot.get()
            && color == rgb
            && terminal == depth
        {
            return Color::Indexed(index);
        }
        let palette = &*PALETTE;
        let gray = near_gray(rgb);
        let best = (0..n)
            .filter(|&i| {
                let (r, g, b) = palette[i];
                gray || r != g || g != b
            })
            .min_by_key(|&i| color_distance(rgb, palette[i]))
            .unwrap() as u8;
        slot.set(Some((rgb, depth, best)));
        Color::Indexed(best)
    })
}

// TTY Emacs considers gray palette entries only for colors within
// 0.065 radians of the gray axis. Compare squared projections to avoid
// normalizing black, whose direction is undefined.
fn near_gray((r, g, b): Rgb) -> bool {
    let [r, g, b] = [r, g, b].map(f64::from);
    (r + g + b).powi(2) >= 3.0 * (r * r + g * g + b * b) * 0.065_f64.cos().powi(2)
}

/// Whether a background color is dark, as Emacs decides
/// `frame-background-mode` from the color's brightness.
pub fn is_dark(rgb: Rgb) -> bool {
    // Emacs: dark if the sum of the 16-bit components is below 60% of white.
    let sum = (rgb.0 as u32 + rgb.1 as u32 + rgb.2 as u32) * 257;
    sum < (65535 * 3 * 6 / 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names() {
        assert_eq!(parse_color("grey75"), Some((191, 191, 191)));
        assert_eq!(parse_color("gray50"), Some((127, 127, 127)));
        assert_eq!(parse_color("grey90"), Some((229, 229, 229)));
        assert_eq!(parse_color("Gray 30"), Some((77, 77, 77)));
        assert_eq!(parse_color("medium blue"), Some((0, 0, 205)));
        assert_eq!(parse_color("#ff8000"), Some((255, 128, 0)));
        assert_eq!(parse_color("#f80"), Some((255, 136, 0)));
        assert_eq!(parse_color("nosuchcolor"), None);
    }

    #[test]
    fn cached_indices_match_the_palette_at_each_depth() {
        let palette = xterm_palette();
        for rgb in palette {
            for (depth, n) in [
                (ColorDepth::TwoFiftySix, 256),
                (ColorDepth::Eight, 8),
                (ColorDepth::Sixteen, 16),
            ] {
                let index = (0..n)
                    .filter(|&i| {
                        let (r, g, b) = palette[i];
                        near_gray(rgb) || r != g || g != b
                    })
                    .min_by_key(|&i| color_distance(rgb, palette[i]))
                    .unwrap();
                assert_eq!(approximate(rgb, depth), Color::Indexed(index as u8));
                assert_eq!(approximate(rgb, depth), Color::Indexed(index as u8));
            }
        }
    }

    #[test]
    fn approximates() {
        assert_eq!(
            approximate((0, 0, 0), ColorDepth::TwoFiftySix),
            Color::Indexed(0)
        );
        assert_eq!(
            approximate((255, 255, 255), ColorDepth::TwoFiftySix),
            Color::Indexed(15)
        );
        // The highlight face uses dark olive green, not gray.
        assert_eq!(
            approximate((85, 107, 47), ColorDepth::TwoFiftySix),
            Color::Indexed(58)
        );
        // grey75 on xterm-256color.
        assert_eq!(
            approximate((191, 191, 191), ColorDepth::TwoFiftySix),
            Color::Indexed(250)
        );
        assert_eq!(
            approximate((0, 0, 205), ColorDepth::Eight),
            Color::Indexed(4)
        );
        assert!(is_dark((0, 0, 0)));
        assert!(!is_dark((255, 255, 255)));
    }
}
