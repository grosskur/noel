//! Keystroke latency (design §23): key press to the bytes of the frame,
//! through the headless editor and the terminal renderer. Run with
//! `just bench`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use noel_core::frontend::Event;
use noel_core::key::{Key, parse_keys};
use noel_core::settings::{SettingId, Value};
use noel_core::testing::Harness;
use noel_tty::Renderer;

#[path = "latency/workloads.rs"]
mod workloads;

static OVERRUNS: AtomicUsize = AtomicUsize::new(0);

fn status(time: Duration, budget: Duration) -> &'static str {
    if time <= budget {
        "ok"
    } else {
        OVERRUNS.fetch_add(1, Ordering::Relaxed);
        "OVER BUDGET"
    }
}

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
    if name == "10 MB file" {
        let budget = Duration::from_millis(300);
        println!(
            "{:<34} {open_time:?} (budget {budget:?}) {}",
            "open 10 MB to first frame",
            status(open_time, budget)
        );
    }
    let keys = parse_keys(keys).unwrap();
    let mut times = Vec::with_capacity(keys.len());
    for k in keys {
        times.push(frame(&mut h, &mut renderer, &mut out, k));
    }
    report(name, open_time, times, budget);
}

fn frame(h: &mut Harness, renderer: &mut Renderer, out: &mut Vec<u8>, k: Key) -> Duration {
    let t = Instant::now();
    h.frontend.state.borrow_mut().queue.push_back(Event::Key(k));
    h.ed.input_closed = false;
    let _ = h.ed.command_loop_iteration();
    h.ed.redisplay();
    out.clear();
    if let Some(g) = &h.ed.last_grid {
        renderer.render(g, false, out);
    }
    t.elapsed()
}

fn report(name: &str, open_time: Duration, mut times: Vec<Duration>, budget: Duration) {
    let p50 = percentile(&mut times, 0.5);
    let p99 = percentile(&mut times, 0.99);
    let ok = status(p99, budget);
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

/// Retype a closing parenthesis at 120 places throughout a file. Time
/// just the insertion through redisplay, excluding the jump and deletion.
fn brackets(name: &str, file: &str, sample: &str, size: usize, budget: Duration) {
    let src = sample.repeat(size / sample.len() + 1);
    let positions: Vec<_> = src.match_indices(')').map(|(i, _)| i + 1).collect();
    let start = Instant::now();
    let mut h = Harness::with_size(100, 30).file(file, &src);
    let mut renderer = Renderer::new(true);
    let mut out = Vec::new();
    h.ed.redisplay();
    renderer.render(h.ed.last_grid.as_ref().unwrap(), true, &mut out);
    let open = start.elapsed();
    let mut times = Vec::new();
    let keys = parse_keys("DEL )").unwrap();
    for i in 0..120 {
        let pos = positions[i * positions.len() / 120];
        h.ed.set_point(pos);
        h.ed.redisplay();
        frame(&mut h, &mut renderer, &mut out, keys[0]);
        times.push(frame(&mut h, &mut renderer, &mut out, keys[1]));
        assert_eq!(h.point(), pos);
        assert_eq!(h.ed.text_len(), src.len());
    }
    assert!(h.text() == src, "{name} changed the file");
    report(name, open, times, budget);
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--process-output") {
        return workloads::produce_output();
    }
    let keys = typing();
    let sample = include_str!("../../../tests/highlight/samples/ring.rs");
    let src_100k = sample.repeat(100_000 / sample.len() + 1);
    if std::env::var("NOEL_BENCH_WORKLOADS_ONLY").as_deref() != Ok("1") {
        baseline(&keys, sample, &src_100k);
    }
    workloads::run(&keys, &src_100k);
    let over = OVERRUNS.load(Ordering::Relaxed);
    if std::env::var("NOEL_BENCH_STRICT").as_deref() == Ok("1") && over > 0 {
        eprintln!("{over} latency budgets exceeded");
        std::process::exit(1);
    }
}

fn baseline(keys: &str, sample: &str, src_100k: &str) {
    run(
        "100 KB file",
        &text_file(100_000),
        keys,
        Duration::from_millis(2),
    );
    run(
        "10 MB file",
        &text_file(10_000_000),
        keys,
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
    let motion = "C-n C-f C-f C-f C-b C-b C-p C-e C-a ".repeat(20);
    let go = include_str!("../../../tests/highlight/samples/cache.go");
    let tsx = include_str!("../../../tests/highlight/samples/TaskList.tsx");
    for (label, size, ms) in [("100 KB", 100_000, 2), ("2 MB", 2_000_000, 8)] {
        let budget = Duration::from_millis(ms);
        let src = sample.repeat(size / sample.len() + 1);
        run_named(
            &format!("{label} Rust file, highlighted"),
            "bench.rs",
            &src,
            keys,
            budget,
        );
        for (lang, file, contents) in [
            ("Rust", "bench.rs", sample),
            ("Go", "bench.go", go),
            ("TSX", "bench.tsx", tsx),
        ] {
            brackets(
                &format!("{label} {lang}, typing )"),
                file,
                contents,
                size,
                budget,
            );
        }
    }
    run_named(
        "100 KB Rust file, cursor motion",
        "bench.rs",
        src_100k,
        &motion,
        Duration::from_millis(2),
    );
    let start = Instant::now();
    let mut h = Harness::with_size(100, 30).file("t.rs", "fn main() {}\n");
    h.ed.redisplay();
    let startup = start.elapsed();
    println!(
        "{:<34} {startup:?} (budget 50ms) {}",
        "headless startup to first frame",
        status(startup, Duration::from_millis(50))
    );
}
