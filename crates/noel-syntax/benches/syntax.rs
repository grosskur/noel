//! Syntax benchmarks (design §23): the incremental reparse after typing
//! one character, highlighting one 100-row screen, and the search for
//! the bracket that a closing one typed matches, in 100 KB and 2 MB
//! files made of a sample repeated. Run with `just bench`. The budgets
//! are under 5 ms per reparse and under 1 ms per screen.
//!
//! Tree-sitter's reparse takes time in proportion to the number of
//! top-level items, so a 2 MB file of thousands of small items is a worst
//! case.

use std::hint::black_box;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use noel_syntax::{Lang, Structure, SyntaxState, highlight};
use noel_text::Text;

/// A tiny deterministic PRNG, so runs are comparable.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

const SAMPLES: &[(Lang, &str, &str)] = &[
    (
        Lang::Rust,
        "rust",
        include_str!("../../../tests/highlight/samples/ring.rs"),
    ),
    (
        Lang::Go,
        "go",
        include_str!("../../../tests/highlight/samples/cache.go"),
    ),
    (
        Lang::Tsx,
        "tsx",
        include_str!("../../../tests/highlight/samples/TaskList.tsx"),
    ),
];

/// The mean, median and 99th percentile of `times`.
fn report(name: &str, mut times: Vec<Duration>, extra: &str) {
    times.sort();
    let mean = times.iter().sum::<Duration>() / times.len() as u32;
    let p50 = times[times.len() / 2];
    let p99 = times[times.len() * 99 / 100];
    println!(
        "{name:<34} {:>5} runs  mean {mean:>9.2?}  p50 {p50:>9.2?}  p99 {p99:>9.2?}{extra}",
        times.len()
    );
}

/// A random place between two lowercase letters, so that typing there
/// edits a name and the file stays valid.
fn in_a_name(rng: &mut Rng, text: &Text) -> usize {
    loop {
        let p = text.rope().floor_char_boundary(rng.below(text.len()));
        let lower = |c: Option<char>| c.is_some_and(|c| c.is_ascii_lowercase());
        if lower(text.char_before(p)) && lower(text.char_at(p)) {
            return p;
        }
    }
}

/// Wait on the same notification that wakes the command loop. More
/// than one worker may be needed if typing outpaced a snapshot.
fn settle(state: &mut SyntaxState, text: &Text, ready: &mpsc::Receiver<()>) {
    while !state.is_current() {
        assert!(state.is_parsing());
        ready.recv_timeout(Duration::from_secs(30)).unwrap();
        state.poll(text);
    }
}

/// Time the editor's synchronous work separately from the time until a
/// current tree is available. Start the next trial with a current tree.
fn edits(
    name: &str,
    state: &mut SyntaxState,
    text: &mut Text,
    ready: &mpsc::Receiver<()>,
    burst: bool,
) {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut times = Vec::new();
    let mut background = Vec::new();
    let mut pending = 0;
    for _ in 0..if burst { 50 } else { 250 } {
        let p = in_a_name(&mut rng, text);
        // Type a name and erase it without waiting between keys. The
        // first space breaks a token, forcing a parse even in Rust/Go.
        let keys = if burst { " tmp" } else { "x" };
        for i in 0..2 * keys.len() {
            if i < keys.len() {
                text.insert(p + i, &keys[i..i + 1]).unwrap();
            } else {
                let end = p + 2 * keys.len() - i;
                text.delete(end - 1..end).unwrap();
            }
            let start = Instant::now();
            state.update_for_display(text);
            times.push(start.elapsed());
            if !state.is_current() {
                pending += 1;
                if !burst || i + 1 == 2 * keys.len() {
                    settle(state, text, ready);
                    background.push(start.elapsed());
                }
            }
        }
    }
    let kind = if burst { "burst" } else { "reparse" };
    report(
        &format!("{name}: {kind}"),
        times,
        &format!("  ({pending} pending)"),
    );
    if !background.is_empty() {
        report(&format!("{name}: {kind} to current"), background, "");
    }
}

fn main() {
    for &(lang, name, sample) in SAMPLES {
        for (size, label) in [(100 << 10, "100 KB"), (2 << 20, "2 MB")] {
            let mut text = Text::from_str(&sample.repeat(size / sample.len() + 1));
            let mut state = SyntaxState::new(lang);
            let (tx, ready) = mpsc::channel();
            state.set_notifier(Arc::new(move || {
                let _ = tx.send(());
            }));
            let start = Instant::now();
            state.update_for_display(&text);
            settle(&mut state, &text, &ready);
            println!(
                "{:<34} {:>9.2?}",
                format!("{name} {label}: first parse"),
                start.elapsed()
            );

            let file = format!("{name} {label}");
            edits(&file, &mut state, &mut text, &ready, false);
            edits(&file, &mut state, &mut text, &ready, true);

            let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
            // A screen: 100 rows from a random line.
            let lines = text.line_count();
            let mut times = Vec::new();
            for _ in 0..1000 {
                let first = rng.below(lines - 100);
                let range = text.line_start(first)..text.line_start(first + 100);
                let start = Instant::now();
                black_box(highlight(&state, &text, range));
                times.push(start.elapsed());
            }
            report(&format!("{name} {label}: highlight 100 rows"), times, "");

            // Typing a closing bracket: the search for the one it
            // matches (`blink-matching-open`), after a random `)`.
            let structure = Structure::new(&text, state.tree(), Some(lang));
            let mut times = Vec::new();
            for _ in 0..50 {
                let p = loop {
                    let p = rng.below(text.len());
                    if text.byte_at(p) == Some(b')') {
                        break p + 1;
                    }
                };
                let start = Instant::now();
                black_box(structure.blink_open_until(p, || false));
                times.push(start.elapsed());
            }
            report(&format!("{name} {label}: closing bracket"), times, "");
        }
    }
}
