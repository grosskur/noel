//! Time real terminal sessions with the same fixtures and PTY driver.
use std::path::PathBuf;
use std::process::ExitCode;

use noel_oracle::tty::startup::{Editor, Timing, measure_editor};

fn median<T: Ord>(mut samples: Vec<T>) -> T {
    samples.sort_unstable();
    samples.swap_remove(samples.len() / 2)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [runs, noel, emacs, helix] = args.as_slice() else {
        eprintln!("usage: editor-bench RUNS NOEL EMACS HELIX");
        return ExitCode::FAILURE;
    };
    let Some(runs) = runs
        .to_str()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|n| n % 2 == 1)
    else {
        eprintln!("RUNS must be a positive odd integer");
        return ExitCode::FAILURE;
    };
    let mut editors = vec![
        ("Noel", Editor::Noel, PathBuf::from(noel)),
        ("Emacs", Editor::Emacs, PathBuf::from(emacs)),
        ("Helix", Editor::Helix, PathBuf::from(helix)),
    ];
    if let Some(base) = std::env::var_os("NOEL_BENCH_BASE") {
        editors.push(("Base", Editor::Noel, base.into()));
    }
    let line = "file contents for the terminal benchmark\n";
    let rust = include_str!("../../../../tests/highlight/samples/ring.rs");
    println!("file         editor   keys  open ms    p50 us    p99 us  RSS MiB  peak MiB");
    for (file, contents, column, pairs) in [
        ("small.rs", "fn main() {}\n".to_owned(), 3, 100),
        ("small.txt", line.repeat(1_000 / line.len()), 0, 100),
        ("medium.txt", line.repeat(100_000 / line.len()), 0, 100),
        ("medium.rs", rust.repeat(100_000 / rust.len()), 4, 100),
        ("large.txt", line.repeat(10_000_000 / line.len()), 0, 100),
        (
            "dos.txt",
            line.replace('\n', "\r\n")
                .repeat(10_000_000 / (line.len() + 1)),
            0,
            100,
        ),
        ("line.txt", "a".repeat(9_999_999) + "\n", 0, 10),
    ] {
        let mut results: Vec<Vec<Timing>> = editors.iter().map(|_| Vec::new()).collect();
        for round in 0..runs {
            for i in 0..editors.len() {
                let index = (round + i) % editors.len();
                let (name, editor, exe) = &editors[index];
                let mut t = measure_editor(*editor, exe, file, &contents, column, pairs)
                    .unwrap_or_else(|e| panic!("{file} {name} round {}: {e}", round + 1));
                t.frames.sort_unstable();
                results[index].push(t);
            }
        }
        for ((name, _, _), samples) in editors.iter().zip(results) {
            let launch = median(samples.iter().map(|t| t.startup).collect());
            let latency = |p| {
                median(
                    samples
                        .iter()
                        .map(|t| t.frames[t.frames.len() * p / 100])
                        .collect(),
                )
            };
            let mib = |field: fn(&Timing) -> Option<u64>| {
                samples
                    .iter()
                    .map(field)
                    .collect::<Option<Vec<_>>>()
                    .map_or_else(
                        || "-".to_owned(),
                        |v| format!("{:.2}", median(v) as f64 / 1048576.0),
                    )
            };
            println!(
                "{file:<12} {name:<7} {:>5} {:>8.2} {:>9.1} {:>9.1} {:>8} {:>9}",
                pairs * 2,
                launch.as_secs_f64() * 1e3,
                latency(50).as_secs_f64() * 1e6,
                latency(99).as_secs_f64() * 1e6,
                mib(|t| t.resident_bytes),
                mib(|t| t.peak_bytes)
            );
        }
    }
    ExitCode::SUCCESS
}
