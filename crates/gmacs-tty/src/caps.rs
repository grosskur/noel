//! Terminal capability detection: the environment, and the replies to the
//! queries sent at startup (design §14).

use gmacs_core::ColorDepth;
use termina::escape::csi::{
    Csi, DecModeSetting, DecPrivateMode, DecPrivateModeCode, Device, Keyboard, Mode,
};
use termina::escape::osc::{ColorOrQuery, DynamicColorNumber, Osc};

/// The queries sent at startup, in order: kitty keyboard flags (`CSI ? u`),
/// synchronized output (`DECRQM 2026`), the background color (OSC 11), and
/// primary device attributes (DA1). Every terminal answers DA1, so its reply
/// marks the end of the replies.
pub(crate) const QUERIES: &[u8] = b"\x1b[?u\x1b[?2026$p\x1b]11;?\x1b\\\x1b[c";

/// How many colors the terminal can show, from `COLORTERM` and `TERM`:
/// truecolor if `COLORTERM` is `truecolor` or `24bit` (or `TERM` names a
/// `-direct` terminfo entry), 256 colors if `TERM` contains `256color`,
/// otherwise the 8 ANSI colors.
pub fn color_depth_from_env(colorterm: Option<&str>, term: Option<&str>) -> ColorDepth {
    let colorterm = colorterm.unwrap_or("");
    let term = term.unwrap_or("");
    if colorterm.eq_ignore_ascii_case("truecolor")
        || colorterm.eq_ignore_ascii_case("24bit")
        || term.ends_with("-direct")
    {
        ColorDepth::TrueColor
    } else if term.contains("256color") {
        ColorDepth::TwoFiftySix
    } else {
        ColorDepth::Eight
    }
}

/// [`color_depth_from_env`] applied to the process environment.
pub(crate) fn detect_color_depth() -> ColorDepth {
    let colorterm = std::env::var("COLORTERM").ok();
    let term = std::env::var("TERM").ok();
    color_depth_from_env(colorterm.as_deref(), term.as_deref())
}

/// What the replies to [`QUERIES`] said, collected one event at a time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Probe {
    /// The terminal answered `CSI ? u`, so it speaks the kitty keyboard
    /// protocol.
    pub kitty_keyboard: bool,
    /// The terminal recognizes DEC mode 2026.
    pub synchronized_output: bool,
    /// The OSC 11 reply.
    pub background: Option<(u8, u8, u8)>,
    /// The DA1 reply arrived; there are no more replies to wait for.
    pub done: bool,
}

impl Probe {
    /// Takes one event read while waiting for replies. Returns true once the
    /// DA1 reply has arrived.
    pub(crate) fn feed(&mut self, event: &termina::Event) -> bool {
        match event {
            termina::Event::Csi(Csi::Keyboard(Keyboard::ReportFlags(_))) => {
                self.kitty_keyboard = true;
            }
            termina::Event::Csi(Csi::Mode(Mode::ReportDecPrivateMode {
                mode: DecPrivateMode::Code(DecPrivateModeCode::SynchronizedOutput),
                setting,
            })) => {
                // termina reports "permanently reset" (and the undefined 0)
                // as not recognized. Set or reset means the mode exists.
                self.synchronized_output =
                    matches!(setting, DecModeSetting::Set | DecModeSetting::Reset);
            }
            termina::Event::Csi(Csi::Device(Device::DeviceAttributes(()))) => {
                self.done = true;
            }
            event => {
                if let Some(rgb) = background_from_reply(event) {
                    self.background = Some(rgb);
                }
            }
        }
        self.done
    }
}

/// The color in an OSC 11 reply (`OSC 11 ; rgb:RRRR/GGGG/BBBB ST`, or the
/// short `rgb:RR/GG/BB` and `rgb:R/G/B` forms, ended by ST or BEL), scaled to
/// 8 bits per channel. termina's parser does the decoding.
pub(crate) fn background_from_reply(event: &termina::Event) -> Option<(u8, u8, u8)> {
    match event {
        termina::Event::Osc(Osc::ChangeDynamicColors(
            DynamicColorNumber::TextBackgroundColor,
            colors,
        )) => colors.iter().find_map(|c| match c {
            ColorOrQuery::Color(rgb) => Some((rgb.red, rgb.green, rgb.blue)),
            ColorOrQuery::Query => None,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use termina::Parser;

    fn probe(bytes: &[u8]) -> Probe {
        let mut parser = Parser::default();
        parser.parse(bytes, false);
        let mut probe = Probe::default();
        while let Some(ev) = parser.pop() {
            probe.feed(&ev);
        }
        probe
    }

    fn background(bytes: &[u8]) -> Option<(u8, u8, u8)> {
        let mut parser = Parser::default();
        parser.parse(bytes, false);
        let ev = parser.pop()?;
        background_from_reply(&ev)
    }

    #[test]
    fn osc11_replies() {
        assert_eq!(
            background(b"\x1b]11;rgb:1c1c/2828/ffff\x1b\\"),
            Some((0x1c, 0x28, 0xff))
        );
        assert_eq!(
            background(b"\x1b]11;rgb:0000/0000/0000\x07"),
            Some((0, 0, 0))
        );
        assert_eq!(
            background(b"\x1b]11;rgb:ff/80/00\x1b\\"),
            Some((255, 128, 0))
        );
        assert_eq!(background(b"\x1b]11;rgb:f/8/0\x1b\\"), Some((255, 136, 0)));
        assert_eq!(
            background(b"\x1b]11;rgb:fff/800/000\x1b\\"),
            Some((255, 127, 0))
        );
        // OSC 10 is the foreground, not the background.
        assert_eq!(background(b"\x1b]10;rgb:ffff/ffff/ffff\x1b\\"), None);
        // Malformed replies are dropped by the parser.
        assert_eq!(background(b"\x1b]11;rgb:zz/00/00\x1b\\"), None);
    }

    #[test]
    fn probe_replies() {
        assert_eq!(
            probe(b"\x1b[?1u\x1b[?2026;2$y\x1b]11;rgb:1c1c/1c1c/1c1c\x1b\\\x1b[?62;22c"),
            Probe {
                kitty_keyboard: true,
                synchronized_output: true,
                background: Some((0x1c, 0x1c, 0x1c)),
                done: true,
            }
        );
        // A terminal that only answers DA1.
        assert_eq!(
            probe(b"\x1b[?62;22c"),
            Probe {
                done: true,
                ..Probe::default()
            }
        );
        // DECRQM 2026 answered "not recognized".
        let p = probe(b"\x1b[?2026;0$y\x1b[?1;2c");
        assert!(!p.synchronized_output);
        assert!(p.done);
        // Kitty reports its current flags, which may be 0.
        assert!(probe(b"\x1b[?0u").kitty_keyboard);
        // Keys typed during startup are not replies.
        assert_eq!(probe(b"abc"), Probe::default());
    }

    #[test]
    fn query_bytes() {
        use termina::escape::osc::ColorOrQuery;
        let expected = format!(
            "{}{}{}{}",
            Csi::Keyboard(Keyboard::QueryFlags),
            Csi::Mode(Mode::QueryDecPrivateMode(DecPrivateMode::Code(
                DecPrivateModeCode::SynchronizedOutput
            ))),
            Osc::ChangeDynamicColors(
                DynamicColorNumber::TextBackgroundColor,
                vec![ColorOrQuery::Query]
            ),
            Csi::Device(Device::RequestPrimaryDeviceAttributes),
        );
        assert_eq!(QUERIES, expected.as_bytes());
    }

    #[test]
    fn color_depth() {
        use ColorDepth::*;
        assert_eq!(
            color_depth_from_env(Some("truecolor"), Some("xterm")),
            TrueColor
        );
        assert_eq!(color_depth_from_env(Some("24bit"), None), TrueColor);
        assert_eq!(
            color_depth_from_env(Some("truecolor"), Some("xterm-256color")),
            TrueColor
        );
        assert_eq!(color_depth_from_env(None, Some("xterm-direct")), TrueColor);
        assert_eq!(
            color_depth_from_env(None, Some("xterm-256color")),
            TwoFiftySix
        );
        assert_eq!(
            color_depth_from_env(Some(""), Some("tmux-256color")),
            TwoFiftySix
        );
        assert_eq!(color_depth_from_env(Some("yes"), Some("screen")), Eight);
        assert_eq!(color_depth_from_env(None, Some("xterm")), Eight);
        assert_eq!(color_depth_from_env(None, Some("linux")), Eight);
        assert_eq!(color_depth_from_env(None, None), Eight);
    }
}
