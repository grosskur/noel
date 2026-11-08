//! Keys and key sequences, written in Emacs's `kbd` notation (design §10.1).

use std::fmt;

use smallvec::SmallVec;

/// Modifier bits of a key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct Mods(u8);

impl Mods {
    pub const NONE: Mods = Mods(0);
    pub const CTRL: Mods = Mods(1);
    pub const META: Mods = Mods(2);
    pub const SHIFT: Mods = Mods(4);
    pub const SUPER: Mods = Mods(8);
    pub const HYPER: Mods = Mods(16);
    pub const ALT: Mods = Mods(32);

    pub const fn contains(self, other: Mods) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn union(self, other: Mods) -> Mods {
        Mods(self.0 | other.0)
    }

    pub const fn without(self, other: Mods) -> Mods {
        Mods(self.0 & !other.0)
    }
}

impl std::ops::BitOr for Mods {
    type Output = Mods;
    fn bitor(self, rhs: Mods) -> Mods {
        self.union(rhs)
    }
}

impl std::ops::BitOrAssign for Mods {
    fn bitor_assign(&mut self, rhs: Mods) {
        *self = self.union(rhs);
    }
}

impl fmt::Debug for Mods {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = String::new();
        push_mods(&mut s, *self);
        write!(f, "Mods({s})")
    }
}

/// The base of a key, without modifiers.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum KeyCode {
    Char(char),
    Ret,
    Tab,
    Esc,
    /// DEL, which the backspace key sends on a terminal.
    Del,
    Backspace,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    /// `<prior>`.
    PageUp,
    /// `<next>`.
    PageDown,
    Insert,
    /// `<deletechar>`.
    Delete,
    F(u8),
}

/// One key press: a base key plus modifiers.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub code: KeyCode,
    pub mods: Mods,
}

/// A key sequence such as `C-x C-f`.
pub type KeySeq = SmallVec<[Key; 4]>;

impl Key {
    pub const fn new(code: KeyCode, mods: Mods) -> Key {
        Key { code, mods }
    }

    pub const fn plain(code: KeyCode) -> Key {
        Key {
            code,
            mods: Mods::NONE,
        }
    }

    pub const fn char(c: char) -> Key {
        Key {
            code: KeyCode::Char(c),
            mods: Mods::NONE,
        }
    }

    pub const fn ctrl(c: char) -> Key {
        Key {
            code: KeyCode::Char(c),
            mods: Mods::CTRL,
        }
    }

    pub const fn meta(c: char) -> Key {
        Key {
            code: KeyCode::Char(c),
            mods: Mods::META,
        }
    }

    /// Applies the normalization Emacs uses on a text terminal (design §10.2):
    /// `C-i` is `TAB`, `C-m` is `RET`, `C-[` is `ESC`, a shifted letter is the
    /// uppercase letter, `C-A` is `C-S-a`, and `<backspace>` is `DEL`.
    pub fn normalize(self) -> Key {
        let Key { code, mut mods } = self;
        let code = match code {
            KeyCode::Char(c) if mods.contains(Mods::CTRL) => {
                let lower = c.to_ascii_lowercase();
                match lower {
                    'i' if !mods.contains(Mods::SHIFT) && c == 'i' => {
                        mods = mods.without(Mods::CTRL);
                        KeyCode::Tab
                    }
                    'm' if !mods.contains(Mods::SHIFT) && c == 'm' => {
                        mods = mods.without(Mods::CTRL);
                        KeyCode::Ret
                    }
                    '[' => {
                        mods = mods.without(Mods::CTRL);
                        KeyCode::Esc
                    }
                    _ if c.is_ascii_uppercase() => {
                        mods |= Mods::SHIFT;
                        KeyCode::Char(lower)
                    }
                    _ => KeyCode::Char(c),
                }
            }
            KeyCode::Char(c) if mods.contains(Mods::SHIFT) && c.is_alphabetic() => {
                mods = mods.without(Mods::SHIFT);
                let mut up = c.to_uppercase();
                match (up.next(), up.next()) {
                    (Some(u), None) => KeyCode::Char(u),
                    _ => KeyCode::Char(c),
                }
            }
            KeyCode::Backspace => KeyCode::Del,
            other => other,
        };
        Key { code, mods }
    }

    /// The character this key inserts with `self-insert-command`, if any.
    pub fn insertable_char(self) -> Option<char> {
        match self.code {
            KeyCode::Char(c) if self.mods.is_empty() && !c.is_control() => Some(c),
            _ => None,
        }
    }

    /// The key with META removed, if it had META. Used to treat `M-x` as
    /// `ESC x` during lookup.
    pub fn strip_meta(self) -> Option<Key> {
        self.mods.contains(Mods::META).then(|| Key {
            code: self.code,
            mods: self.mods.without(Mods::META),
        })
    }

    pub fn with_mods(self, mods: Mods) -> Key {
        Key {
            code: self.code,
            mods: self.mods | mods,
        }
    }

    pub fn is_shifted_motion(self) -> bool {
        self.mods.contains(Mods::SHIFT)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A terminal's `CSI Z`, which Emacs reads as `<backtab>`.
        if self.code == KeyCode::Tab && self.mods == Mods::SHIFT {
            return f.write_str("<backtab>");
        }
        let mut s = String::new();
        push_mods(&mut s, self.mods);
        match self.code {
            KeyCode::Char(' ') => s.push_str("SPC"),
            KeyCode::Char(c) => s.push(c),
            KeyCode::Ret => s.push_str("RET"),
            KeyCode::Tab => s.push_str("TAB"),
            KeyCode::Esc => s.push_str("ESC"),
            KeyCode::Del => s.push_str("DEL"),
            other => {
                s.push('<');
                s.push_str(&function_key_name(other));
                s.push('>');
            }
        }
        f.write_str(&s)
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Key({self})")
    }
}

/// Modifier prefixes in Emacs's `key-description` order.
fn push_mods(s: &mut String, mods: Mods) {
    for (m, p) in [
        (Mods::ALT, "A-"),
        (Mods::CTRL, "C-"),
        (Mods::HYPER, "H-"),
        (Mods::META, "M-"),
        (Mods::SHIFT, "S-"),
        (Mods::SUPER, "s-"),
    ] {
        if mods.contains(m) {
            s.push_str(p);
        }
    }
}

fn function_key_name(code: KeyCode) -> String {
    match code {
        KeyCode::Backspace => "backspace".into(),
        KeyCode::Up => "up".into(),
        KeyCode::Down => "down".into(),
        KeyCode::Left => "left".into(),
        KeyCode::Right => "right".into(),
        KeyCode::Home => "home".into(),
        KeyCode::End => "end".into(),
        KeyCode::PageUp => "prior".into(),
        KeyCode::PageDown => "next".into(),
        KeyCode::Insert => "insert".into(),
        KeyCode::Delete => "deletechar".into(),
        KeyCode::F(n) => format!("f{n}"),
        KeyCode::Char(_) | KeyCode::Ret | KeyCode::Tab | KeyCode::Esc | KeyCode::Del => {
            unreachable!("not a function key")
        }
    }
}

fn function_key_from_name(name: &str) -> Option<KeyCode> {
    Some(match name {
        "backspace" => KeyCode::Backspace,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "prior" | "pageup" => KeyCode::PageUp,
        "next" | "pagedown" => KeyCode::PageDown,
        "insert" | "insertchar" => KeyCode::Insert,
        "deletechar" | "delete" => KeyCode::Delete,
        "return" => KeyCode::Ret,
        "tab" => KeyCode::Tab,
        "escape" => KeyCode::Esc,
        _ => {
            let n = name.strip_prefix('f')?.parse::<u8>().ok()?;
            if (1..=63).contains(&n) {
                KeyCode::F(n)
            } else {
                return None;
            }
        }
    })
}

/// An error from [`parse_keys`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyParseError(pub String);

impl fmt::Display for KeyParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid key description: {}", self.0)
    }
}

impl std::error::Error for KeyParseError {}

/// Parses a key sequence in `kbd` notation, e.g. `"C-x C-f"`, `"M-%"`,
/// `"C-M-<up>"`, `"RET"`. A word with no modifiers that isn't a key name is
/// a sequence of characters, as in `kbd`: `"abc"` is `a b c`.
pub fn parse_keys(s: &str) -> Result<KeySeq, KeyParseError> {
    let mut keys = KeySeq::new();
    for word in s.split_whitespace() {
        parse_word(word, &mut keys)?;
    }
    Ok(keys)
}

/// Parses exactly one key.
pub fn parse_key(s: &str) -> Result<Key, KeyParseError> {
    let keys = parse_keys(s)?;
    if keys.len() == 1 {
        Ok(keys[0])
    } else {
        Err(KeyParseError(s.to_string()))
    }
}

fn parse_word(word: &str, keys: &mut KeySeq) -> Result<(), KeyParseError> {
    let err = || KeyParseError(word.to_string());
    // A terminal's name for S-TAB, which is how noel shows it.
    if word == "<backtab>" {
        keys.push(Key::new(KeyCode::Tab, Mods::SHIFT));
        return Ok(());
    }
    // `<C-up>` style: modifiers inside the brackets.
    if word.len() > 2 && word.starts_with('<') && word.ends_with('>') {
        let inner = &word[1..word.len() - 1];
        let (mods, rest) = split_mods(inner);
        let code = function_key_from_name(rest).ok_or_else(err)?;
        keys.push(Key::new(code, mods).normalize());
        return Ok(());
    }
    let (mods, rest) = split_mods(word);
    if rest.is_empty() {
        return Err(err());
    }
    let named = match rest {
        "RET" => Some(Key::plain(KeyCode::Ret)),
        "TAB" => Some(Key::plain(KeyCode::Tab)),
        "ESC" => Some(Key::plain(KeyCode::Esc)),
        "DEL" => Some(Key::plain(KeyCode::Del)),
        "SPC" => Some(Key::char(' ')),
        "LFD" => Some(Key::ctrl('j')),
        "NUL" => Some(Key::ctrl('@')),
        _ if rest.len() > 2 && rest.starts_with('<') && rest.ends_with('>') => {
            let code = function_key_from_name(&rest[1..rest.len() - 1]).ok_or_else(err)?;
            Some(Key::plain(code))
        }
        _ => None,
    };
    if let Some(k) = named {
        keys.push(k.with_mods(mods).normalize());
        return Ok(());
    }
    let mut chars = rest.chars();
    let first = chars.next().ok_or_else(err)?;
    if chars.as_str().is_empty() {
        keys.push(Key::new(KeyCode::Char(first), mods).normalize());
        Ok(())
    } else if mods.is_empty() {
        for c in rest.chars() {
            keys.push(Key::char(c));
        }
        Ok(())
    } else {
        Err(err())
    }
}

/// Splits leading `C-`, `M-`, ... prefixes. A word that is only a modifier
/// letter followed by a dash, like `-` or `C--`, keeps its last dash.
fn split_mods(mut s: &str) -> (Mods, &str) {
    let mut mods = Mods::NONE;
    loop {
        let b = s.as_bytes();
        if b.len() < 3 || b[1] != b'-' {
            return (mods, s);
        }
        let m = match b[0] {
            b'C' => Mods::CTRL,
            b'M' => Mods::META,
            b'S' => Mods::SHIFT,
            b's' => Mods::SUPER,
            b'H' => Mods::HYPER,
            b'A' => Mods::ALT,
            _ => return (mods, s),
        };
        mods |= m;
        s = &s[2..];
    }
}

/// Prints a key sequence as Emacs's `key-description` does.
pub fn describe_keys(keys: &[Key]) -> String {
    let mut out = String::new();
    for (i, k) in keys.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&k.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rt(s: &str) -> String {
        describe_keys(&parse_keys(s).unwrap())
    }

    #[test]
    fn round_trips() {
        for s in [
            "C-x C-f",
            "M-%",
            "C-M-%",
            "RET",
            "TAB",
            "SPC",
            "DEL",
            "ESC ESC ESC",
            "<up>",
            "<prior>",
            "<next>",
            "<f3>",
            "C-x 4 f",
            "C-M-S-v",
            "C-@",
            "C-SPC",
            "M-<up>",
            "S-<right>",
            "C--",
            "M--",
            "C-x -",
            "-",
            "<deletechar>",
            "C-_",
            "C-/",
            "C-x `",
        ] {
            assert_eq!(rt(s), s, "round trip of {s}");
        }
    }

    #[test]
    fn normalizes() {
        assert_eq!(rt("C-i"), "TAB");
        assert_eq!(rt("C-m"), "RET");
        assert_eq!(rt("C-["), "ESC");
        assert_eq!(rt("S-a"), "A");
        assert_eq!(rt("<C-up>"), "C-<up>");
        assert_eq!(rt("<backspace>"), "DEL");
        assert_eq!(rt("abc"), "a b c");
        assert_eq!(rt("C-M-x"), "C-M-x");
        assert_eq!(rt("M-C-x"), "C-M-x");
    }

    #[test]
    fn rejects() {
        assert!(parse_keys("C-abc").is_err());
        assert!(parse_keys("<nosuchkey>").is_err());
    }
}
