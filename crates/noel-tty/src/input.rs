//! Translating termina's input events into noel [`Event`]s and [`Key`]s,
//! with the normalization Emacs uses on a text terminal (design §10.2).

use noel_core::{Event, Key, KeyCode, Mods};
use termina::event::{KeyCode as TKeyCode, KeyEvent, KeyEventKind, Modifiers};

/// Translates one termina event. Returns `None` for events the editor never
/// sees: key releases, keys noel has no name for, mouse events (the mouse
/// is off), and terminal replies that arrive after startup.
///
/// `kitty` says whether the kitty keyboard protocol is on; see
/// [`translate_key`].
pub fn translate_event(event: termina::Event, kitty: bool) -> Option<Event> {
    match event {
        termina::Event::Key(key) => translate_key(&key, kitty).map(Event::Key),
        termina::Event::Paste(text) => Some(Event::Paste(paste_text(text))),
        termina::Event::WindowResized(size) => Some(Event::Resize {
            cols: size.cols,
            rows: size.rows,
        }),
        termina::Event::FocusIn => Some(Event::FocusIn),
        termina::Event::FocusOut => Some(Event::FocusOut),
        termina::Event::Mouse(_)
        | termina::Event::Csi(_)
        | termina::Event::Osc(_)
        | termina::Event::Dcs(_) => None,
    }
}

/// Translates a key event to a [`Key`], finishing with [`Key::normalize`].
///
/// Releases are dropped and repeats count as presses. Alt (and kitty's
/// separate Meta) becomes `META`. termina reports the NUL byte as `C-SPC`;
/// it becomes `C-@`, as in Emacs on a terminal. Without the kitty protocol,
/// termina reports bytes 0x1c-0x1f as `C-4`..`C-7` (crossterm's naming);
/// they become `C-\`, `C-]`, `C-^` and `C-_`. With kitty, those keys arrive
/// as themselves and `C-4` really is `C-4`.
pub fn translate_key(key: &KeyEvent, kitty: bool) -> Option<Key> {
    if key.kind == KeyEventKind::Release {
        return None;
    }
    let mut mods = Mods::NONE;
    let m = key.modifiers;
    if m.contains(Modifiers::SHIFT) {
        mods |= Mods::SHIFT;
    }
    if m.intersects(Modifiers::ALT | Modifiers::META) {
        mods |= Mods::META;
    }
    if m.contains(Modifiers::CONTROL) {
        mods |= Mods::CTRL;
    }
    if m.contains(Modifiers::SUPER) {
        mods |= Mods::SUPER;
    }
    if m.contains(Modifiers::HYPER) {
        mods |= Mods::HYPER;
    }
    let code = match key.code {
        TKeyCode::Char(c) if mods.contains(Mods::CTRL) => KeyCode::Char(match c {
            // A shifted C-SPC can only come from kitty, so it stays C-S-SPC.
            ' ' if !mods.contains(Mods::SHIFT) => '@',
            '4' if !kitty => '\\',
            '5' if !kitty => ']',
            '6' if !kitty => '^',
            '7' if !kitty => '_',
            c => c,
        }),
        TKeyCode::Char(c) => KeyCode::Char(c),
        TKeyCode::Enter => KeyCode::Ret,
        TKeyCode::Tab => KeyCode::Tab,
        // `CSI Z`: S-TAB, which noel shows as Emacs does, `<backtab>`.
        TKeyCode::BackTab => {
            mods |= Mods::SHIFT;
            KeyCode::Tab
        }
        // Byte 0x7f; `normalize` makes it DEL.
        TKeyCode::Backspace => KeyCode::Backspace,
        TKeyCode::Escape => KeyCode::Esc,
        TKeyCode::Left => KeyCode::Left,
        TKeyCode::Right => KeyCode::Right,
        TKeyCode::Up => KeyCode::Up,
        TKeyCode::Down => KeyCode::Down,
        TKeyCode::Home => KeyCode::Home,
        TKeyCode::End => KeyCode::End,
        TKeyCode::PageUp => KeyCode::PageUp,
        TKeyCode::PageDown => KeyCode::PageDown,
        TKeyCode::Insert => KeyCode::Insert,
        TKeyCode::Delete => KeyCode::Delete,
        TKeyCode::Function(n) => KeyCode::F(n),
        TKeyCode::KeypadBegin
        | TKeyCode::CapsLock
        | TKeyCode::ScrollLock
        | TKeyCode::NumLock
        | TKeyCode::PrintScreen
        | TKeyCode::Pause
        | TKeyCode::Menu
        | TKeyCode::Null
        | TKeyCode::Media(_)
        | TKeyCode::Modifier(_) => return None,
    };
    Some(Key::new(code, mods).normalize())
}

/// Terminals send a pasted newline as CR, the byte the Return key sends.
/// Emacs's `xterm-paste` turns every CR back into LF; so does noel.
fn paste_text(text: String) -> String {
    if text.contains('\r') {
        text.replace('\r', "\n")
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use noel_core::describe_keys;
    use termina::Parser;

    /// Parses `bytes` as one read from the terminal and translates every
    /// event.
    fn events(bytes: &[u8], kitty: bool) -> Vec<Event> {
        let mut parser = Parser::default();
        parser.parse(bytes, false);
        let mut out = Vec::new();
        while let Some(ev) = parser.pop() {
            out.extend(translate_event(ev, kitty));
        }
        out
    }

    fn keys_with(bytes: &[u8], kitty: bool) -> String {
        let keys: Vec<Key> = events(bytes, kitty)
            .into_iter()
            .map(|ev| match ev {
                Event::Key(k) => k,
                other => panic!("expected only keys from {bytes:?}, got {other:?}"),
            })
            .collect();
        describe_keys(&keys)
    }

    fn keys(bytes: &[u8]) -> String {
        keys_with(bytes, false)
    }

    fn kitty(bytes: &[u8]) -> String {
        keys_with(bytes, true)
    }

    #[test]
    fn control_bytes() {
        assert_eq!(keys(b"\x18"), "C-x");
        assert_eq!(keys(b"\x18\x03"), "C-x C-c");
        assert_eq!(keys(b"\x07"), "C-g");
        assert_eq!(keys(b"\x00"), "C-@");
        assert_eq!(keys(b"\x7f"), "DEL");
        assert_eq!(keys(b"\x08"), "C-h");
        assert_eq!(keys(b"\x09"), "TAB");
        assert_eq!(keys(b"\x0d"), "RET");
        assert_eq!(keys(b"\x0a"), "C-j");
        assert_eq!(keys(b"\x1b"), "ESC");
        assert_eq!(keys(b"\x1c"), "C-\\");
        assert_eq!(keys(b"\x1d"), "C-]");
        assert_eq!(keys(b"\x1e"), "C-^");
        assert_eq!(keys(b"\x1f"), "C-_");
    }

    #[test]
    fn text() {
        assert_eq!(keys(b"abc"), "a b c");
        assert_eq!(keys(b" "), "SPC");
        assert_eq!(keys(b"A"), "A");
        assert_eq!(keys("é".as_bytes()), "é");
        assert_eq!(keys("É".as_bytes()), "É");
        assert_eq!(keys("中".as_bytes()), "中");
        assert_eq!(keys(b"!"), "!");
    }

    #[test]
    fn meta() {
        assert_eq!(keys(b"\x1bx"), "M-x");
        assert_eq!(keys(b"\x1bA"), "M-A");
        assert_eq!(keys(b"\x1b\x18"), "C-M-x");
        assert_eq!(keys(b"\x1b\x00"), "C-M-@");
        assert_eq!(keys(b"\x1b\x7f"), "M-DEL");
        assert_eq!(keys(b"\x1b%"), "M-%");
        assert_eq!(keys(b"\x1b\x1f"), "C-M-_");
    }

    #[test]
    fn function_keys() {
        assert_eq!(keys(b"\x1b[A"), "<up>");
        assert_eq!(keys(b"\x1b[B"), "<down>");
        assert_eq!(keys(b"\x1b[C"), "<right>");
        assert_eq!(keys(b"\x1b[D"), "<left>");
        assert_eq!(keys(b"\x1bOA"), "<up>");
        assert_eq!(keys(b"\x1b[H"), "<home>");
        assert_eq!(keys(b"\x1b[F"), "<end>");
        assert_eq!(keys(b"\x1b[1~"), "<home>");
        assert_eq!(keys(b"\x1b[4~"), "<end>");
        assert_eq!(keys(b"\x1b[2~"), "<insert>");
        assert_eq!(keys(b"\x1b[3~"), "<deletechar>");
        assert_eq!(keys(b"\x1b[5~"), "<prior>");
        assert_eq!(keys(b"\x1b[6~"), "<next>");
        assert_eq!(keys(b"\x1bOP"), "<f1>");
        assert_eq!(keys(b"\x1b[15~"), "<f5>");
        assert_eq!(keys(b"\x1b[24~"), "<f12>");
        assert_eq!(keys(b"\x1b[Z"), "<backtab>");
    }

    #[test]
    fn modified_function_keys() {
        assert_eq!(keys(b"\x1b[1;2C"), "S-<right>");
        assert_eq!(keys(b"\x1b[1;5A"), "C-<up>");
        assert_eq!(keys(b"\x1b[1;3D"), "M-<left>");
        assert_eq!(keys(b"\x1b[1;7B"), "C-M-<down>");
        assert_eq!(keys(b"\x1b[5;5~"), "C-<prior>");
        assert_eq!(keys(b"\x1b[3;3~"), "M-<deletechar>");
        assert_eq!(keys(b"\x1b[1;2P"), "S-<f1>");
    }

    #[test]
    fn kitty_keys() {
        assert_eq!(kitty(b"\x1b[59;5u"), "C-;");
        assert_eq!(kitty(b"\x1b[46;5u"), "C-.");
        assert_eq!(kitty(b"\x1b[44;5u"), "C-,");
        assert_eq!(kitty(b"\x1b[47;5u"), "C-/");
        assert_eq!(kitty(b"\x1b[13;5u"), "C-RET");
        assert_eq!(kitty(b"\x1b[13;2u"), "S-RET");
        assert_eq!(kitty(b"\x1b[120;5u"), "C-x");
        assert_eq!(kitty(b"\x1b[120;3u"), "M-x");
        assert_eq!(kitty(b"\x1b[120;7u"), "C-M-x");
        assert_eq!(kitty(b"\x1b[97;4u"), "M-A");
        assert_eq!(kitty(b"\x1b[97;6u"), "C-S-a");
        // With the shifted key reported too, it's the key typed.
        assert_eq!(kitty(b"\x1b[45:95;6u"), "C-_");
        assert_eq!(kitty(b"\x1b[53:37;4u"), "M-%");
        assert_eq!(kitty(b"\x1b[44:60;4u"), "M-<");
        assert_eq!(kitty(b"\x1b[53:37;8u"), "C-M-%");
        assert_eq!(kitty(b"\x1b[97:65;6u"), "C-S-a");
        assert_eq!(kitty(b"\x1b[97:65;4u"), "M-A");
        assert_eq!(kitty(b"\x1b[97;9u"), "s-a");
        assert_eq!(kitty(b"\x1b[27u"), "ESC");
        assert_eq!(kitty(b"\x1b[27;3u"), "M-ESC");
        assert_eq!(kitty(b"\x1b[32;5u"), "C-@");
        assert_eq!(kitty(b"\x1b[32;6u"), "C-S-SPC");
        assert_eq!(kitty(b"\x1b[52;5u"), "C-4");
        assert_eq!(kitty(b"\x1b[92;5u"), "C-\\");
        assert_eq!(kitty(b"\x1b[127;5u"), "C-DEL");
        assert_eq!(kitty(b"\x1b[9;5u"), "C-TAB");
        assert_eq!(kitty(b"\x1b[9;2u"), "<backtab>");
        // Emacs's terminal normalization still applies.
        assert_eq!(kitty(b"\x1b[105;5u"), "TAB");
        assert_eq!(kitty(b"\x1b[109;5u"), "RET");
        assert_eq!(kitty(b"\x1b[91;5u"), "ESC");
        // Keypad keys are the keys they stand for.
        assert_eq!(kitty(b"\x1b[57399u"), "0");
        assert_eq!(kitty(b"\x1b[57414u"), "RET");
    }

    #[test]
    fn kitty_event_types() {
        // `CSI code ; mods : type u` with type 1 press, 2 repeat, 3 release.
        assert_eq!(kitty(b"\x1b[97;1:1u"), "a");
        assert_eq!(kitty(b"\x1b[97;1:2u"), "a");
        assert_eq!(kitty(b"\x1b[97;1:3u"), "");
        assert_eq!(kitty(b"\x1b[97;5:3u"), "");
        // Modifier keys alone are not keys.
        assert_eq!(kitty(b"\x1b[57441;2u"), "");
    }

    #[test]
    fn paste() {
        assert_eq!(
            events(b"\x1b[200~hello\rworld\x1b[201~", false),
            vec![Event::Paste("hello\nworld".into())]
        );
        // Control bytes and escapes inside a paste are text, not keys.
        assert_eq!(
            events(b"\x1b[200~a\x18\x1b[Ab\x1b[201~x", false),
            vec![
                Event::Paste("a\x18\x1b[Ab".into()),
                Event::Key(Key::char('x'))
            ]
        );
    }

    #[test]
    fn focus() {
        assert_eq!(
            events(b"\x1b[I\x1b[O", false),
            vec![Event::FocusIn, Event::FocusOut]
        );
    }

    #[test]
    fn replies_are_not_keys() {
        for reply in [
            &b"\x1b[?1u"[..],
            b"\x1b[?0u",
            b"\x1b[?2026;2$y",
            b"\x1b[?2026;0$y",
            b"\x1b]11;rgb:0000/0000/0000\x1b\\",
            b"\x1b]11;rgb:ffff/ffff/ffff\x07",
            b"\x1b[?62;22c",
            b"\x1b[?1;2c",
            b"\x1b[12;40R",
        ] {
            assert_eq!(events(reply, false), vec![], "reply {reply:?}");
        }
        assert_eq!(
            keys(b"\x1b[?1u\x1b[?62;22cx"),
            "x",
            "keys after replies survive"
        );
    }

    #[test]
    fn resize() {
        let ev = termina::Event::WindowResized(termina::WindowSize {
            cols: 100,
            rows: 40,
            pixel_width: None,
            pixel_height: None,
        });
        assert_eq!(
            translate_event(ev, false),
            Some(Event::Resize {
                cols: 100,
                rows: 40
            })
        );
    }
}
