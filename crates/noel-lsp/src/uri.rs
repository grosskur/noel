//! `file:` URIs, the only kind noel understands (design §27.4).

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// The `file:` URI of an absolute path, percent-encoding every byte but
/// those `eglot--uri-path-allowed-chars` allows: the unreserved ones,
/// the sub-delimiters, `/` and `@` (`url-path-allowed-chars` without `:`
/// and `%`).
pub fn path_to_uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~!$&'()*+,;=@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The path of a `file:` URI, or `None` for another scheme or host.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri
        .strip_prefix("file://")
        .or_else(|| uri.strip_prefix("FILE://"))?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    // A query or fragment isn't part of the path.
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(hi << 4 | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(OsStr::from_bytes(&out)))
}

fn hex(c: u8) -> Option<u8> {
    (c as char).to_digit(16).map(|d| d as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for p in ["/a/b.go", "/tmp/a b/c#d.rs", "/é/ü.txt", "/x/%41"] {
            let u = path_to_uri(Path::new(p));
            assert_eq!(uri_to_path(&u).unwrap(), PathBuf::from(p), "{u}");
        }
        assert_eq!(
            path_to_uri(Path::new("/tmp/a b/é")),
            "file:///tmp/a%20b/%C3%A9"
        );
        // As eglot spells them: sub-delimiters and @ stay, : and % don't.
        assert_eq!(
            path_to_uri(Path::new("/c++/p (1)/a:b@c%d")),
            "file:///c++/p%20(1)/a%3Ab@c%25d"
        );
    }

    #[test]
    fn reads_other_spellings() {
        assert_eq!(
            uri_to_path("file://localhost/a/b").unwrap(),
            PathBuf::from("/a/b")
        );
        assert_eq!(
            uri_to_path("file:///a/%3a%3A").unwrap(),
            PathBuf::from("/a/::")
        );
        assert_eq!(uri_to_path("file:///a%+A").unwrap(), PathBuf::from("/a%+A"));
        assert_eq!(uri_to_path("jdt://contents/x"), None);
        assert_eq!(uri_to_path("file://host/a"), None);
    }
}
