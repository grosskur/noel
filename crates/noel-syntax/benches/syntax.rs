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

/// The editor's budget for the parse after an edit.
const BUDGET: Duration = Duration::from_millis(50);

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

/// Times one update after an edit; if it overran the budget, waits for
/// the worker so the next edit starts from a current tree.
fn timed_update(state: &mut SyntaxState, text: &Text, overruns: &mut usize) -> Duration {
    let start = Instant::now();
    state.update(text, BUDGET);
    let elapsed = start.elapsed();
    if !state.is_current() {
        *overruns += 1;
        while !state.is_current() {
            std::thread::sleep(Duration::from_millis(1));
            state.poll(text);
        }
    }
    elapsed
}

fn main() {
    for &(lang, name, sample) in SAMPLES {
        for (size, label) in [(100 << 10, "100 KB"), (2 << 20, "2 MB")] {
            let mut text = Text::from_str(&sample.repeat(size / sample.len() + 1));
            let mut state = SyntaxState::new(lang);
            let start = Instant::now();
            state.update(&text, Duration::from_secs(60));
            println!(
                "{:<34} {:>9.2?}",
                format!("{name} {label}: first parse"),
                start.elapsed()
            );

            // Typing: insert a character and reparse, then delete it and
            // reparse.
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
            let mut times = Vec::new();
            let mut overruns = 0;
            for _ in 0..250 {
                let p = in_a_name(&mut rng, &text);
                text.insert(p, "x").unwrap();
                times.push(timed_update(&mut state, &text, &mut overruns));
                text.delete(p..p + 1).unwrap();
                times.push(timed_update(&mut state, &text, &mut overruns));
            }
            let extra = format!("  ({overruns} over {BUDGET:?})");
            report(&format!("{name} {label}: reparse"), times, &extra);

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
                black_box(structure.blink_open(p));
                times.push(start.elapsed());
            }
            report(&format!("{name} {label}: closing bracket"), times, "");
        }
    }
}
