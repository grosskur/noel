//! Keystroke latency (design §23): key press to the bytes of the frame,
//! through the headless editor and the terminal renderer. Run with
//! `just bench`.

use std::time::{Duration, Instant};

use noel_core::frontend::Event;
use noel_core::key::parse_keys;
use noel_core::settings::{SettingId, Value};
use noel_core::testing::Harness;
use noel_tty::Renderer;

fn percentile(v: &mut [Duration], p: f64) -> Duration {
    v.sort();
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

/// Types `keys` one at a time into a harness visiting `contents`,
/// timing each key from input to rendered bytes.
fn run(name: &str, contents: &str, keys: &str, budget: Duration) {
    run_named(name, "bench.txt", contents, keys, budget);
}

/// Like [`run`], visiting the contents as `file`, whose name picks the
/// language.
fn run_named(name: &str, file: &str, contents: &str, keys: &str, budget: Duration) {
    let open = Instant::now();
    let mut h = Harness::with_size(100, 30);
    // No large-file question.
    h.ed.settings
        .runtime
        .insert(SettingId::LargeFileWarningThreshold, Value::Int(0));
    let mut h = h.file(file, contents);
    let mut renderer = Renderer::new(true);
    let mut out = Vec::new();
    h.ed.redisplay();
    if let Some(g) = &h.ed.last_grid {
        renderer.render(g, true, &mut out);
    }
    let open_time = open.elapsed();
    let keys = parse_keys(keys).unwrap();
    let mut times = Vec::with_capacity(keys.len());
    for k in keys {
        let t = Instant::now();
        h.frontend.state.borrow_mut().queue.push_back(Event::Key(k));
        h.ed.input_closed = false;
        let _ = h.ed.command_loop_iteration();
        h.ed.redisplay();
        out.clear();
        if let Some(g) = &h.ed.last_grid {
            renderer.render(g, false, &mut out);
        }
        times.push(t.elapsed());
    }
    let p50 = percentile(&mut times, 0.5);
    let p99 = percentile(&mut times, 0.99);
    let ok = if p99 <= budget { "ok" } else { "OVER BUDGET" };
    println!(
        "{name:<34} open {open_time:>9.2?}  p50 {p50:>9.2?}  p99 {p99:>9.2?}  budget {budget:?} {ok}"
    );
}

fn text_file(bytes: usize) -> String {
    let line = "The quick brown fox jumps over the lazy dog; 0123456789 and so on.\n";
    line.repeat(bytes / line.len() + 1)
}

fn typing() -> String {
    let mut k = String::new();
    for _ in 0..20 {
        k.push_str("h e l l o SPC w o r l d RET ");
    }
    for _ in 0..20 {
        k.push_str("C-n C-n C-f C-f C-p DEL C-k C-y ");
    }
    k.push_str("C-v C-v M-v M-> M-< ");
    k
}

fn main() {
    let keys = typing();
    run(
        "100 KB file",
        &text_file(100_000),
        &keys,
        Duration::from_millis(2),
    );
    run(
        "10 MB file",
        &text_file(10_000_000),
        &keys,
        Duration::from_millis(8),
    );
    // A minified file: one line of 10 MB.
    let mut long = "var x=f(a,b);".repeat(10_000_000 / 13);
    long.push('\n');
    run(
        "one 10 MB line",
        &long,
        "C-e a b c DEL M-b M-b M-f C-n C-p C-v M-v C-a M-f C-f C-n",
        Duration::from_millis(8),
    );
    // Highlighted Rust (design §23: the budgets hold with syntax on).
    let sample = include_str!("../../../tests/highlight/samples/ring.rs");
    let motion = "C-n C-f C-f C-f C-b C-b C-p C-e C-a ".repeat(20);
    for (name, size, budget) in [
        ("100 KB Rust file, highlighted", 100_000, 2),
        ("2 MB Rust file, highlighted", 2_000_000, 8),
    ] {
        let src = sample.repeat(size / sample.len() + 1);
        run_named(name, "bench.rs", &src, &keys, Duration::from_millis(budget));
    }
    let src_100k = sample.repeat(100_000 / sample.len() + 1);
    run_named(
        "100 KB Rust file, cursor motion",
        "bench.rs",
        &src_100k,
        &motion,
        Duration::from_millis(2),
    );
    let start = Instant::now();
    let mut h = Harness::with_size(100, 30).file("t.rs", "fn main() {}\n");
    h.ed.redisplay();
    println!(
        "{:<34} {:?} (budget 50ms)",
        "startup to first frame",
        start.elapsed()
    );
}
