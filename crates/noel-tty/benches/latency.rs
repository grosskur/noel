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

static INVALID: AtomicUsize = AtomicUsize::new(0);
static OVERRUNS: AtomicUsize = AtomicUsize::new(0);

// Keep the end-to-end wall clock, including scheduler delays. Also
// measure the command thread separately so contention is visible.
struct Sample {
    wall: Duration,
    cpu: Duration,
}

struct Start {
    wall: Instant,
    cpu: Duration,
}

fn thread_time() -> Duration {
    use rustix::time::{ClockId, clock_gettime};
    let ts = clock_gettime(ClockId::ThreadCPUTime);
    Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}

impl Start {
    fn now() -> Self {
        Self {
            wall: Instant::now(),
            cpu: thread_time(),
        }
    }

    fn elapsed(&self) -> Sample {
        Sample {
            wall: self.wall.elapsed(),
            cpu: thread_time() - self.cpu,
        }
    }
}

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
    await_first_tree(&mut h, &mut renderer, &mut out);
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
        let started = Start::now();
        frame(&mut h, &mut renderer, &mut out, k);
        times.push(started.elapsed());
    }
    report(name, open_time, times, budget);
}

// If the initial parse timed out, don't measure a whole workload before
// the first highlighted frame. Keep time to first frame separate.
fn await_first_tree(h: &mut Harness, renderer: &mut Renderer, out: &mut Vec<u8>) {
    let b = h.ed.cur_mut();
    let Some(syntax) = &mut b.syntax else { return };
    if !syntax.is_current() {
        let start = Instant::now();
        while !syntax.is_current() {
            assert!(syntax.is_parsing() && start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(1));
            syntax.poll(&b.text);
        }
        h.ed.redisplay();
        out.clear();
        renderer.render(h.ed.last_grid.as_ref().unwrap(), false, out);
        println!(
            "First highlighted frame took an additional {:?}",
            start.elapsed()
        );
    }
}

fn dispatch(h: &mut Harness, k: Key) {
    h.frontend.state.borrow_mut().queue.push_back(Event::Key(k));
    h.ed.input_closed = false;
    let _ = h.ed.command_loop_iteration();
    h.ed.redisplay();
}

fn frame(h: &mut Harness, renderer: &mut Renderer, out: &mut Vec<u8>, k: Key) {
    dispatch(h, k);
    out.clear();
    if let Some(g) = &h.ed.last_grid {
        renderer.render(g, false, out);
    }
}

fn report(name: &str, open_time: Duration, times: Vec<Sample>, budget: Duration) {
    let mut wall: Vec<_> = times.iter().map(|s| s.wall).collect();
    let mut cpu: Vec<_> = times.iter().map(|s| s.cpu).collect();
    let p50 = percentile(&mut wall, 0.5);
    let p99 = percentile(&mut wall, 0.99);
    let thread99 = percentile(&mut cpu, 0.99);
    if std::env::var_os("NOEL_BENCH_COMPARE").is_some() {
        println!(
            "timing\t{name}\t{}\t{}\t{}\t{}\t{}",
            p50.as_nanos(),
            p99.as_nanos(),
            thread99.as_nanos(),
            budget.as_nanos(),
            times.len()
        );
    }
    let ok = status(p99, budget);
    println!(
        "{name:<34} open {open_time:>9.2?}  p50 {p50:>9.2?}  p99 {p99:>9.2?}  CPU p99 {thread99:>9.2?}  budget {budget:?} {ok}"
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
    await_first_tree(&mut h, &mut renderer, &mut out);
    let mut times = Vec::new();
    let keys = parse_keys("DEL )").unwrap();
    for i in 0..120 {
        let pos = positions[i * positions.len() / 120];
        h.ed.set_point(pos);
        h.ed.redisplay();
        frame(&mut h, &mut renderer, &mut out, keys[0]);
        let started = Start::now();
        frame(&mut h, &mut renderer, &mut out, keys[1]);
        times.push(started.elapsed());
        if h.point() != pos || h.ed.text_len() != src.len() {
            // A regression in one language must not hide all later rows.
            eprintln!(
                "{name}: point {} (wanted {pos}), bytes {} (wanted {})",
                h.point(),
                h.ed.text_len(),
                src.len()
            );
            INVALID.fetch_add(1, Ordering::Relaxed);
            return;
        }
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
    assert_eq!(
        INVALID.load(Ordering::Relaxed),
        0,
        "incorrect bracket edits"
    );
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
    // TaskList.tsx after C-x h C-M-\ in the pinned tsx-ts-mode. The
    // highlight sample has two lines that electric indentation changes
    // on a closing paren (see indent-tsx-chain-closer).
    let tsx = include_str!("latency/TaskList.tsx");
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
