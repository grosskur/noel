//! Text model benchmarks (roadmap phase 1): single-character edits in a
//! 10 MB rope with 100 markers and undo recording, and a line-lookup
//! sweep, and searches over the whole rope. Run with `just bench`. The
//! budgets are under 10 µs per edit and 50 ms per search of 10 MB.

use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use noel_text::{Insertion, Regex, Text};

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

fn ten_mb() -> String {
    let line = "the quick brown fox jumps over the lazy dog, 0123456789 ünïcödé\n";
    line.repeat((10 << 20) / line.len())
}

fn report(name: &str, n: usize, elapsed: Duration) {
    let per = elapsed / n as u32;
    println!("{name:<44} {n:>8} iterations  {per:>10.2?} each");
}

fn main() {
    let src = ten_mb();
    let mut t = Text::from_str(&src);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..100 {
        let p = t.rope().floor_char_boundary(rng.below(t.len()));
        t.add_marker(p, Insertion::StayBefore);
    }

    // Typing: each iteration is one command, as the command loop runs it.
    let n = 100_000;
    let start = Instant::now();
    for _ in 0..n {
        let p = t.rope().floor_char_boundary(rng.below(t.len()));
        t.set_point(p);
        t.undo_boundary();
        t.set_point_before_command(Some(p));
        t.insert_at_point("x").unwrap();
        t.truncate_undo(noel_text::UNDO_LIMIT, noel_text::UNDO_STRONG_LIMIT);
    }
    report("insert char (10 MB, 100 markers, undo)", n, start.elapsed());

    let start = Instant::now();
    for _ in 0..n {
        let p = t.rope().floor_char_boundary(rng.below(t.len() - 4));
        t.undo_boundary();
        t.set_point_before_command(Some(p));
        t.delete(p..t.next_char_pos(p)).unwrap();
        t.truncate_undo(noel_text::UNDO_LIMIT, noel_text::UNDO_STRONG_LIMIT);
    }
    report("delete char (10 MB, 100 markers, undo)", n, start.elapsed());

    let start = Instant::now();
    let mut sum = 0;
    let step = 997;
    let mut count = 0;
    let mut p = 0;
    while p < t.len() {
        sum += t.line_of(t.rope().floor_char_boundary(p));
        p += step;
        count += 1;
    }
    black_box(sum);
    report("byte -> line sweep (10 MB)", count, start.elapsed());

    let start = Instant::now();
    let lines = t.line_count();
    for i in 0..n {
        black_box(t.line_start(i * 7919 % lines));
    }
    report("line -> byte (random lines)", n, start.elapsed());

    // Searches that fail, so they read the whole 10 MB.
    let searches = [
        (
            "literal search, no match (10 MB)",
            Regex::literal("zebra", false, false),
        ),
        (
            "literal search, folding case",
            Regex::literal("zebra", true, true),
        ),
        (
            "regexp \\_<zeb[a-z]+\\_> (10 MB)",
            Regex::new(r"\_<zeb[a-z]+\_>", false).unwrap(),
        ),
        (
            "regexp ^\\s-*x$ (10 MB)",
            Regex::new(r"^\s-*x$", false).unwrap(),
        ),
    ];
    for (name, re) in &searches {
        let start = Instant::now();
        black_box(t.search_forward(re, 0, t.len()));
        report(name, 1, start.elapsed());
    }
    let start = Instant::now();
    black_box(t.search_backward(&searches[0].1, t.len(), 0));
    report(
        "backward literal search, no match (10 MB)",
        1,
        start.elapsed(),
    );

    // A missing prefix forces a full scan. Also time nearby matches.
    let t = Text::from_str(&src);
    let re = Regex::new(r"\(zebra\)\1", false).unwrap();
    let start = Instant::now();
    assert!(t.search_forward(&re, 0, t.len()).is_none());
    report("backreference, no match (10 MB)", 1, start.elapsed());
    let start = Instant::now();
    assert!(t.search_backward(&re, t.len(), 0).is_none());
    report(
        "backward backreference, no match (10 MB)",
        1,
        start.elapsed(),
    );
    let t = Text::from_str(&format!("zebrazebra{src}zebrazebra"));
    let start = Instant::now();
    assert_eq!(t.search_forward(&re, 0, t.len()).unwrap().range(), 0..10);
    report("backreference at start (10 MB)", 1, start.elapsed());
    let start = Instant::now();
    assert_eq!(
        t.search_backward(&re, t.len(), 0).unwrap().range(),
        t.len() - 10..t.len()
    );
    report("backward backreference at end (10 MB)", 1, start.elapsed());

    // Every position needs the VM. Time the response to C-g once the
    // search is under way, excluding the delay before setting the flag.
    let t = Text::from_str(&"ab".repeat(5 << 20));
    let re = Regex::new(r"\(.\)\1", false).unwrap();
    let quit = Arc::new(AtomicBool::new(false));
    noel_text::watch_quit(Some(quit.clone()));
    let signal = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(10));
        let start = Instant::now();
        quit.store(true, Ordering::Relaxed);
        start
    });
    assert!(t.search_forward(&re, 0, t.len()).is_none());
    let done = Instant::now();
    noel_text::watch_quit(None);
    let sent = signal.join().unwrap();
    assert!(done >= sent, "search finished before C-g");
    report("C-g during backreference search (10 MB)", 1, done - sent);
}
