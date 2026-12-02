//! Just enough of a compiled terminfo entry to answer what Emacs asks of
//! it for styled underlines: whether `TERM`'s entry has the extended
//! capability `Smulx` (a string) or `Su` (a boolean), as Emacs 30's
//! `term.c` checks before drawing wavy underlines (design §27.5).

use std::path::{Path, PathBuf};

/// The directories terminfo entries are looked up in, in ncurses's
/// order.
fn dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(t) = std::env::var_os("TERMINFO") {
        v.push(PathBuf::from(t));
    }
    if let Some(h) = std::env::var_os("HOME") {
        v.push(Path::new(&h).join(".terminfo"));
    }
    if let Some(ds) = std::env::var_os("TERMINFO_DIRS") {
        v.extend(std::env::split_paths(&ds).filter(|p| !p.as_os_str().is_empty()));
    }
    for d in [
        "/etc/terminfo",
        "/lib/terminfo",
        "/usr/share/terminfo",
        "/usr/lib/terminfo",
    ] {
        v.push(PathBuf::from(d));
    }
    v
}

/// The compiled entry for terminal `name`.
fn read_entry(name: &str) -> Option<Vec<u8>> {
    let first = name.chars().next()?;
    if name.contains('/') {
        return None;
    }
    for d in dirs() {
        for sub in [first.to_string(), format!("{:02x}", first as u32)] {
            if let Ok(b) = std::fs::read(d.join(&sub).join(name)) {
                return Some(b);
            }
        }
    }
    None
}

fn short(b: &[u8], at: usize) -> Option<i32> {
    let v = i16::from_le_bytes([*b.get(at)?, *b.get(at + 1)?]);
    Some(v as i32)
}

/// The names of an entry's extended capabilities.
fn extended_names(b: &[u8]) -> Option<Vec<String>> {
    let magic = short(b, 0)?;
    let num_size = match magic {
        0o432 => 2,
        0o1036 => 4,
        _ => return None,
    };
    let names = short(b, 2)? as usize;
    let bools = short(b, 4)? as usize;
    let nums = short(b, 6)? as usize;
    let strs = short(b, 8)? as usize;
    let table = short(b, 10)? as usize;
    let mut at = 12 + names + bools;
    at += at % 2;
    at += nums * num_size + strs * 2 + table;
    at += at % 2;
    if at + 10 > b.len() {
        return Some(Vec::new());
    }
    let ebools = short(b, at)? as usize;
    let enums = short(b, at + 2)? as usize;
    let estrs = short(b, at + 4)? as usize;
    let _offsets = short(b, at + 6)? as usize;
    let etable = short(b, at + 8)? as usize;
    at += 10 + ebools;
    at += at % 2;
    at += enums * num_size;
    // String value offsets, then name offsets, then the table: the
    // values, then the names, each NUL-terminated.
    let value_offsets = at;
    at += estrs * 2;
    let name_count = ebools + enums + estrs;
    at += name_count * 2;
    let table_bytes = b.get(at..at + etable)?;
    // The names start after the last string value.
    let mut values_end = 0;
    for i in 0..estrs {
        let off = short(b, value_offsets + i * 2)?;
        if off >= 0 {
            let s = off as usize;
            let e = table_bytes[s..]
                .iter()
                .position(|&c| c == 0)
                .map_or(table_bytes.len(), |p| s + p + 1);
            values_end = values_end.max(e);
        }
    }
    let names = &table_bytes[values_end..];
    Some(
        names
            .split(|&c| c == 0)
            .filter(|n| !n.is_empty())
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .collect(),
    )
}

/// Whether the terminfo entry for `term` has `Smulx` or `Su`.
pub fn styled_underlines(term: &str) -> bool {
    read_entry(term).is_some_and(|b| entry_styled_underlines(&b))
}

fn entry_styled_underlines(entry: &[u8]) -> bool {
    extended_names(entry).is_some_and(|names| names.iter().any(|n| n == "Smulx" || n == "Su"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_extended_capabilities() {
        // Compiled by tic from tests/terminfo/entries.ti. Installed
        // entries with the same terminal name vary by ncurses version.
        assert_eq!(
            extended_names(include_bytes!("../tests/terminfo/plain.bin")),
            Some(vec![])
        );
        assert_eq!(
            extended_names(include_bytes!("../tests/terminfo/smulx.bin")),
            Some(vec!["AX".into(), "U8".into(), "Smulx".into()])
        );
        assert_eq!(
            extended_names(include_bytes!("../tests/terminfo/su.bin")),
            Some(vec!["Su".into(), "U8".into(), "Ss".into()])
        );
        assert!(!entry_styled_underlines(include_bytes!(
            "../tests/terminfo/plain.bin"
        )));
        assert!(entry_styled_underlines(include_bytes!(
            "../tests/terminfo/smulx.bin"
        )));
        assert!(entry_styled_underlines(include_bytes!(
            "../tests/terminfo/su.bin"
        )));
    }

    #[test]
    fn rejects_missing_or_invalid_names() {
        assert!(!styled_underlines("noel-no-such-terminal"));
        assert!(!styled_underlines("../x"));
    }
}
