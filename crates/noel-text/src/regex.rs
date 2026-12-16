//! Translating Emacs regexp syntax to the syntax `regex-cursor` compiles
//! (design §8.6). Patterns are what a user types in the minibuffer, with
//! single backslashes: `\(foo\|bar\)`.
//!
//! Character classes and word/symbol boundaries (`\<`, `\>`, `\_<`, `\_>`,
//! `\b`, `\B`) follow the buffer mode's syntax table (defaulting to text
//! mode, where `$`, `%` and `'` are word characters and `& * + - / < = > _ |`
//! are symbol characters).

use std::fmt;
use std::sync::OnceLock;

use regex_cursor::Input;
use regex_cursor::engines::meta;

/// Why a pattern can't be used: invalid, with Emacs's message (`Unmatched
/// [ or [^`), or valid in Emacs but not supported by noel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegexError {
    pub message: String,
    /// Emacs accepts the pattern; noel doesn't support the construct.
    pub unsupported: bool,
}

impl RegexError {
    fn invalid(message: &str) -> RegexError {
        RegexError {
            message: message.to_string(),
            unsupported: false,
        }
    }

    fn unsupported(what: &str) -> RegexError {
        RegexError {
            message: format!("noel doesn't support {what} in regexps"),
            unsupported: true,
        }
    }
}

impl fmt::Display for RegexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RegexError {}

/// Non-ASCII characters that aren't words, before letters, digits and
/// marks are taken back out (the ranges `is_word_char` in noel-core
/// uses, matching Emacs's `characters.el` closely enough).
const NON_WORD_RANGES: &str = r"\s\x{A1}-\x{BF}\x{D7}\x{F7}\x{2000}-\x{206F}\x{20A0}-\x{20CF}\x{2100}-\x{214F}\x{2190}-\x{23FF}\x{2500}-\x{25FF}\x{3000}-\x{303F}\x{FE30}-\x{FE4F}\x{FF01}-\x{FF0F}\x{FF1A}-\x{FF20}\x{FF3B}-\x{FF40}\x{FF5B}-\x{FF65}";

/// ASCII punctuation that text mode treats as word characters (`\w`).
pub const TEXT_WORD_ASCII: &str = "$%'";
/// ASCII punctuation that text mode treats as symbol characters (`\s_`).
pub const TEXT_SYMBOL_ASCII: &str = "&*+-/<=>_|";

/// Mode-specific ASCII word and symbol characters for regexp syntax classes
/// and boundary assertions (`\<`, `\>`, `\_<`, `\_>`, `\b`, `\B`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxTable {
    pub word_ascii: String,
    pub symbol_ascii: String,
}

impl SyntaxTable {
    pub fn text_mode() -> SyntaxTable {
        SyntaxTable {
            word_ascii: TEXT_WORD_ASCII.to_string(),
            symbol_ascii: TEXT_SYMBOL_ASCII.to_string(),
        }
    }

    pub fn new(word_ascii: &str, symbol_ascii: &str) -> SyntaxTable {
        SyntaxTable {
            word_ascii: word_ascii.to_string(),
            symbol_ascii: symbol_ascii.to_string(),
        }
    }

    /// Whether `c` has word syntax (`\w`) in this table.
    pub fn is_word_char(&self, c: char) -> bool {
        if c.is_ascii() {
            c.is_ascii_alphanumeric() || self.word_ascii.as_bytes().contains(&(c as u8))
        } else {
            is_non_ascii_word_char(c)
        }
    }

    /// Whether `c` has word or symbol syntax (`\w` or `\s_`) in this table.
    pub fn is_symbol_or_word_char(&self, c: char) -> bool {
        if c.is_ascii() {
            c.is_ascii_alphanumeric()
                || self.word_ascii.as_bytes().contains(&(c as u8))
                || self.symbol_ascii.as_bytes().contains(&(c as u8))
        } else {
            is_non_ascii_word_char(c) || is_symbol_char(c)
        }
    }
}

/// Escapes ASCII characters for inclusion inside a Rust regex `[...]` class.
fn escape_ascii_class(chars: &str) -> String {
    chars
        .chars()
        .filter(char::is_ascii)
        .map(|c| format!(r"\x{{{:X}}}", c as u32))
        .collect()
}

/// The items of a class matching word characters in text mode.
fn word_items() -> String {
    word_items_for(TEXT_WORD_ASCII)
}

/// The items of a class matching word characters for `word_ascii`.
fn word_items_for(word_ascii: &str) -> String {
    let extra = escape_ascii_class(word_ascii);
    format!(
        r"{extra}0-9A-Za-z\p{{Alphabetic}}\p{{M}}\p{{N}}[\x{{80}}-\x{{10FFFF}}--[{NON_WORD_RANGES}]]"
    )
}

/// The items of a class matching symbol characters (not words) in text mode.
fn symbol_items() -> String {
    symbol_items_for(TEXT_WORD_ASCII, TEXT_SYMBOL_ASCII)
}

/// The items of a class matching symbol characters (not words) for a mode.
fn symbol_items_for(word_ascii: &str, symbol_ascii: &str) -> String {
    let sym = escape_ascii_class(symbol_ascii);
    format!(
        r"{sym}[\p{{S}}--[\x{{0}}-\x{{7F}}{}]]",
        word_items_for(word_ascii)
    )
}

fn is_non_ascii_word_char(c: char) -> bool {
    static WORD: OnceLock<meta::Regex> = OnceLock::new();
    let re = WORD.get_or_init(|| {
        meta::Regex::new(&format!("^{}$", class(&word_items(), false)))
            .expect("the word class compiles")
    });
    re.is_match(Input::new(c.encode_utf8(&mut [0; 4]) as &str))
}

/// A boundary assertion verified against the mode's [`SyntaxTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundaryKind {
    WordStart,
    WordEnd,
    WordBound,
    NotWordBound,
    SymStart,
    SymEnd,
}

/// Whether `c` is a symbol character in text mode (`\s_`): one of
/// `&*+-/<=>_|`, or a non-ASCII character in Unicode's symbol categories
/// that isn't a word character. Emacs gives most of those symbol syntax
/// in every mode; the classes follow its tables closely, not exactly.
pub fn is_symbol_char(c: char) -> bool {
    static SYMBOL: OnceLock<meta::Regex> = OnceLock::new();
    let re = SYMBOL.get_or_init(|| {
        meta::Regex::new(&format!("^{}$", class(&symbol_items(), false)))
            .expect("the symbol class compiles")
    });
    re.is_match(Input::new(c.encode_utf8(&mut [0; 4]) as &str))
}

/// Unicode's general categories, with Emacs's descriptions of them
/// (`char-code-property-description`); a `char` is never a surrogate
/// (`Cs`), and one in none of them is unassigned (`Cn`).
const CATEGORIES: [(&str, &str); 28] = [
    ("Lu", "Letter, Uppercase"),
    ("Ll", "Letter, Lowercase"),
    ("Lt", "Letter, Titlecase"),
    ("Lm", "Letter, Modifier"),
    ("Lo", "Letter, Other"),
    ("Mn", "Mark, Nonspacing"),
    ("Mc", "Mark, Spacing Combining"),
    ("Me", "Mark, Enclosing"),
    ("Nd", "Number, Decimal Digit"),
    ("Nl", "Number, Letter"),
    ("No", "Number, Other"),
    ("Pc", "Punctuation, Connector"),
    ("Pd", "Punctuation, Dash"),
    ("Ps", "Punctuation, Open"),
    ("Pe", "Punctuation, Close"),
    ("Pi", "Punctuation, Initial quote"),
    ("Pf", "Punctuation, Final quote"),
    ("Po", "Punctuation, Other"),
    ("Sm", "Symbol, Math"),
    ("Sc", "Symbol, Currency"),
    ("Sk", "Symbol, Modifier"),
    ("So", "Symbol, Other"),
    ("Zs", "Separator, Space"),
    ("Zl", "Separator, Line"),
    ("Zp", "Separator, Paragraph"),
    ("Cc", "Other, Control"),
    ("Cf", "Other, Format"),
    ("Co", "Other, Private Use"),
];

/// `c`'s Unicode general category, as its two letters and a description
/// (`Ll`, `Letter, Lowercase`).
pub fn general_category(c: char) -> (&'static str, &'static str) {
    static CLASSES: OnceLock<Vec<meta::Regex>> = OnceLock::new();
    let classes = CLASSES.get_or_init(|| {
        CATEGORIES
            .iter()
            .map(|(code, _)| meta::Regex::new(&format!(r"^\p{{{code}}}$")).expect("a category"))
            .collect()
    });
    let s = c.encode_utf8(&mut [0; 4]).to_string();
    CATEGORIES
        .iter()
        .zip(classes)
        .find(|(_, re)| re.is_match(Input::new(s.as_str())))
        .map_or(("Cn", "Other, Not Assigned"), |(cat, _)| *cat)
}

/// The Rust pattern for a run of characters that separate words, or with
/// `symbols` words and symbols, in a mode whose ASCII word (or word and
/// symbol) characters are letters, digits and those in `ascii`. Non-ASCII
/// characters are words and symbols as `\w` and `\s_` have them, which
/// no mode changes.
pub(crate) fn separator(ascii: &str, symbols: bool) -> String {
    let ascii: String = ascii
        .chars()
        .filter(char::is_ascii)
        .map(|c| format!(r"\x{{{:X}}}", c as u32))
        .collect();
    let keep = if symbols {
        format!("{}{}", word_items(), symbol_items())
    } else {
        word_items()
    };
    format!(r"[[\x{{0}}-\x{{7F}}--[0-9A-Za-z{ascii}]][\x{{80}}-\x{{10FFFF}}--[{keep}]]]+")
}

/// The items of a class matching whitespace.
fn whitespace_items() -> &'static str {
    r"\t\n\x{C}\r [\p{White_Space}--\x{0}-\x{7F}]"
}

/// The items of a class matching punctuation: everything that isn't a
/// word, symbol, whitespace or bracket character.
fn punct_items() -> String {
    format!(
        r"\x{{0}}-\x{{8}}\x{{B}}\x{{E}}-\x{{1F}}\x{{7F}}!\x{{22}}#,.:;?@\\^`~[\x{{80}}-\x{{10FFFF}}--[{}{}\p{{S}}]]",
        word_items(),
        whitespace_items()
    )
}

/// A Rust class string, possibly negated.
fn class(items: &str, negate: bool) -> String {
    format!("[{}{items}]", if negate { "^" } else { "" })
}

/// The items for a POSIX class name inside brackets, as Emacs (which is
/// Unicode-aware) defines it.
fn posix_items(name: &str) -> Option<String> {
    Some(match name {
        "alpha" => r"\p{Alphabetic}".into(),
        "alnum" => r"\p{Alphabetic}\p{Nd}".into(),
        "digit" => "0-9".into(),
        "xdigit" => "0-9A-Fa-f".into(),
        "upper" => r"\p{Uppercase}".into(),
        "lower" => r"\p{Lowercase}".into(),
        "space" => whitespace_items().into(),
        "word" => word_items(),
        "punct" => format!(r"!-/:-@\[-`{{-~[\x{{80}}-\x{{10FFFF}}--[{}]]", word_items()),
        "blank" => r"\t\p{Zs}".into(),
        "graph" => r"!-~[\x{80}-\x{10FFFF}--[\p{Z}\p{Cc}\p{Cs}\p{Cn}]]".into(),
        "print" => r" -~[\x{80}-\x{10FFFF}--[\p{Zl}\p{Zp}\p{Cc}\p{Cs}\p{Cn}]]".into(),
        "cntrl" => r"\x{0}-\x{1F}".into(),
        "ascii" | "unibyte" => r"\x{0}-\x{7F}".into(),
        "nonascii" | "multibyte" => r"\x{80}-\x{10FFFF}".into(),
        _ => return None,
    })
}

/// A character as a Rust regex atom or class item.
fn lit(c: char) -> String {
    if c.is_ascii_alphanumeric() || c == ' ' || c == '_' {
        c.to_string()
    } else {
        format!(r"\x{{{:X}}}", c as u32)
    }
}

/// A translated pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Translated {
    pub pattern: String,
    /// This pattern needs the backtracking engine.
    pub backrefs: bool,
    /// Capturing groups, not counting the whole match.
    pub groups: usize,
    /// Mapping from user group index (0 = whole match, 1..=groups) to the
    /// underlying Rust regex capture group index.
    pub user_groups: Vec<usize>,
    /// Underlying capture group indices holding zero-width boundary probes.
    pub boundaries: Vec<(usize, BoundaryKind)>,
}

/// Translates an Emacs regexp using text mode's syntax table.
pub fn translate(pat: &str) -> Result<Translated, RegexError> {
    translate_with_syntax(pat, &SyntaxTable::text_mode())
}

/// Translates an Emacs regexp using `syntax`.
pub fn translate_with_syntax(pat: &str, syntax: &SyntaxTable) -> Result<Translated, RegexError> {
    translate_pattern(pat, syntax, false)
}

fn translate_pattern(
    pat: &str,
    syntax: &SyntaxTable,
    backrefs: bool,
) -> Result<Translated, RegexError> {
    let mut t = Translator {
        backrefs,
        chars: pat.chars().collect(),
        i: 0,
        out: String::new(),
        groups: 0,
        raw_groups: 0,
        user_groups: vec![0],
        boundaries: Vec::new(),
        open: Vec::new(),
        atom: None,
        quantified: false,
        context_start: true,
        syntax: syntax.clone(),
    };
    t.run()?;
    if t.backrefs && !t.boundaries.is_empty() {
        // A probe before the first backreference would shift the group
        // numbers. Give the backtracking engine real assertions throughout.
        return translate_pattern(pat, syntax, true);
    }
    Ok(Translated {
        backrefs: t.backrefs,
        pattern: t.out,
        groups: t.groups,
        user_groups: t.user_groups,
        boundaries: t.boundaries,
    })
}

/// The Rust pattern for a literal string. With `lax_whitespace`, each run
/// of spaces matches any run of spaces and tabs, as isearch's
/// `search-whitespace-regexp` (`[ \t]+`) arranges.
pub fn literal(s: &str, lax_whitespace: bool) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if lax_whitespace && c == ' ' {
            while chars.peek() == Some(&' ') {
                chars.next();
            }
            out.push_str(r"[ \t]+");
        } else {
            out.push_str(&lit(c));
        }
    }
    out
}

struct Translator {
    backrefs: bool,
    chars: Vec<char>,
    i: usize,
    out: String,
    groups: usize,
    raw_groups: usize,
    user_groups: Vec<usize>,
    boundaries: Vec<(usize, BoundaryKind)>,
    /// Output position and capture number of each open group.
    open: Vec<(usize, Option<usize>)>,
    /// Where the last atom (what a quantifier applies to) starts in `out`.
    atom: Option<usize>,
    /// The last atom already has a quantifier.
    quantified: bool,
    /// At the start of the pattern or just after `\(` or `\|`, where `^`
    /// is an anchor and `*` is literal.
    context_start: bool,
    syntax: SyntaxTable,
}

impl Translator {
    fn peek(&self, k: usize) -> Option<char> {
        self.chars.get(self.i + k).copied()
    }

    fn rest_starts_with(&self, s: &str) -> bool {
        let mut rest = self.chars[self.i..].iter();
        s.chars().all(|c| rest.next() == Some(&c))
    }

    /// Appends an atom that a quantifier may follow.
    fn push_atom(&mut self, s: &str) {
        self.atom = Some(self.out.len());
        self.quantified = false;
        self.out.push_str(s);
        self.context_start = false;
    }

    /// Appends something no quantifier applies to (anchors).
    fn push_anchor(&mut self, s: &str) {
        self.atom = None;
        self.out.push_str(s);
        self.context_start = false;
    }

    /// The rope engine tests a zero-width capture after the match.
    /// With backreferences the engine can backtrack at the assertion.
    fn push_boundary(&mut self, kind: BoundaryKind) {
        if !self.backrefs {
            self.raw_groups += 1;
            self.boundaries.push((self.raw_groups, kind));
            self.push_anchor("()");
            return;
        }
        let mut items = word_items_for(&self.syntax.word_ascii);
        if matches!(kind, BoundaryKind::SymStart | BoundaryKind::SymEnd) {
            items.push_str(&symbol_items_for(
                &self.syntax.word_ascii,
                &self.syntax.symbol_ascii,
            ));
        }
        let word = class(&items, false);
        let start = format!("(?<!{word})(?={word})");
        let end = format!("(?<={word})(?!{word})");
        match kind {
            BoundaryKind::WordStart | BoundaryKind::SymStart => self.push_anchor(&start),
            BoundaryKind::WordEnd | BoundaryKind::SymEnd => self.push_anchor(&end),
            // Emacs also counts either buffer edge as a boundary.
            BoundaryKind::WordBound => self.push_anchor(&format!(r"(?:\A|\z|{start}|{end})")),
            BoundaryKind::NotWordBound => self.push_anchor(&format!(r"(?!\A|\z|{start}|{end})")),
        }
    }

    fn push_quantifier(&mut self, q: &str) {
        let start = self.atom.expect("a quantifier follows an atom");
        if self.quantified {
            // `a**` and the like: quantify the quantified atom.
            self.out.insert_str(start, "(?:");
            self.out.push(')');
        }
        self.out.push_str(q);
        self.quantified = true;
    }

    fn run(&mut self) -> Result<(), RegexError> {
        while let Some(c) = self.peek(0) {
            self.i += 1;
            match c {
                '^' if self.context_start => {
                    self.push_anchor("(?m:^)");
                }
                '$' if self.peek(0).is_none()
                    || self.rest_starts_with("\\)")
                    || self.rest_starts_with("\\|") =>
                {
                    self.push_anchor("(?m:$)");
                    self.context_start = false;
                }
                '*' | '+' | '?' if self.atom.is_some() => {
                    let mut q = c.to_string();
                    if self.peek(0) == Some('?') {
                        self.i += 1;
                        q.push('?');
                    }
                    self.push_quantifier(&q);
                }
                '.' => self.push_atom("."),
                '[' => {
                    let class = self.bracket()?;
                    self.push_atom(&class);
                }
                '\\' => self.backslash()?,
                c => self.push_atom(&lit(c)),
            }
        }
        if !self.open.is_empty() {
            return Err(RegexError::invalid("Unmatched ( or \\("));
        }
        Ok(())
    }

    fn backslash(&mut self) -> Result<(), RegexError> {
        let Some(d) = self.peek(0) else {
            return Err(RegexError::invalid("Trailing backslash"));
        };
        self.i += 1;
        match d {
            '(' => {
                let start = self.out.len();
                let before = self.groups;
                if self.peek(0) == Some('?') {
                    self.i += 1;
                    let mut num = String::new();
                    while let Some(n) = self.peek(0).filter(char::is_ascii_digit) {
                        num.push(n);
                        self.i += 1;
                    }
                    if self.peek(0) != Some(':') {
                        return Err(RegexError::invalid("Invalid preceding regular expression"));
                    }
                    self.i += 1;
                    if num.is_empty() {
                        self.out.push_str("(?:");
                    } else if num.parse::<usize>().ok() == Some(self.groups + 1) {
                        self.groups += 1;
                        self.raw_groups += 1;
                        self.user_groups.push(self.raw_groups);
                        self.out.push('(');
                    } else {
                        return Err(RegexError::unsupported("explicitly numbered groups"));
                    }
                } else {
                    self.groups += 1;
                    self.raw_groups += 1;
                    self.user_groups.push(self.raw_groups);
                    self.out.push('(');
                }
                self.open
                    .push((start, (self.groups > before).then_some(self.groups)));
                self.atom = None;
                self.context_start = true;
            }
            ')' => {
                let Some((start, _)) = self.open.pop() else {
                    return Err(RegexError::invalid("Unmatched ) or \\)"));
                };
                self.out.push(')');
                self.atom = Some(start);
                self.quantified = false;
                self.context_start = false;
            }
            '|' => {
                self.out.push('|');
                self.atom = None;
                self.context_start = true;
            }
            '{' if self.atom.is_some() => {
                let q = self.interval()?;
                self.push_quantifier(&q);
            }
            // With nothing to repeat, Emacs takes `\{` and `\}` literally.
            '{' | '}' => self.push_atom(&lit(d)),
            '1'..='9' => {
                let group = (d as u8 - b'0') as usize;
                if group > self.groups || self.open.iter().any(|&(_, g)| g == Some(group)) {
                    return Err(RegexError::invalid("Invalid back reference"));
                }
                self.backrefs = true;
                // Emacs reads a single digit, even before another digit.
                self.push_atom(&format!(r"(?:\{d})"));
            }
            '<' => self.push_boundary(BoundaryKind::WordStart),
            '>' => self.push_boundary(BoundaryKind::WordEnd),
            '_' => {
                match self.peek(0) {
                    Some('<') => self.push_boundary(BoundaryKind::SymStart),
                    Some('>') => self.push_boundary(BoundaryKind::SymEnd),
                    _ => return Err(RegexError::invalid("Invalid \\_ construct")),
                }
                self.i += 1;
            }
            'b' => self.push_boundary(BoundaryKind::WordBound),
            'B' => self.push_boundary(BoundaryKind::NotWordBound),
            'w' => self.push_atom(&class(&word_items_for(&self.syntax.word_ascii), false)),
            'W' => self.push_atom(&class(&word_items_for(&self.syntax.word_ascii), true)),
            's' | 'S' => {
                let Some(k) = self.peek(0) else {
                    return Err(RegexError::invalid("Premature end of regular expression"));
                };
                self.i += 1;
                let items = match k {
                    '-' | ' ' => whitespace_items().to_string(),
                    'w' => word_items_for(&self.syntax.word_ascii),
                    '_' => symbol_items_for(&self.syntax.word_ascii, &self.syntax.symbol_ascii),
                    '.' => punct_items(),
                    '(' => r"(\[{".into(),
                    ')' => r")\]}".into(),
                    '"' | '\\' | '/' | '$' | '\'' | '<' | '>' | '@' | '!' | '|' => {
                        return Err(RegexError::unsupported(&format!("the syntax class \\s{k}")));
                    }
                    _ => return Err(RegexError::invalid("Invalid syntax designator")),
                };
                self.push_atom(&class(&items, d == 'S'));
            }
            '`' => self.push_anchor(r"\A"),
            '\'' => self.push_anchor(r"\z"),
            '=' => return Err(RegexError::unsupported("\\= (point)")),
            'c' | 'C' => return Err(RegexError::unsupported("character categories (\\c, \\C)")),
            d => self.push_atom(&lit(d)),
        }
        Ok(())
    }

    /// `\{M,N\}` after its `\{`.
    fn interval(&mut self) -> Result<String, RegexError> {
        let mut min = String::new();
        let mut max = None::<String>;
        loop {
            match self.peek(0) {
                None => return Err(RegexError::invalid("Unmatched \\{")),
                Some(d) if d.is_ascii_digit() => {
                    match &mut max {
                        Some(m) => m.push(d),
                        None => min.push(d),
                    }
                    self.i += 1;
                }
                Some(',') if max.is_none() => {
                    max = Some(String::new());
                    self.i += 1;
                }
                Some('\\') if self.peek(1) == Some('}') => {
                    self.i += 2;
                    break;
                }
                Some('\\') if self.peek(1).is_none() => {
                    return Err(RegexError::invalid("Unmatched \\{"));
                }
                Some(_) => return Err(RegexError::invalid("Invalid content of \\{\\}")),
            }
        }
        let invalid = || RegexError::invalid("Invalid content of \\{\\}");
        let lo: u32 = if min.is_empty() {
            0
        } else {
            min.parse().map_err(|_| invalid())?
        };
        Ok(match max {
            None => format!("{{{lo}}}"),
            Some(m) if m.is_empty() => format!("{{{lo},}}"),
            Some(m) => {
                let hi: u32 = m.parse().map_err(|_| invalid())?;
                if hi < lo {
                    return Err(invalid());
                }
                format!("{{{lo},{hi}}}")
            }
        })
    }

    /// A bracket expression after its `[`. Backslash is literal inside,
    /// a `]` first is literal, and a reversed range matches nothing.
    fn bracket(&mut self) -> Result<String, RegexError> {
        let unmatched = || RegexError::invalid("Unmatched [ or [^");
        let mut negate = false;
        if self.peek(0) == Some('^') {
            negate = true;
            self.i += 1;
        }
        let mut items = String::new();
        let mut first = true;
        loop {
            let Some(c) = self.peek(0) else {
                return Err(unmatched());
            };
            if c == ']' && !first {
                self.i += 1;
                break;
            }
            first = false;
            if c == '[' && self.peek(1) == Some(':') {
                // `[:name:]`, if it is closed; otherwise a literal `[`.
                let rest: String = self.chars[self.i + 2..].iter().collect();
                if let Some(end) = rest.find(":]") {
                    let name = &rest[..end];
                    let Some(class) = posix_items(name) else {
                        return Err(RegexError::invalid("Invalid character class name"));
                    };
                    items.push('[');
                    items.push_str(&class);
                    items.push(']');
                    self.i += 2 + name.chars().count() + 2;
                    continue;
                }
            }
            self.i += 1;
            if self.peek(0) == Some('-') && self.peek(1).is_some_and(|d| d != ']') {
                let hi = self.peek(1).unwrap();
                self.i += 2;
                if hi >= c {
                    items.push_str(&format!("{}-{}", lit(c), lit(hi)));
                }
                continue;
            }
            items.push_str(&lit(c));
        }
        if items.is_empty() {
            // Only reversed ranges: nothing (or, negated, anything).
            return Ok(if negate {
                r"[\x{0}-\x{10FFFF}]".into()
            } else {
                r"[^\x{0}-\x{10FFFF}]".into()
            });
        }
        Ok(class(&items, negate))
    }
}

/// Whether `s` has no uppercase letters, as `isearch-no-upper-case-p`
/// decides: in a regexp, letters right after a backslash (`\W`) don't
/// count, and `[:upper:]` or `[:lower:]` counts as uppercase. With
/// `search-upper-case`, such a search folds case.
pub fn no_upper_case(s: &str, regexp: bool) -> bool {
    let mut quoted = false;
    for c in s.chars() {
        if regexp && c == '\\' {
            quoted = !quoted;
            continue;
        }
        if !quoted && c.to_lowercase().ne(std::iter::once(c)) {
            return false;
        }
        quoted = false;
    }
    !(regexp && (s.contains("[:upper:]") || s.contains("[:lower:]")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn general_categories() {
        assert_eq!(general_category('a'), ("Ll", "Letter, Lowercase"));
        assert_eq!(general_category('A').0, "Lu");
        assert_eq!(general_category('7').0, "Nd");
        assert_eq!(general_category(' ').0, "Zs");
        assert_eq!(general_category('→').0, "Sm");
        assert_eq!(general_category('€').0, "Sc");
        assert_eq!(general_category('\u{e000}').0, "Co");
        assert_eq!(general_category('\u{378}').0, "Cn");
    }

    fn tr(p: &str) -> String {
        translate(p).unwrap().pattern
    }

    #[test]
    fn translates_groups_and_specials() {
        assert_eq!(tr(r"\(a\|b\)"), "(a|b)");
        assert_eq!(tr(r"\(?:a\)"), "(?:a)");
        assert_eq!(tr(r"(a)"), r"\x{28}a\x{29}");
        assert_eq!(tr(r"a\{2,3\}"), "a{2,3}");
        assert_eq!(tr(r"a\{,3\}"), "a{0,3}");
        assert_eq!(tr(r"*a"), r"\x{2A}a");
        assert_eq!(tr(r"^a$"), "(?m:^)a(?m:$)");
        assert_eq!(tr(r"a^b$c"), r"a\x{5E}b\x{24}c");
        assert_eq!(tr(r"a**"), "(?:a*)*");
        assert_eq!(translate(r"\(a\)\(b\)").unwrap().groups, 2);
        assert!(translate(r"\(a\)\1").unwrap().backrefs);
        assert!(!translate(r"\\1").unwrap().backrefs);
        assert!(!translate(r"[\1]").unwrap().backrefs);
        assert_eq!(translate(r"[a").unwrap_err().message, "Unmatched [ or [^");
    }

    #[test]
    fn upper_case() {
        assert!(no_upper_case("foo", false));
        assert!(!no_upper_case("Foo", false));
        assert!(no_upper_case(r"foo\W", true));
        assert!(!no_upper_case(r"foo\W", false));
        assert!(!no_upper_case(r"foo\\W", true));
        assert!(!no_upper_case("[[:upper:]]", true));
    }
}
