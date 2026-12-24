//! Decoding and encoding files (design §17.2). UTF-8 only; a BOM is removed
//! on load and written back on save; a file whose lines all end in CRLF is
//! held with LF only and written back with CRLF.

use std::io::{self, Write};

use ropey::Rope;

/// Line ending convention of a file.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Eol {
    #[default]
    Unix,
    Dos,
}

/// How a file's bytes map to buffer text.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FileFormat {
    pub eol: Eol,
    pub bom: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Decoded {
    pub text: String,
    pub format: FileFormat,
    /// False if the bytes were not valid UTF-8; `text` then has
    /// replacement characters and the buffer should be read-only.
    pub valid_utf8: bool,
}

const BOM: &[u8] = b"\xEF\xBB\xBF";

/// Decodes file contents.
pub fn decode(bytes: &[u8]) -> Decoded {
    decode_owned(bytes.to_vec())
}

/// Reuse the read buffer for valid UTF-8. In particular, opening a
/// Unix file needs no second full-size allocation before building the rope.
pub fn decode_owned(mut bytes: Vec<u8>) -> Decoded {
    let bom = bytes.starts_with(BOM);
    if bom {
        bytes.drain(..BOM.len());
    }
    let (text, valid_utf8) = match String::from_utf8(bytes) {
        Ok(s) => (s, true),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), false),
    };
    let dos = valid_utf8 && is_all_crlf(&text);
    let text = if dos {
        text.replace("\r\n", "\n")
    } else {
        text
    };
    Decoded {
        text,
        format: FileFormat {
            eol: if dos { Eol::Dos } else { Eol::Unix },
            bom,
        },
        valid_utf8,
    }
}

/// True if there is at least one newline and every newline follows a CR.
fn is_all_crlf(text: &str) -> bool {
    let mut any = false;
    for (i, _) in text.match_indices('\n') {
        if i == 0 || text.as_bytes()[i - 1] != b'\r' {
            return false;
        }
        any = true;
    }
    any
}

/// Writes `rope` in `format`.
pub fn encode(rope: &Rope, format: FileFormat, out: &mut impl Write) -> io::Result<()> {
    if format.bom {
        out.write_all(BOM)?;
    }
    for chunk in rope.chunks() {
        match format.eol {
            Eol::Unix => out.write_all(chunk.as_bytes())?,
            Eol::Dos => {
                let mut rest = chunk;
                while let Some(i) = rest.find('\n') {
                    out.write_all(&rest.as_bytes()[..i])?;
                    out.write_all(b"\r\n")?;
                    rest = &rest[i + 1..];
                }
                out.write_all(rest.as_bytes())?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(bytes: &[u8]) -> Decoded {
        let d = decode(bytes);
        let mut out = Vec::new();
        encode(&Rope::from_str(&d.text), d.format, &mut out).unwrap();
        assert_eq!(out, bytes, "round trip");
        d
    }

    #[test]
    fn formats() {
        let d = round_trip(b"a\nb\n");
        assert_eq!(
            d.format,
            FileFormat {
                eol: Eol::Unix,
                bom: false
            }
        );
        let d = round_trip(b"a\r\nb\r\n");
        assert_eq!(d.format.eol, Eol::Dos);
        assert_eq!(d.text, "a\nb\n");
        let d = round_trip(b"a\r\nb");
        assert_eq!(d.format.eol, Eol::Dos);
        let d = round_trip(b"a\r\nb\nc\r\n");
        assert_eq!(d.format.eol, Eol::Unix);
        assert_eq!(d.text, "a\r\nb\nc\r\n");
        let d = round_trip(b"\xEF\xBB\xBFhi\r\n");
        assert_eq!(
            d.format,
            FileFormat {
                eol: Eol::Dos,
                bom: true
            }
        );
        assert_eq!(d.text, "hi\n");
        let d = round_trip(b"");
        assert_eq!(d.text, "");
        let d = round_trip(b"no final newline");
        assert_eq!(d.format.eol, Eol::Unix);
        let d = round_trip(b"lone\rcr");
        assert_eq!(d.text, "lone\rcr");
    }

    #[test]
    fn owned_input_reuses_valid_bytes_and_preserves_mixed_endings() {
        let bytes = "café\r\n東京\n".as_bytes().to_vec();
        let start = bytes.as_ptr();
        let decoded = decode_owned(bytes);
        assert_eq!(decoded.text.as_ptr(), start);
        assert_eq!(decoded.text, "café\r\n東京\n");
        assert_eq!(decoded.format.eol, Eol::Unix);
        assert!(decoded.valid_utf8);
        assert_eq!(round_trip(b"\xef\xbb\xbf\r\r\n\r\n").text, "\r\n\n");
        let invalid = decode_owned(b"\xef\xbb\xbfa\xff\r\n".to_vec());
        assert!(invalid.format.bom && !invalid.valid_utf8);
        assert_eq!(invalid.text, "a\u{fffd}\r\n");
    }

    #[test]
    fn invalid_utf8() {
        let d = decode(b"a\xFFb\r\n");
        assert!(!d.valid_utf8);
        assert_eq!(d.text, "a\u{FFFD}b\r\n");
        assert_eq!(d.format.eol, Eol::Unix);
    }

    #[test]
    fn huge_single_line() {
        let bytes = vec![b'x'; 50 << 20];
        let d = round_trip(&bytes);
        assert_eq!(d.text.len(), 50 << 20);
    }
}
