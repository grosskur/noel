//! Faces (design §13.5). Defaults are the oracle Emacs's face specs, picked by
//! color depth and background the way Emacs matches display requirements.

use std::collections::HashMap;

use crate::color::{Rgb, approximate, is_dark, parse_color, tty_standard_index};
use crate::frontend::{ColorDepth, TermCaps};
use crate::grid::{Color, Style, UnderlineStyle};

/// Face attributes. `None` means unspecified, so merging leaves the lower
/// layer's value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Face {
    pub fg: Option<Rgb>,
    pub bg: Option<Rgb>,
    /// The palette index for a color given by a standard name (`cyan`),
    /// used instead of `fg`/`bg` on an indexed terminal.
    pub fg_index: Option<u8>,
    pub bg_index: Option<u8>,
    pub bold: Option<bool>,
    /// Dim text. Emacs doesn't show `:weight light` this way on a
    /// terminal, so only the config sets it.
    pub dim: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    /// A wavy underline in a color (`:underline (:style wave :color C)`),
    /// on a terminal that can draw one.
    pub wave: Option<Rgb>,
    pub inverse: Option<bool>,
    pub strike: Option<bool>,
    /// The face extends to the window edge past the end of a line.
    pub extend: Option<bool>,
    pub inherit: Vec<&'static str>,
}

impl Face {
    /// Merges `top` over `self`: attributes `top` specifies win.
    pub fn merge(&self, top: &Face) -> Face {
        Face {
            fg: top.fg.or(self.fg),
            bg: top.bg.or(self.bg),
            fg_index: if top.fg.is_some() {
                top.fg_index
            } else {
                self.fg_index
            },
            bg_index: if top.bg.is_some() {
                top.bg_index
            } else {
                self.bg_index
            },
            bold: top.bold.or(self.bold),
            dim: top.dim.or(self.dim),
            italic: top.italic.or(self.italic),
            underline: top.underline.or(self.underline),
            wave: top.wave.or(self.wave),
            inverse: top.inverse.or(self.inverse),
            strike: top.strike.or(self.strike),
            extend: top.extend.or(self.extend),
            inherit: Vec::new(),
        }
    }
}

/// Display class a face spec clause can require.
#[derive(Clone, Copy)]
struct Display {
    colors: u32,
    dark: bool,
    /// `(supports :underline (:style wave))`: the terminal's terminfo
    /// entry has `Smulx` or `Su` (design §27.5).
    wave: bool,
}

/// One clause of a face spec: a condition and attributes.
struct Clause {
    min_colors: u32,
    /// `Some(true)` for `(background dark)`.
    background: Option<bool>,
    /// `(supports :underline (:style wave))`.
    wave: bool,
    attrs: &'static [Attr],
}

#[derive(Clone, Copy)]
enum Attr {
    Fg(&'static str),
    Bg(&'static str),
    Bold,
    Light,
    Italic,
    Underline,
    Inverse,
    NoInverse,
    Extend,
    Strike,
    /// `:weight normal`, which a merged bold face doesn't override.
    NoBold,
    /// `:slant normal`.
    NoItalic,
    Inherit(&'static str),
    /// `:underline (:style wave :color C)`.
    Wave(&'static str),
}

const fn c(min_colors: u32, background: Option<bool>, attrs: &'static [Attr]) -> Clause {
    Clause {
        min_colors,
        background,
        wave: false,
        attrs,
    }
}

/// A clause for terminals that draw wavy underlines.
const fn cw(attrs: &'static [Attr]) -> Clause {
    Clause {
        min_colors: 0,
        background: None,
        wave: true,
        attrs,
    }
}

const DARK: Option<bool> = Some(true);
const LIGHT: Option<bool> = Some(false);
const ANY: Option<bool> = None;

use Attr::*;

/// The built-in faces. Each entry is a list of clauses tried in order; the
/// first whose conditions hold is used, like `face-spec-choose`. A
/// `default` clause (attributes that always apply) is given separately.
#[allow(clippy::type_complexity)]
static SPECS: &[(&str, &[Attr], &[Clause])] = &[
    ("default", &[], &[]),
    (
        "dired-directory",
        &[Inherit("font-lock-function-name-face")],
        &[],
    ),
    ("dired-header", &[Inherit("font-lock-type-face")], &[]),
    ("dired-symlink", &[Inherit("font-lock-keyword-face")], &[]),
    ("dired-mark", &[Inherit("font-lock-constant-face")], &[]),
    ("dired-marked", &[Inherit("warning")], &[]),
    ("dired-flagged", &[Inherit("error")], &[]),
    (
        "dired-perm-write",
        &[Inherit("font-lock-comment-delimiter-face")],
        &[],
    ),
    (
        "region",
        &[],
        &[
            c(16, DARK, &[Bg("blue3"), Extend]),
            c(16, LIGHT, &[Bg("lightgoldenrod2"), Extend]),
            c(8, ANY, &[Bg("blue"), Fg("white"), Extend]),
            c(0, ANY, &[Inverse]),
        ],
    ),
    (
        "mode-line",
        &[],
        &[
            c(88, LIGHT, &[Bg("grey75"), Fg("black")]),
            c(88, DARK, &[Bg("grey20"), Fg("white")]),
            c(0, ANY, &[Inverse]),
        ],
    ),
    ("mode-line-active", &[Inherit("mode-line")], &[]),
    (
        "mode-line-inactive",
        &[Inherit("mode-line")],
        &[
            c(88, LIGHT, &[Light, Fg("grey20"), Bg("grey90")]),
            c(88, DARK, &[Light, Fg("grey80"), Bg("grey30")]),
        ],
    ),
    ("mode-line-buffer-id", &[Bold], &[]),
    (
        "minibuffer-prompt",
        &[],
        &[c(0, DARK, &[Fg("cyan")]), c(0, ANY, &[Fg("medium blue")])],
    ),
    (
        "escape-glyph",
        &[],
        &[c(0, DARK, &[Fg("cyan")]), c(0, ANY, &[Fg("brown")])],
    ),
    (
        "nobreak-space",
        &[],
        &[
            c(88, ANY, &[Inherit("escape-glyph"), Underline]),
            c(8, ANY, &[Bg("magenta")]),
            c(0, ANY, &[Inverse]),
        ],
    ),
    ("glyphless-char", &[Inherit("escape-glyph"), Underline], &[]),
    ("vertical-border", &[Inherit("mode-line-inactive")], &[]),
    (
        "highlight",
        &[],
        &[
            c(16, LIGHT, &[Bg("darkseagreen2")]),
            c(16, DARK, &[Bg("darkolivegreen")]),
            c(8, ANY, &[Bg("green"), Fg("black")]),
            c(0, ANY, &[Inverse]),
        ],
    ),
    (
        "shadow",
        &[],
        &[
            c(88, LIGHT, &[Fg("grey50")]),
            c(88, DARK, &[Fg("grey70")]),
            c(8, LIGHT, &[Fg("green")]),
            c(8, DARK, &[Fg("yellow")]),
        ],
    ),
    ("file-name-shadow", &[Inherit("shadow")], &[]),
    (
        "error",
        &[Bold],
        &[
            c(16, LIGHT, &[Fg("Red1")]),
            c(16, DARK, &[Fg("Pink")]),
            c(8, ANY, &[Fg("red")]),
            c(0, ANY, &[Inverse]),
        ],
    ),
    (
        "warning",
        &[Bold],
        &[c(16, ANY, &[Fg("DarkOrange")]), c(0, ANY, &[Fg("yellow")])],
    ),
    (
        "success",
        &[Bold],
        &[
            c(16, LIGHT, &[Fg("ForestGreen")]),
            c(88, DARK, &[Fg("Green1")]),
            c(16, DARK, &[Fg("Green")]),
            c(0, ANY, &[Fg("green")]),
        ],
    ),
    (
        "link",
        &[],
        &[
            c(88, LIGHT, &[Fg("RoyalBlue3"), Underline]),
            c(0, LIGHT, &[Fg("blue"), Underline]),
            c(88, DARK, &[Fg("cyan1"), Underline]),
            c(0, DARK, &[Fg("cyan"), Underline]),
        ],
    ),
    ("button", &[Inherit("link")], &[]),
    (
        "header-line",
        &[Inherit("mode-line"), NoInverse, Underline],
        &[],
    ),
    ("trailing-whitespace", &[], &[c(0, ANY, &[Bg("red1")])]),
    (
        "help-key-binding",
        &[],
        &[
            c(88, LIGHT, &[Bg("grey96"), Fg("DarkBlue")]),
            c(88, DARK, &[Bg("grey19"), Fg("LightBlue")]),
            c(0, LIGHT, &[Bg("grey90")]),
            c(0, DARK, &[Bg("grey25")]),
        ],
    ),
    (
        "read-multiple-choice-face",
        &[Inherit("help-key-binding"), Bold, Underline],
        &[],
    ),
    (
        "completions-common-part",
        &[],
        &[
            c(16, LIGHT, &[Fg("blue3")]),
            c(16, DARK, &[Fg("lightblue")]),
        ],
    ),
    ("completions-first-difference", &[Bold], &[]),
    ("completions-annotations", &[Italic, Inherit("shadow")], &[]),
    ("completions-highlight", &[Inherit("highlight")], &[]),
    ("buffer-menu-buffer", &[Bold], &[]),
    ("bold", &[Bold], &[]),
    ("italic", &[Italic], &[]),
    ("underline", &[Underline], &[]),
    (
        "isearch",
        &[],
        &[
            c(88, LIGHT, &[Bg("magenta3"), Fg("lightskyblue1")]),
            c(88, DARK, &[Bg("palevioletred2"), Fg("brown4")]),
            c(8, ANY, &[Bg("magenta4"), Fg("cyan1")]),
            c(0, ANY, &[Inverse]),
        ],
    ),
    // Syntax highlighting (lisp/font-lock.el).
    (
        "font-lock-comment-face",
        &[],
        &[
            c(88, LIGHT, &[Fg("Firebrick")]),
            c(88, DARK, &[Fg("chocolate1")]),
            c(16, LIGHT, &[Fg("red")]),
            c(16, DARK, &[Fg("red1")]),
            c(8, LIGHT, &[Fg("red")]),
            c(8, DARK, &[Fg("yellow")]),
            c(0, ANY, &[Bold, Italic]),
        ],
    ),
    (
        "font-lock-comment-delimiter-face",
        &[Inherit("font-lock-comment-face")],
        &[],
    ),
    (
        "font-lock-string-face",
        &[],
        &[
            c(88, LIGHT, &[Fg("VioletRed4")]),
            c(88, DARK, &[Fg("LightSalmon")]),
            c(16, LIGHT, &[Fg("RosyBrown")]),
            c(16, DARK, &[Fg("LightSalmon")]),
            c(8, ANY, &[Fg("green")]),
            c(0, ANY, &[Italic]),
        ],
    ),
    (
        "font-lock-doc-face",
        &[Inherit("font-lock-string-face")],
        &[],
    ),
    (
        "font-lock-doc-markup-face",
        &[Inherit("font-lock-constant-face")],
        &[],
    ),
    (
        "font-lock-keyword-face",
        &[],
        &[
            c(88, LIGHT, &[Fg("Purple")]),
            c(88, DARK, &[Fg("Cyan1")]),
            c(16, LIGHT, &[Fg("Purple")]),
            c(16, DARK, &[Fg("Cyan")]),
            c(8, ANY, &[Fg("cyan"), Bold]),
            c(0, ANY, &[Bold]),
        ],
    ),
    (
        "font-lock-builtin-face",
        &[],
        &[
            c(88, LIGHT, &[Fg("dark slate blue")]),
            c(88, DARK, &[Fg("LightSteelBlue")]),
            c(16, LIGHT, &[Fg("Orchid")]),
            c(16, DARK, &[Fg("LightSteelBlue")]),
            c(8, ANY, &[Fg("blue"), Bold]),
            c(0, ANY, &[Bold]),
        ],
    ),
    (
        "font-lock-function-name-face",
        &[],
        &[
            c(88, LIGHT, &[Fg("Blue1")]),
            c(88, DARK, &[Fg("LightSkyBlue")]),
            c(16, LIGHT, &[Fg("Blue")]),
            c(16, DARK, &[Fg("LightSkyBlue")]),
            c(8, ANY, &[Fg("blue"), Bold]),
            c(0, ANY, &[Inverse, Bold]),
        ],
    ),
    (
        "font-lock-function-call-face",
        &[Inherit("font-lock-function-name-face")],
        &[],
    ),
    (
        "font-lock-variable-name-face",
        &[],
        &[
            c(88, LIGHT, &[Fg("sienna")]),
            c(88, DARK, &[Fg("LightGoldenrod")]),
            c(16, LIGHT, &[Fg("DarkGoldenrod")]),
            c(16, DARK, &[Fg("LightGoldenrod")]),
            c(8, ANY, &[Fg("yellow"), Light]),
            c(0, ANY, &[Bold, Italic]),
        ],
    ),
    (
        "font-lock-variable-use-face",
        &[Inherit("font-lock-variable-name-face")],
        &[],
    ),
    (
        "font-lock-type-face",
        &[],
        &[
            c(88, LIGHT, &[Fg("ForestGreen")]),
            c(88, DARK, &[Fg("PaleGreen")]),
            c(16, LIGHT, &[Fg("ForestGreen")]),
            c(16, DARK, &[Fg("PaleGreen")]),
            c(8, ANY, &[Fg("green")]),
            c(0, ANY, &[Bold, Underline]),
        ],
    ),
    (
        "font-lock-constant-face",
        &[],
        &[
            c(88, LIGHT, &[Fg("dark cyan")]),
            c(88, DARK, &[Fg("Aquamarine")]),
            c(16, LIGHT, &[Fg("CadetBlue")]),
            c(16, DARK, &[Fg("Aquamarine")]),
            c(8, ANY, &[Fg("magenta")]),
            c(0, ANY, &[Bold, Underline]),
        ],
    ),
    ("font-lock-warning-face", &[Inherit("error")], &[]),
    ("font-lock-negation-char-face", &[], &[]),
    (
        "font-lock-preprocessor-face",
        &[Inherit("font-lock-builtin-face")],
        &[],
    ),
    (
        "font-lock-regexp-face",
        &[Inherit("font-lock-string-face")],
        &[],
    ),
    (
        "font-lock-regexp-grouping-backslash",
        &[Inherit("bold")],
        &[],
    ),
    (
        "font-lock-regexp-grouping-construct",
        &[Inherit("bold")],
        &[],
    ),
    (
        "font-lock-escape-face",
        &[Inherit("font-lock-regexp-grouping-backslash")],
        &[],
    ),
    ("font-lock-number-face", &[], &[]),
    ("font-lock-operator-face", &[], &[]),
    (
        "font-lock-property-name-face",
        &[Inherit("font-lock-variable-name-face")],
        &[],
    ),
    (
        "font-lock-property-use-face",
        &[Inherit("font-lock-property-name-face")],
        &[],
    ),
    ("font-lock-punctuation-face", &[], &[]),
    (
        "font-lock-bracket-face",
        &[Inherit("font-lock-punctuation-face")],
        &[],
    ),
    (
        "font-lock-delimiter-face",
        &[Inherit("font-lock-punctuation-face")],
        &[],
    ),
    (
        "font-lock-misc-punctuation-face",
        &[Inherit("font-lock-punctuation-face")],
        &[],
    ),
    (
        "css-selector",
        &[Inherit("font-lock-function-name-face")],
        &[],
    ),
    ("css-property", &[Inherit("font-lock-keyword-face")], &[]),
    (
        "isearch-fail",
        &[],
        &[
            c(88, LIGHT, &[Bg("RosyBrown1")]),
            c(88, DARK, &[Bg("red4")]),
            c(8, ANY, &[Bg("red")]),
            c(0, ANY, &[Inverse]),
        ],
    ),
    (
        "isearch-group-1",
        &[],
        &[
            c(88, LIGHT, &[Bg("#f000f0"), Fg("lightskyblue1")]),
            c(88, DARK, &[Bg("palevioletred1"), Fg("brown4")]),
            c(0, ANY, &[Inherit("isearch")]),
        ],
    ),
    (
        "isearch-group-2",
        &[],
        &[
            c(88, LIGHT, &[Bg("#a000a0"), Fg("lightskyblue1")]),
            c(88, DARK, &[Bg("palevioletred3"), Fg("brown4")]),
            c(0, ANY, &[Inherit("isearch")]),
        ],
    ),
    ("query-replace", &[Inherit("isearch")], &[]),
    (
        "match",
        &[],
        &[
            c(88, LIGHT, &[Bg("khaki1")]),
            c(88, DARK, &[Bg("RoyalBlue3")]),
            c(8, LIGHT, &[Bg("yellow"), Fg("black")]),
            c(8, DARK, &[Bg("blue"), Fg("white")]),
            c(0, ANY, &[Inverse]),
        ],
    ),
    (
        "lazy-highlight",
        &[],
        &[
            c(88, LIGHT, &[Bg("paleturquoise")]),
            c(88, DARK, &[Bg("paleturquoise4")]),
            c(8, ANY, &[Bg("turquoise3")]),
            c(0, ANY, &[Underline]),
        ],
    ),
    (
        "show-paren-match",
        &[],
        &[
            c(8, LIGHT, &[Bg("turquoise")]),
            c(8, DARK, &[Bg("steelblue3")]),
            c(0, ANY, &[Underline]),
        ],
    ),
    (
        "show-paren-mismatch",
        &[],
        &[
            c(8, ANY, &[Fg("white"), Bg("purple")]),
            c(0, ANY, &[Inverse]),
        ],
    ),
    // hi-lock's faces (lisp/hi-lock.el). hi-black-hb's height and
    // variable pitch don't show on a terminal.
    (
        "hi-yellow",
        &[],
        &[
            c(88, DARK, &[Bg("yellow1"), Fg("black")]),
            c(0, DARK, &[Bg("yellow"), Fg("black")]),
            c(88, ANY, &[Bg("yellow1")]),
            c(0, ANY, &[Bg("yellow")]),
        ],
    ),
    (
        "hi-pink",
        &[],
        &[
            c(0, DARK, &[Bg("pink"), Fg("black")]),
            c(0, ANY, &[Bg("pink")]),
        ],
    ),
    (
        "hi-green",
        &[],
        &[
            c(88, DARK, &[Bg("light green"), Fg("black")]),
            c(0, DARK, &[Bg("green"), Fg("black")]),
            c(88, ANY, &[Bg("light green")]),
            c(0, ANY, &[Bg("green")]),
        ],
    ),
    (
        "hi-blue",
        &[],
        &[
            c(0, DARK, &[Bg("light blue"), Fg("black")]),
            c(0, ANY, &[Bg("light blue")]),
        ],
    ),
    (
        "hi-salmon",
        &[],
        &[
            c(88, DARK, &[Bg("light salmon"), Fg("black")]),
            c(0, DARK, &[Bg("red"), Fg("black")]),
            c(88, ANY, &[Bg("light salmon")]),
            c(0, ANY, &[Bg("red")]),
        ],
    ),
    (
        "hi-aquamarine",
        &[],
        &[
            c(88, DARK, &[Bg("aquamarine"), Fg("black")]),
            c(0, DARK, &[Bg("blue"), Fg("black")]),
            c(88, ANY, &[Bg("aquamarine")]),
            c(0, ANY, &[Bg("blue")]),
        ],
    ),
    ("hi-black-b", &[], &[c(0, ANY, &[Bold])]),
    (
        "hi-blue-b",
        &[],
        &[
            c(88, ANY, &[Bold, Fg("blue1")]),
            c(0, ANY, &[Bold, Fg("blue")]),
        ],
    ),
    (
        "hi-green-b",
        &[],
        &[
            c(88, ANY, &[Bold, Fg("green3")]),
            c(0, ANY, &[Bold, Fg("green")]),
        ],
    ),
    (
        "hi-red-b",
        &[],
        &[
            c(88, ANY, &[Bold, Fg("firebrick2")]),
            c(0, ANY, &[Bold, Fg("red")]),
        ],
    ),
    ("hi-black-hb", &[], &[c(0, ANY, &[Bold])]),
    // Compilation (lisp/progmodes/compile.el, lisp/simple.el).
    ("compilation-error", &[Inherit("error")], &[]),
    ("compilation-warning", &[Inherit("warning")], &[]),
    ("compilation-info", &[Inherit("success")], &[]),
    (
        "compilation-mode-line-fail",
        &[Inherit("compilation-error")],
        &[
            c(16, ANY, &[Fg("Red1"), Bold]),
            c(8, ANY, &[Fg("red")]),
            c(0, ANY, &[Inverse, Bold]),
        ],
    ),
    (
        "compilation-mode-line-run",
        &[Inherit("compilation-warning")],
        &[],
    ),
    (
        "compilation-mode-line-exit",
        &[Inherit("compilation-info")],
        &[
            c(16, ANY, &[Fg("ForestGreen"), Bold]),
            c(8, ANY, &[Fg("green"), Bold]),
            c(0, ANY, &[Bold]),
        ],
    ),
    (
        "compilation-line-number",
        &[Inherit("font-lock-keyword-face")],
        &[],
    ),
    (
        "compilation-column-number",
        &[Inherit("font-lock-doc-face")],
        &[],
    ),
    ("next-error", &[Inherit("region")], &[]),
    ("next-error-message", &[Inherit("highlight"), Extend], &[]),
    // sh-script's, which bash-ts-mode uses for heredocs and the commands
    // run in `$(...)`.
    (
        "sh-heredoc",
        &[],
        &[
            c(88, DARK, &[Fg("yellow1"), Bold]),
            c(16, DARK, &[Fg("yellow"), Bold]),
            c(16, LIGHT, &[Fg("tan1")]),
            c(0, ANY, &[Bold]),
        ],
    ),
    (
        "sh-quoted-exec",
        &[],
        &[
            c(16, DARK, &[Fg("salmon")]),
            c(16, LIGHT, &[Fg("magenta")]),
            c(0, ANY, &[Bold]),
        ],
    ),
    // typescript-ts-mode's, for TSX's JSX.
    (
        "typescript-ts-jsx-tag-face",
        &[Inherit("font-lock-function-call-face")],
        &[],
    ),
    (
        "typescript-ts-jsx-attribute-face",
        &[Inherit("font-lock-constant-face")],
        &[],
    ),
    // markdown-ts-mode's (lisp/textmodes/markdown-ts-mode.el). On a
    // terminal, `fixed-pitch` has no attributes, so the code faces are
    // their font-lock faces, extended.
    (
        "markdown-ts-delimiter",
        &[Inherit("shadow"), NoItalic, NoBold],
        &[],
    ),
    (
        "markdown-ts-heading-1",
        &[Inherit("font-lock-function-name-face"), Bold],
        &[],
    ),
    (
        "markdown-ts-setext-heading",
        &[Inherit("markdown-ts-heading-1")],
        &[],
    ),
    (
        "markdown-ts-heading-2",
        &[Inherit("font-lock-function-name-face"), Bold],
        &[],
    ),
    (
        "markdown-ts-heading-3",
        &[Inherit("font-lock-function-name-face"), Bold],
        &[],
    ),
    (
        "markdown-ts-heading-4",
        &[Inherit("font-lock-function-name-face"), Bold],
        &[],
    ),
    (
        "markdown-ts-heading-5",
        &[Inherit("font-lock-function-name-face"), Bold],
        &[],
    ),
    (
        "markdown-ts-heading-6",
        &[Inherit("font-lock-function-name-face"), Bold],
        &[],
    ),
    ("markdown-ts-emphasis", &[Inherit("italic")], &[]),
    ("markdown-ts-bold", &[Inherit("bold")], &[]),
    ("markdown-ts-strikethrough", &[Strike], &[]),
    (
        "markdown-ts-block-quote",
        &[Inherit("font-lock-doc-face")],
        &[],
    ),
    ("markdown-ts-link", &[Inherit("link")], &[]),
    (
        "markdown-ts-link-destination",
        &[Inherit("font-lock-string-face")],
        &[],
    ),
    ("markdown-ts-code-block", &[Extend], &[]),
    (
        "markdown-ts-code-block-markup-hidden",
        &[Extend],
        &[c(0, LIGHT, &[Bg("gray95")]), c(0, DARK, &[Bg("gray15")])],
    ),
    (
        "markdown-ts-hard-line-break-backslash-hidden",
        &[Inherit("font-lock-constant-face"), Underline],
        &[],
    ),
    (
        "markdown-ts-hard-line-break-space-hidden",
        &[Inherit("font-lock-constant-face"), Underline],
        &[],
    ),
    // The line markdown-ts-mode shows for a thematic break while markup is
    // hidden: a newline displayed in `(:extend t :underline t)`.
    ("markdown-ts-thematic-break-rule", &[Underline, Extend], &[]),
    (
        "markdown-ts-code-span",
        &[
            Inherit("markdown-ts-code-block"),
            Inherit("font-lock-constant-face"),
        ],
        &[],
    ),
    (
        "markdown-ts-indented-code-block",
        &[
            Inherit("markdown-ts-code-block"),
            Inherit("font-lock-constant-face"),
        ],
        &[],
    ),
    (
        "markdown-ts-html-tag",
        &[Inherit("font-lock-type-face")],
        &[],
    ),
    (
        "markdown-ts-html-block",
        &[Inherit("font-lock-type-face")],
        &[],
    ),
    (
        "markdown-ts-thematic-break",
        &[Inherit("markdown-ts-delimiter"), Extend],
        &[],
    ),
    (
        "markdown-ts-entity-reference",
        &[Inherit("font-lock-variable-name-face")],
        &[],
    ),
    (
        "markdown-ts-numeric-character-reference",
        &[Inherit("font-lock-variable-name-face")],
        &[],
    ),
    (
        "markdown-ts-latex",
        &[Inherit("font-lock-string-face")],
        &[],
    ),
    (
        "markdown-ts-table",
        &[Inherit("markdown-ts-code-block"), Extend],
        &[],
    ),
    (
        "markdown-ts-table-header",
        &[Inherit("markdown-ts-table")],
        &[],
    ),
    (
        "markdown-ts-table-cell",
        &[Inherit("markdown-ts-table")],
        &[],
    ),
    (
        "markdown-ts-table-delimiter-cell",
        &[Inherit("markdown-ts-table")],
        &[],
    ),
    (
        "markdown-ts-language-keyword",
        &[Inherit("font-lock-type-face")],
        &[],
    ),
    (
        "markdown-ts-list-marker",
        &[Inherit("shadow"), NoItalic, NoBold],
        &[],
    ),
    (
        "markdown-ts-hard-line-break-backslash",
        &[Inherit("font-lock-constant-face"), Underline],
        &[],
    ),
    (
        "markdown-ts-hard-line-break-space",
        &[],
        &[
            c(0, LIGHT, &[Bg("gray70"), Bold]),
            c(0, DARK, &[Bg("gray40"), Bold]),
        ],
    ),
    (
        "markdown-ts-task-unchecked",
        &[Inherit("font-lock-builtin-face")],
        &[],
    ),
    (
        "markdown-ts-task-checked",
        &[Inherit("font-lock-builtin-face")],
        &[],
    ),
    // SGR colors in compilation output (lisp/ansi-color.el). A color
    // face's foreground is used for a foreground color and its background
    // for a background one.
    ("ansi-color-bold", &[Inherit("bold")], &[]),
    ("ansi-color-faint", &[Light], &[]),
    ("ansi-color-italic", &[Inherit("italic")], &[]),
    ("ansi-color-underline", &[Inherit("underline")], &[]),
    // A box, which a terminal doesn't show.
    ("ansi-color-slow-blink", &[], &[]),
    ("ansi-color-fast-blink", &[], &[]),
    ("ansi-color-inverse", &[Inverse], &[]),
    ("ansi-color-black", &[Fg("black"), Bg("black")], &[]),
    ("ansi-color-red", &[Fg("red3"), Bg("red3")], &[]),
    ("ansi-color-green", &[Fg("green3"), Bg("green3")], &[]),
    ("ansi-color-yellow", &[Fg("yellow3"), Bg("yellow3")], &[]),
    ("ansi-color-blue", &[Fg("blue2"), Bg("blue2")], &[]),
    ("ansi-color-magenta", &[Fg("magenta3"), Bg("magenta3")], &[]),
    ("ansi-color-cyan", &[Fg("cyan3"), Bg("cyan3")], &[]),
    ("ansi-color-white", &[Fg("grey90"), Bg("gray90")], &[]),
    (
        "ansi-color-bright-black",
        &[Fg("gray30"), Bg("gray30")],
        &[],
    ),
    ("ansi-color-bright-red", &[Fg("red2"), Bg("red2")], &[]),
    (
        "ansi-color-bright-green",
        &[Fg("green2"), Bg("green2")],
        &[],
    ),
    (
        "ansi-color-bright-yellow",
        &[Fg("yellow2"), Bg("yellow2")],
        &[],
    ),
    ("ansi-color-bright-blue", &[Fg("blue1"), Bg("blue1")], &[]),
    (
        "ansi-color-bright-magenta",
        &[Fg("magenta2"), Bg("magenta2")],
        &[],
    ),
    ("ansi-color-bright-cyan", &[Fg("cyan2"), Bg("cyan2")], &[]),
    ("ansi-color-bright-white", &[Fg("white"), Bg("white")], &[]),
    // Language servers (design §27). lisp/progmodes/flymake.el: a wavy
    // underline where the terminal draws one, else the error faces.
    (
        "flymake-error",
        &[],
        &[cw(&[Wave("Red1")]), c(0, ANY, &[Inherit("error")])],
    ),
    (
        "flymake-warning",
        &[],
        &[
            cw(&[Wave("deep sky blue")]),
            c(0, ANY, &[Inherit("warning")]),
        ],
    ),
    (
        "flymake-note",
        &[],
        &[
            cw(&[Wave("yellow green")]),
            c(0, ANY, &[Inherit("warning")]),
        ],
    ),
    ("flymake-error-echo", &[Inherit("compilation-error")], &[]),
    (
        "flymake-warning-echo",
        &[Inherit("compilation-warning")],
        &[],
    ),
    ("flymake-note-echo", &[Inherit("compilation-info")], &[]),
    // lisp/progmodes/eglot.el.
    ("eglot-highlight-symbol-face", &[Inherit("bold")], &[]),
    (
        "eglot-mode-line",
        &[Inherit("font-lock-constant-face"), Bold],
        &[],
    ),
    (
        "eglot-diagnostic-tag-unnecessary-face",
        &[Inherit("shadow")],
        &[],
    ),
    (
        "eglot-diagnostic-tag-deprecated-face",
        &[Inherit("shadow"), Strike],
        &[],
    ),
    // `:height 0.8`, which a terminal can't show.
    ("eglot-inlay-hint-face", &[Inherit("shadow")], &[]),
    (
        "eglot-type-hint-face",
        &[Inherit("eglot-inlay-hint-face")],
        &[],
    ),
    (
        "eglot-parameter-hint-face",
        &[Inherit("eglot-inlay-hint-face")],
        &[],
    ),
    (
        "eglot-semantic-namespace",
        &[Inherit("font-lock-keyword-face")],
        &[],
    ),
    (
        "eglot-semantic-type",
        &[Inherit("font-lock-type-face")],
        &[],
    ),
    (
        "eglot-semantic-class",
        &[Inherit("font-lock-type-face")],
        &[],
    ),
    (
        "eglot-semantic-enum",
        &[Inherit("font-lock-type-face")],
        &[],
    ),
    (
        "eglot-semantic-interface",
        &[Inherit("font-lock-type-face")],
        &[],
    ),
    (
        "eglot-semantic-struct",
        &[Inherit("font-lock-type-face")],
        &[],
    ),
    (
        "eglot-semantic-typeParameter",
        &[Inherit("font-lock-type-face")],
        &[],
    ),
    (
        "eglot-semantic-parameter",
        &[Inherit("font-lock-variable-name-face")],
        &[],
    ),
    (
        "eglot-semantic-variable",
        &[Inherit("font-lock-variable-name-face")],
        &[],
    ),
    (
        "eglot-semantic-property",
        &[Inherit("font-lock-property-use-face")],
        &[],
    ),
    (
        "eglot-semantic-enumMember",
        &[Inherit("font-lock-constant-face")],
        &[],
    ),
    (
        "eglot-semantic-event",
        &[Inherit("font-lock-variable-name-face")],
        &[],
    ),
    (
        "eglot-semantic-function",
        &[Inherit("font-lock-function-name-face")],
        &[],
    ),
    (
        "eglot-semantic-method",
        &[Inherit("font-lock-function-name-face")],
        &[],
    ),
    (
        "eglot-semantic-macro",
        &[Inherit("font-lock-preprocessor-face")],
        &[],
    ),
    (
        "eglot-semantic-keyword",
        &[Inherit("font-lock-keyword-face")],
        &[],
    ),
    (
        "eglot-semantic-modifier",
        &[Inherit("font-lock-function-name-face")],
        &[],
    ),
    (
        "eglot-semantic-comment",
        &[Inherit("font-lock-comment-face")],
        &[],
    ),
    (
        "eglot-semantic-string",
        &[Inherit("font-lock-string-face")],
        &[],
    ),
    (
        "eglot-semantic-number",
        &[Inherit("font-lock-constant-face")],
        &[],
    ),
    (
        "eglot-semantic-regexp",
        &[Inherit("font-lock-string-face")],
        &[],
    ),
    (
        "eglot-semantic-operator",
        &[Inherit("font-lock-function-name-face")],
        &[],
    ),
    (
        "eglot-semantic-decorator",
        &[Inherit("font-lock-type-face")],
        &[],
    ),
    (
        "eglot-semantic-declaration",
        &[Inherit("font-lock-function-name-face")],
        &[],
    ),
    (
        "eglot-semantic-definition",
        &[Inherit("font-lock-function-name-face")],
        &[],
    ),
    (
        "eglot-semantic-readonly",
        &[Inherit("font-lock-constant-face")],
        &[],
    ),
    (
        "eglot-semantic-static",
        &[Inherit("font-lock-keyword-face")],
        &[],
    ),
    (
        "eglot-semantic-deprecated",
        &[Inherit("eglot-diagnostic-tag-deprecated-face")],
        &[],
    ),
    (
        "eglot-semantic-abstract",
        &[Inherit("font-lock-keyword-face")],
        &[],
    ),
    (
        "eglot-semantic-async",
        &[Inherit("font-lock-preprocessor-face")],
        &[],
    ),
    (
        "eglot-semantic-modification",
        &[Inherit("font-lock-function-name-face")],
        &[],
    ),
    (
        "eglot-semantic-documentation",
        &[Inherit("font-lock-doc-face")],
        &[],
    ),
    (
        "eglot-semantic-defaultLibrary",
        &[Inherit("font-lock-builtin-face")],
        &[],
    ),
    // lisp/progmodes/xref.el.
    ("list-matching-lines-buffer-name-face", &[Underline], &[]),
    ("xref-file-header", &[Inherit("compilation-info")], &[]),
    (
        "xref-line-number",
        &[Inherit("compilation-line-number")],
        &[],
    ),
    ("xref-match", &[Inherit("match")], &[]),
    // lisp/emacs-lisp/eldoc.el.
    ("eldoc-highlight-function-argument", &[Inherit("bold")], &[]),
];

/// Resolved faces for the current terminal.
#[derive(Clone, Debug, Default)]
pub struct Faces {
    faces: HashMap<&'static str, Face>,
    /// User overrides from the config's `[faces]`.
    pub overrides: std::sync::Arc<HashMap<String, Face>>,
    pub depth: Option<ColorDepth>,
    pub dark: bool,
}

impl Faces {
    /// Chooses each face's attributes for the terminal. `background` forces
    /// dark (`Some(true)`) or light; otherwise it comes from the terminal's
    /// OSC 11 reply, then `COLORFGBG`, then dark.
    pub fn new(caps: &TermCaps, background: Option<bool>) -> Faces {
        let dark = background
            .or_else(|| caps.background.map(is_dark))
            .or_else(colorfgbg_dark)
            .unwrap_or(true);
        let colors = match caps.color_depth {
            ColorDepth::Eight => 8,
            ColorDepth::Sixteen => 16,
            ColorDepth::TwoFiftySix => 256,
            ColorDepth::TrueColor => 16_777_216,
        };
        let display = Display {
            colors,
            dark,
            wave: caps.styled_underlines,
        };
        let mut faces = HashMap::new();
        for (name, defaults, clauses) in SPECS {
            let mut face = apply(&Face::default(), defaults);
            if let Some(cl) = clauses.iter().find(|cl| {
                display.colors >= cl.min_colors
                    && cl.background.is_none_or(|d| d == display.dark)
                    && (!cl.wave || display.wave)
            }) {
                face = apply(&face, cl.attrs);
            }
            faces.insert(*name, face);
        }
        Faces {
            faces,
            overrides: Default::default(),
            depth: Some(caps.color_depth),
            dark,
        }
    }

    /// A face with inheritance and user overrides resolved.
    pub fn face(&self, name: &str) -> Face {
        self.resolve(name, 0)
    }

    fn resolve(&self, name: &str, depth: u32) -> Face {
        let Some(f) = self.faces.get(name) else {
            return self.overrides.get(name).cloned().unwrap_or_default();
        };
        let mut base = Face::default();
        if depth < 8 {
            for parent in &f.inherit {
                base = base.merge(&self.resolve(parent, depth + 1));
            }
        }
        let mut out = base.merge(f);
        if let Some(o) = self.overrides.get(name) {
            out = out.merge(o);
        }
        out
    }

    /// The terminal style of a face.
    pub fn style(&self, name: &str) -> Style {
        self.to_style(&self.face(name))
    }

    /// Converts merged face attributes to a cell style.
    pub fn to_style(&self, f: &Face) -> Style {
        let depth = self.depth.unwrap_or(ColorDepth::TwoFiftySix);
        let color = |rgb: Option<Rgb>, index: Option<u8>| match (index, depth) {
            (Some(i), ColorDepth::TwoFiftySix | ColorDepth::Sixteen)
            | (Some(i @ 0..=7), ColorDepth::Eight) => Some(Color::Indexed(i)),
            _ => rgb.map(|c| approximate(c, depth)),
        };
        Style {
            fg: color(f.fg, f.fg_index),
            bg: color(f.bg, f.bg_index),
            bold: f.bold.unwrap_or(false),
            dim: f.dim.unwrap_or(false),
            italic: f.italic.unwrap_or(false),
            underline: if f.wave.is_some() {
                UnderlineStyle::Curly
            } else if f.underline.unwrap_or(false) {
                UnderlineStyle::Single
            } else {
                UnderlineStyle::None
            },
            underline_color: f.wave.map(|c| approximate(c, depth)),
            inverse: f.inverse.unwrap_or(false),
            strike: f.strike.unwrap_or(false),
        }
    }

    pub fn names(&self) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = self.faces.keys().copied().collect();
        v.sort();
        v
    }
}

fn apply(base: &Face, attrs: &[Attr]) -> Face {
    let mut f = base.clone();
    for a in attrs {
        match *a {
            Fg(n) => {
                f.fg = parse_color(n);
                f.fg_index = tty_standard_index(n);
            }
            Bg(n) => {
                f.bg = parse_color(n);
                f.bg_index = tty_standard_index(n);
            }
            Bold => f.bold = Some(true),
            // On a terminal, light weight looks like normal text.
            Light => {}
            Italic => f.italic = Some(true),
            Underline => f.underline = Some(true),
            Inverse => f.inverse = Some(true),
            NoInverse => f.inverse = Some(false),
            Extend => f.extend = Some(true),
            Strike => f.strike = Some(true),
            NoBold => f.bold = Some(false),
            NoItalic => f.italic = Some(false),
            Inherit(p) => f.inherit.push(p),
            Wave(n) => f.wave = parse_color(n),
        }
    }
    f
}

/// `COLORFGBG` is `fg;bg` with ANSI color numbers; 0-6 and 8 are dark
/// backgrounds, as in Emacs's `frame-set-background-mode`.
fn colorfgbg_dark() -> Option<bool> {
    let v = std::env::var("COLORFGBG").ok()?;
    let bg: u32 = v.rsplit(';').next()?.parse().ok()?;
    Some(bg <= 6 || bg == 8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Color;

    #[test]
    fn every_spec_color_parses() {
        for (name, defaults, clauses) in SPECS {
            let attrs = defaults.iter().chain(clauses.iter().flat_map(|c| c.attrs));
            for a in attrs {
                if let Fg(c) | Bg(c) = a {
                    assert!(parse_color(c).is_some(), "{name}: unknown color {c}");
                }
            }
        }
    }

    #[test]
    fn markdown_faces_are_defined() {
        let caps = TermCaps {
            color_depth: ColorDepth::TwoFiftySix,
            ..TermCaps::default()
        };
        let f = Faces::new(&caps, Some(true));
        let names = f.names();
        for face in noel_syntax::ranked::MARKDOWN_FACES
            .iter()
            .chain(noel_syntax::ranked::FONT_LOCK_FACES)
            .chain(noel_syntax::ranked::MODE_FACES)
        {
            assert!(names.contains(face), "{face}");
        }
        let h = f.face("markdown-ts-heading-1");
        assert_eq!(h.bold, Some(true));
        assert_eq!(h.fg, f.face("font-lock-function-name-face").fg);
        assert_eq!(f.face("markdown-ts-strikethrough").strike, Some(true));
    }

    #[test]
    fn picks_specs() {
        let caps = TermCaps {
            color_depth: ColorDepth::TwoFiftySix,
            ..TermCaps::default()
        };
        let f = Faces::new(&caps, Some(true));
        assert_eq!(f.face("region").bg, Some((0, 0, 205)));
        // grey20 on a dark background.
        assert_eq!(f.face("mode-line").bg, Some((51, 51, 51)));
        let inactive = f.face("mode-line-inactive");
        assert_eq!(inactive.bg, Some((77, 77, 77)));
        assert_eq!(inactive.dim, None);
        assert_eq!(f.face("vertical-border").bg, Some((77, 77, 77)));
        assert_eq!(f.face("minibuffer-prompt").fg, Some((0, 255, 255)));
        assert_eq!(f.face("header-line").underline, Some(true));
        let caps8 = TermCaps {
            color_depth: ColorDepth::Eight,
            ..TermCaps::default()
        };
        let f8 = Faces::new(&caps8, Some(true));
        assert!(f8.style("mode-line").inverse);
        assert_eq!(f8.style("region").bg, Some(Color::Indexed(4)));
        let light = Faces::new(&caps, Some(false));
        assert_eq!(light.face("minibuffer-prompt").fg, Some((0, 0, 205)));
    }

    #[test]
    fn compilation_faces() {
        let caps = TermCaps {
            color_depth: ColorDepth::TwoFiftySix,
            ..TermCaps::default()
        };
        let f = Faces::new(&caps, Some(true));
        assert_eq!(f.face("compilation-error"), f.face("error"));
        assert_eq!(
            f.face("compilation-line-number").fg,
            f.face("font-lock-keyword-face").fg
        );
        let fail = f.face("compilation-mode-line-fail");
        assert_eq!((fail.fg, fail.bold), (Some((255, 0, 0)), Some(true)));
        assert_eq!(f.style("ansi-color-red").fg, Some(Color::Indexed(1)));
        assert_eq!(f.face("ansi-color-white").bg, Some((229, 229, 229)));
    }
}
