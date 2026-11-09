//! Language server positions (design §27.3): the changes a text keeps for
//! a server, applied to a plain string the way a server applies them, in
//! each column unit, must give the text's own contents, which is the LSP
//! client's central invariant (§27.12).

use noel_text::{ColumnUnit, LspChanges, Rope, Text};
use proptest::prelude::*;

/// The byte offset of LSP position `line`, `col` in `s`, counted in
/// `unit`, as a server finds it.
fn offset(s: &str, line: usize, col: usize, unit: ColumnUnit) -> usize {
    let mut start = 0;
    for _ in 0..line {
        match s[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return s.len(),
        }
    }
    let end = s[start..].find('\n').map_or(s.len(), |i| start + i);
    let mut n = 0;
    for (i, c) in s[start..end].char_indices() {
        if n >= col {
            return start + i;
        }
        n += match unit {
            ColumnUnit::Utf8 => c.len_utf8(),
            ColumnUnit::Utf16 => c.len_utf16(),
            ColumnUnit::Utf32 => 1,
        };
    }
    end
}

#[derive(Clone, Debug)]
enum Op {
    Edit {
        at: f64,
        len: usize,
        text: String,
    },
    /// The server is told of what changed so far.
    Send,
    /// The text is replaced wholesale, as loading a file does.
    Reset(String),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => (0.0..=1.0, 0..6usize, "[a-bé\n🦀]{0,5}")
            .prop_map(|(at, len, text)| Op::Edit { at, len, text }),
        2 => Just(Op::Send),
        1 => "[a-c\n]{0,8}".prop_map(Op::Reset),
    ]
}

fn boundary(s: &str, at: f64) -> usize {
    let mut p = (s.len() as f64 * at) as usize;
    while !s.is_char_boundary(p) {
        p -= 1;
    }
    p
}

fn range_end(s: &str, start: usize, len: usize) -> usize {
    s[start..]
        .char_indices()
        .nth(len)
        .map_or(s.len(), |(i, _)| start + i)
}

fn unit() -> impl Strategy<Value = ColumnUnit> {
    prop_oneof![
        Just(ColumnUnit::Utf8),
        Just(ColumnUnit::Utf16),
        Just(ColumnUnit::Utf32),
    ]
}

/// Tells `server` what `t` kept, as a server applies `didChange`.
fn send(t: &mut Text, server: &mut String, unit: ColumnUnit) {
    match t.take_lsp_changes().unwrap() {
        LspChanges::Full => *server = t.to_string_lossless(),
        LspChanges::Incremental(changes) => {
            for c in changes {
                let a = offset(server, c.start.0, c.start.1, unit);
                let b = offset(server, c.end.0, c.end.1, unit);
                assert!(a <= b);
                server.replace_range(a..b, &c.text);
            }
        }
    }
}

proptest! {
    #[test]
    fn kept_changes_replay_on_the_server(
        init in "[a-c🦀é\n]{0,30}",
        ops in prop::collection::vec(op(), 0..30),
        unit in unit(),
    ) {
        let mut t = Text::from_str(&init);
        t.track_lsp_changes(Some(unit));
        let mut server = init.clone();
        for op in &ops {
            match op {
                Op::Edit { at, len, text } => {
                    let s = t.to_string_lossless();
                    let start = boundary(&s, *at);
                    let end = range_end(&s, start, *len);
                    t.replace(start..end, text).unwrap();
                }
                Op::Send => send(&mut t, &mut server, unit),
                Op::Reset(s) => t.reset(Rope::from_str(s)),
            }
        }
        send(&mut t, &mut server, unit);
        prop_assert_eq!(server, t.to_string_lossless());
        prop_assert!(!t.lsp_changes_pending());
    }

    #[test]
    fn positions_round_trip(s in "[a-c🦀é\n]{0,30}", unit in unit()) {
        let t = Text::from_str(&s);
        let mut pos = 0;
        loop {
            let (line, col) = t.lsp_position(pos, unit);
            prop_assert_eq!(t.from_lsp_position(line, col, unit), pos);
            prop_assert_eq!(offset(&s, line, col, unit), pos);
            if pos == t.len() {
                break;
            }
            pos = t.next_char_pos(pos);
        }
    }
}

#[test]
fn clamps_past_line_ends_and_inside_characters() {
    let t = Text::from_str("a🦀b\nxy");
    assert_eq!(t.from_lsp_position(0, 99, ColumnUnit::Utf16), 6);
    assert_eq!(t.from_lsp_position(5, 0, ColumnUnit::Utf16), t.len());
    // The crab is two UTF-16 code units and four bytes: inside it means
    // its start.
    assert_eq!(t.from_lsp_position(0, 2, ColumnUnit::Utf16), 1);
    assert_eq!(t.from_lsp_position(0, 3, ColumnUnit::Utf16), 5);
    assert_eq!(t.from_lsp_position(0, 3, ColumnUnit::Utf8), 1);
    assert_eq!(t.from_lsp_position(0, 2, ColumnUnit::Utf32), 5);
    assert_eq!(t.lsp_position(5, ColumnUnit::Utf16), (0, 3));
    assert_eq!(t.lsp_position(5, ColumnUnit::Utf32), (0, 2));
    assert_eq!(t.lsp_position(8, ColumnUnit::Utf8), (1, 1));
}

#[test]
fn untracked_text_keeps_nothing() {
    let mut t = Text::from_str("abc");
    t.replace(0..1, "x").unwrap();
    assert_eq!(t.take_lsp_changes(), None);
    t.track_lsp_changes(Some(ColumnUnit::Utf8));
    assert_eq!(t.take_lsp_changes(), Some(LspChanges::Incremental(vec![])));
}
