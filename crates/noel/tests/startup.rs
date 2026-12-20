//! Exercise the actual binary, including terminal negotiation and job
//! control. `just oracle-startup` also runs the unmodified oracle Emacs.

use std::path::Path;

use noel_oracle::tty::startup::{Keyboard, Startup, run};

fn session(program: &Path, keyboard: Keyboard) -> Startup {
    let result = run(program, keyboard)
        .unwrap_or_else(|e| panic!("{} ({keyboard:?}): {e}", program.display()));
    let row = usize::from(result.file.cursor.1);
    assert_eq!(result.file.rows[row], "value = 7");
    assert_eq!(result.resized.rows[row], "alpha");
    assert_eq!(result.resized.rows[row + 1], "βvalue = 7");
    assert_eq!(result.resized.cursor, (0, row as u16 + 1));
    assert_eq!(result.saved, "alpha\nβvalue = 7\n");
    result
}

fn compare(keyboard: Keyboard) {
    let noel = session(Path::new(env!("CARGO_BIN_EXE_noel")), keyboard);
    assert!(noel.empty.rows[22].contains("*scratch*"));
    assert_eq!(noel.file.cursor, (0, 0));
    let pushed = noel.file.raw.windows(5).any(|bytes| bytes == b"\x1b[>5u");
    assert_eq!(pushed, keyboard == Keyboard::Kitty);
    if let Some(emacs) = std::env::var_os("NOEL_STARTUP_EMACS") {
        let oracle = session(Path::new(&emacs), keyboard);
        // The menu row is a deliberate design §2 difference. Leave it
        // visible here so an unrelated cursor difference cannot hide.
        assert_eq!(oracle.file.cursor, (0, 1));
        assert!(oracle.file.rows[0].contains("File"));
        assert_eq!(noel.saved, oracle.saved);
        assert_eq!(noel.prompt, oracle.prompt);
    }
}

#[test]
fn xterm() {
    compare(Keyboard::Xterm);
}

#[test]
fn kitty() {
    compare(Keyboard::Kitty);
}

#[test]
#[ignore = "opt-in latency and memory measurements with just bench-tty"]
fn terminal_budget() {
    use noel_oracle::tty::startup::measure;
    use std::time::Duration;

    let exe = Path::new(env!("CARGO_BIN_EXE_noel"));
    let mut over = Vec::new();
    let mut fixed = None;
    for (name, size, open_ms, frame_ms) in [
        ("small.rs", 0, 50, 2),
        ("small.txt", 1_000, 50, 2),
        ("medium.txt", 100_000, 50, 2),
        ("large.txt", 10_000_000, 300, 8),
    ] {
        let line = "file contents for the terminal benchmark\n";
        let contents = if size == 0 {
            "fn main() {}\n".to_owned()
        } else {
            line.repeat(size / line.len())
        };
        let mut m = measure(exe, name, &contents).unwrap();
        m.frames.sort_unstable();
        let p50 = m.frames[m.frames.len() / 2];
        let p99 = m.frames[m.frames.len() * 99 / 100];
        let rss = m
            .resident_bytes
            .map_or_else(|| "unavailable".to_owned(), |b| format!("{b} bytes"));
        println!(
            "{name:<12} launch {:>9.2?}  key p50 {p50:>9.2?}  p99 {p99:>9.2?}  RSS {rss}",
            m.startup
        );
        if name == "small.txt" {
            fixed = m.resident_bytes;
        }
        if name == "large.txt"
            && let (Some(base), Some(rss)) = (fixed, m.resident_bytes)
            && rss.saturating_sub(base) > 3 * contents.len() as u64
        {
            over.push("10 MB incremental RSS".to_string());
        }
        if matches!(name, "small.rs" | "large.txt") && m.startup > Duration::from_millis(open_ms) {
            over.push(format!("{name} launch > {open_ms} ms"));
        }
        if size >= 100_000 && p99 > Duration::from_millis(frame_ms) {
            over.push(format!("{name} p99 > {frame_ms} ms"));
        }
    }
    if !over.is_empty() {
        eprintln!("Over budget: {}", over.join(", "));
        assert_ne!(std::env::var("NOEL_BENCH_STRICT").as_deref(), Ok("1"));
    }
}
