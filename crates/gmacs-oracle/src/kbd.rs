//! Keys in `kbd` notation, turned into the bytes a terminal sends for them
//! (design §24.5).
//!
//! The terminal oracle types each key into a pseudo-terminal the way an
//! xterm would, so only keys that a legacy terminal can send are accepted:
//! `C-a`..`C-z`, `C-@`/`C-SPC` (NUL), `C-_`/`C-/` (0x1f), `M-` as an `ESC`
//! prefix, the named keys `RET` `TAB` `LFD` `ESC` `SPC` `DEL` `NUL`, and the
//! function keys below with xterm's modifier encoding (`S-<right>` is
//! `ESC [ 1 ; 2 C`). Anything else, such as `C-<return>` or `C-%`, is an
//! error.

use std::fmt;

/// One key a terminal can send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermKey {
    /// The key as written in the case, for error messages.
    pub name: String,
    kind: KeyKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum KeyKind {
    /// Fixed bytes.
    Bytes(Vec<u8>),
    /// A cursor key whose unmodified form depends on DECCKM: `ESC [ A` in
    /// normal mode, `ESC O A` in application mode.
    Cursor(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KbdError(pub String);

impl fmt::Display for KbdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for KbdError {}

impl TermKey {
    /// The bytes to write for this key. `app_cursor` is the terminal's
    /// cursor-key mode (DECCKM), which Emacs turns on with `smkx`.
    pub fn bytes(&self, app_cursor: bool) -> Vec<u8> {
        match &self.kind {
            KeyKind::Bytes(b) => b.clone(),
            KeyKind::Cursor(c) => vec![0x1b, if app_cursor { b'O' } else { b'[' }, *c],
        }
    }
}

const SHIFT: u8 = 1;
const META: u8 = 2;
const CTRL: u8 = 4;

/// Parses keys in `kbd` notation into the keys to send, one entry per
/// event. A word without modifiers that isn't a key name, like `abc`, is a
/// sequence of characters.
pub fn parse_keys(keys: &str) -> Result<Vec<TermKey>, KbdError> {
    let mut out = Vec::new();
    for word in keys.split_whitespace() {
        parse_word(word, &mut out)?;
    }
    Ok(out)
}

/// Parses `keys` and returns the bytes for each key, with cursor keys in
/// normal (not application) mode.
pub fn kbd_to_bytes(keys: &str) -> Result<Vec<Vec<u8>>, KbdError> {
    Ok(parse_keys(keys)?.iter().map(|k| k.bytes(false)).collect())
}

fn parse_word(word: &str, out: &mut Vec<TermKey>) -> Result<(), KbdError> {
    let err = |why: &str| KbdError(format!("key {word:?}: {why}"));
    let (mods, base) = split_mods(word).map_err(|m| err(&m))?;
    let key = |kind| TermKey {
        name: word.to_string(),
        kind,
    };
    // `<C-up>` puts the modifiers inside the brackets.
    if let Some(inner) = base.strip_prefix('<').and_then(|b| b.strip_suffix('>')) {
        let (inner_mods, name) = split_mods(inner).map_err(|m| err(&m))?;
        out.push(key(
            function_key(mods | inner_mods, name).map_err(|m| err(&m))?
        ));
        return Ok(());
    }
    let named = match base {
        "NUL" => Some(0x00),
        "RET" => Some(0x0d),
        "LFD" => Some(0x0a),
        "TAB" => Some(0x09),
        "ESC" => Some(0x1b),
        "SPC" => Some(b' '),
        "DEL" => Some(0x7f),
        _ => None,
    };
    let mut chars = base.chars();
    let (code, single) = match (named, chars.next(), chars.next()) {
        (Some(b), _, _) => (Some(b as char), true),
        (None, Some(c), None) => (Some(c), true),
        _ => (None, false),
    };
    if !single {
        if mods != 0 {
            return Err(err("modifiers apply to a single key"));
        }
        // A plain word types its characters one at a time.
        for c in base.chars() {
            let mut b = [0; 4];
            out.push(TermKey {
                name: c.to_string(),
                kind: KeyKind::Bytes(c.encode_utf8(&mut b).as_bytes().to_vec()),
            });
        }
        return Ok(());
    }
    let c = code.unwrap();
    if mods & SHIFT != 0 {
        return Err(err("a terminal can't send shift with a character"));
    }
    let mut bytes = Vec::new();
    if mods & META != 0 {
        bytes.push(0x1b);
    }
    if mods & CTRL != 0 {
        let b = match c {
            ' ' | '@' => 0x00,
            'a'..='z' => c as u8 - b'a' + 1,
            '[' => 0x1b,
            '\\' => 0x1c,
            ']' => 0x1d,
            '^' => 0x1e,
            '_' | '/' => 0x1f,
            '?' => 0x7f,
            _ => return Err(err("a terminal can't send this control key")),
        };
        bytes.push(b);
    } else {
        let mut b = [0; 4];
        bytes.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
    }
    out.push(key(KeyKind::Bytes(bytes)));
    Ok(())
}

/// Splits `C-M-x` into its modifier bits and `x`.
fn split_mods(word: &str) -> Result<(u8, &str), String> {
    let mut mods = 0;
    let mut rest = word;
    while rest.len() > 2 && rest.as_bytes()[1] == b'-' {
        let bit = match rest.as_bytes()[0] {
            b'C' => CTRL,
            b'M' => META,
            b'S' => SHIFT,
            b'A' | b'H' | b's' => return Err("a terminal can't send alt, hyper or super".into()),
            _ => break,
        };
        mods |= bit;
        rest = &rest[2..];
    }
    Ok((mods, rest))
}

fn function_key(mods: u8, name: &str) -> Result<KeyKind, String> {
    // xterm's modifier parameter: 1 + shift(1) + alt(2) + ctrl(4).
    let m = 1 + mods;
    let csi = |s: String| KeyKind::Bytes(format!("\x1b[{s}").into_bytes());
    let cursor = |c: u8| {
        if mods == 0 {
            KeyKind::Cursor(c)
        } else {
            csi(format!("1;{m}{}", c as char))
        }
    };
    let tilde = |n: u8| {
        if mods == 0 {
            csi(format!("{n}~"))
        } else {
            csi(format!("{n};{m}~"))
        }
    };
    let ss3 = |c: char| {
        if mods == 0 {
            KeyKind::Bytes(format!("\x1bO{c}").into_bytes())
        } else {
            csi(format!("1;{m}{c}"))
        }
    };
    Ok(match name {
        "up" => cursor(b'A'),
        "down" => cursor(b'B'),
        "right" => cursor(b'C'),
        "left" => cursor(b'D'),
        "home" => cursor(b'H'),
        "end" => cursor(b'F'),
        "insert" => tilde(2),
        "deletechar" => tilde(3),
        "prior" => tilde(5),
        "next" => tilde(6),
        "f1" => ss3('P'),
        "f2" => ss3('Q'),
        "f3" => ss3('R'),
        "f4" => ss3('S'),
        "f5" => tilde(15),
        "f6" => tilde(17),
        "f7" => tilde(18),
        "f8" => tilde(19),
        "f9" => tilde(20),
        "f10" => tilde(21),
        "f11" => tilde(23),
        "f12" => tilde(24),
        "backtab" if mods == 0 => csi("Z".into()),
        "return" => return Err("a terminal sends RET; write RET".into()),
        "tab" => return Err("a terminal sends TAB; write TAB".into()),
        "escape" => return Err("a terminal sends ESC; write ESC".into()),
        "backspace" => return Err("a terminal sends DEL; write DEL".into()),
        "delete" => return Err("the Delete key is <deletechar> on a terminal".into()),
        _ => {
            return Err(format!(
                "a terminal can't send <{name}> with these modifiers"
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(keys: &str) -> Vec<Vec<u8>> {
        kbd_to_bytes(keys).unwrap()
    }

    #[test]
    fn control_and_meta() {
        assert_eq!(bytes("C-a C-z"), [b"\x01", b"\x1a"]);
        assert_eq!(bytes("C-@ C-SPC"), [b"\0", b"\0"]);
        assert_eq!(bytes("C-_ C-/"), [b"\x1f", b"\x1f"]);
        assert_eq!(bytes("M-x"), [b"\x1bx"]);
        assert_eq!(bytes("C-M-v M-C-v"), [b"\x1b\x16", b"\x1b\x16"]);
        assert_eq!(bytes("M-<"), [b"\x1b<"]);
        assert_eq!(
            bytes("M-DEL M-SPC C-M-SPC"),
            [b"\x1b\x7f", b"\x1b ", b"\x1b\0"]
        );
        assert_eq!(bytes("C-x ^ C-x }"), [b"\x18", b"^", b"\x18", b"}"]);
    }

    #[test]
    fn named_keys() {
        assert_eq!(
            bytes("RET TAB LFD ESC SPC DEL NUL"),
            [b"\r", b"\t", b"\n", b"\x1b", b" ", b"\x7f", b"\0"]
        );
    }

    #[test]
    fn words_are_characters() {
        assert_eq!(bytes("fi"), [b"f", b"i"]);
        assert_eq!(bytes("é"), ["é".as_bytes()]);
        assert_eq!(bytes("M-é"), ["\x1bé".as_bytes()]);
    }

    #[test]
    fn function_keys() {
        assert_eq!(bytes("<prior> <next>"), [b"\x1b[5~", b"\x1b[6~"]);
        assert_eq!(bytes("<up> <home>"), [b"\x1b[A", b"\x1b[H"]);
        assert_eq!(bytes("<deletechar> <insert>"), [b"\x1b[3~", b"\x1b[2~"]);
        assert_eq!(
            bytes("<f1> <f5> <f12>"),
            [&b"\x1bOP"[..], b"\x1b[15~", b"\x1b[24~"]
        );
        assert_eq!(bytes("S-<right>"), [b"\x1b[1;2C"]);
        assert_eq!(bytes("M-<up>"), [b"\x1b[1;3A"]);
        assert_eq!(bytes("C-<up> <C-up>"), [b"\x1b[1;5A", b"\x1b[1;5A"]);
        assert_eq!(bytes("C-M-<down>"), [b"\x1b[1;7B"]);
        assert_eq!(bytes("C-<prior> S-<f1>"), [&b"\x1b[5;5~"[..], b"\x1b[1;2P"]);
        assert_eq!(bytes("<backtab>"), [b"\x1b[Z"]);
    }

    #[test]
    fn application_cursor_mode() {
        let keys = parse_keys("<up> <end> S-<up> <prior>").unwrap();
        let app: Vec<_> = keys.iter().map(|k| k.bytes(true)).collect();
        assert_eq!(app, [&b"\x1bOA"[..], b"\x1bOF", b"\x1b[1;2A", b"\x1b[5~"]);
    }

    #[test]
    fn rejects_keys_a_terminal_cant_send() {
        for k in [
            "C-%",
            "C-1",
            "C-A",
            "S-a",
            "C-RET",
            "C-M-S-v",
            "s-a",
            "H-a",
            "<return>",
            "<backspace>",
            "<delete>",
            "C-<return>",
            "<f13>",
            "S-<backtab>",
            "C-ab",
            "C-é",
        ] {
            assert!(parse_keys(k).is_err(), "{k} should be rejected");
        }
    }
}
