//! Records terminal oracle expectations with `emacs -nw` (design §24.5).
//!
//! ```text
//! oracle-tty [OPTIONS] CASE.case...
//! ```
//!
//! For each case, runs the oracle Emacs in a pseudo-terminal at the case's size,
//! types its keys, and writes the screen to `NAME.expected.txt` next to the
//! case. See `tests/oracle-tty/README.md`.
//!
//! Options:
//!
//! - `--emacs PATH`: the Emacs to run (default `/opt/bin/emacs`). It must be
//!   built from the commit pinned in `third_party/emacs-version.txt`.
//! - `--harness PATH`: the harness (default `tests/oracle-tty/harness-tty.el`).
//! - `--check`: compare with the existing expected files instead of writing.
//! - `--program PATH`: drive `PATH [+LINE:COL FILE]` instead of Emacs and
//!   compare its screen with the expected files (implies `--check`).
//! - `--portable`: check the committed plain-text cases a standalone
//!   process can reproduce, including attributes, without recording.
//! - `--print`: print each screen instead of writing it.
//! - `--keep`: keep each case's temporary directory.
//! - `--raw DIR`: save everything the program wrote to `DIR/NAME.raw`.
//! - `--final-quiet-ms N`: wait for N ms of quiet after the last key.
//! - `-j N`: run N cases at a time (default: the number of CPUs, at most 8).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use noel_oracle::Case;
use noel_oracle::TtyExpected;
use noel_oracle::tty::{Capture, RunOptions, run_case};

/// The Emacs commit the oracle records with (`just install-emacs`).
const EMACS_REVISION: &str = include_str!("../../../../third_party/emacs-version.txt");

struct Args {
    emacs: PathBuf,
    harness: PathBuf,
    program: Option<PathBuf>,
    check: bool,
    portable: bool,
    settle_ms: BTreeMap<String, u64>,
    print: bool,
    keep: bool,
    raw: Option<PathBuf>,
    final_quiet: Option<Duration>,
    jobs: usize,
    cases: Vec<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let default_harness =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle-tty/harness-tty.el");
    let mut args = Args {
        emacs: PathBuf::from("/opt/bin/emacs"),
        harness: default_harness.clone(),
        program: None,
        check: false,
        portable: false,
        settle_ms: BTreeMap::new(),
        print: false,
        keep: false,
        raw: None,
        final_quiet: None,
        jobs: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(8),
        cases: Vec::new(),
    };
    let mut it = std::env::args_os().skip(1);
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match a.to_str() {
            Some("--emacs") => args.emacs = value("--emacs")?.into(),
            Some("--harness") => args.harness = value("--harness")?.into(),
            Some("--program") => args.program = Some(value("--program")?.into()),
            Some("--raw") => args.raw = Some(value("--raw")?.into()),
            Some("--final-quiet-ms") => {
                let n = value("--final-quiet-ms")?
                    .to_str()
                    .and_then(|s| s.parse().ok())
                    .filter(|&n| n > 0)
                    .ok_or("--final-quiet-ms needs a positive number")?;
                args.final_quiet = Some(Duration::from_millis(n));
            }
            Some("-j") => {
                args.jobs = value("-j")?
                    .to_str()
                    .and_then(|s| s.parse().ok())
                    .filter(|&n| n > 0)
                    .ok_or("-j needs a positive number")?;
            }
            Some("--portable") => args.portable = true,
            Some("--check") => args.check = true,
            Some("--print") => args.print = true,
            Some("--keep") => args.keep = true,
            Some("-h" | "--help") => {
                return Err(
                    "usage: oracle-tty [--emacs PATH] [--harness PATH] [--program PATH] \
                            [--check] [--portable] [--print] [--keep] [--raw DIR] [--final-quiet-ms N] [-j N] CASE.case..."
                        .into(),
                );
            }
            Some(s) if s.starts_with('-') => return Err(format!("unknown option {s}")),
            _ => args.cases.push(a.into()),
        }
    }
    if args.portable {
        if args.print || !args.cases.is_empty() {
            return Err("--portable selects and checks its own cases".into());
        }
        let dir = default_harness.parent().unwrap();
        args.cases = portable_cases(dir)?;
        if args.program.is_some() {
            let delays =
                std::fs::read(dir.join("release-settle-ms.json")).map_err(|e| e.to_string())?;
            args.settle_ms = serde_json::from_slice(&delays).map_err(|e| e.to_string())?;
            for (name, delay) in &args.settle_ms {
                if *delay == 0
                    || !args
                        .cases
                        .iter()
                        .any(|p| p.file_stem().unwrap() == name.as_str())
                {
                    return Err(format!("invalid release-settle-ms.json entry for {name}"));
                }
            }
        }
        args.check = true;
    }
    if args.cases.is_empty() {
        return Err("no case files selected".into());
    }
    if let Some(program) = &mut args.program {
        // Each child starts in the case directory. Resolve a relative path
        // here, while still allowing a bare command name on PATH.
        if program.components().count() > 1 {
            *program = program
                .canonicalize()
                .map_err(|e| format!("{}: {e}", program.display()))?;
        }
        args.check = true;
    }
    Ok(args)
}

/// A standalone editor can set point with +LINE:COL and open files.
/// The other setup directives require the Emacs or headless harness.
fn portable_cases(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let exclusions =
        std::fs::read(dir.join("known-divergences.json")).map_err(|e| e.to_string())?;
    let known: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(&exclusions).map_err(|e| e.to_string())?;
    let mut selected = Vec::new();
    let paths = noel_oracle::case_paths(&dir.join("cases")).map_err(|e| e.to_string())?;
    let mut skipped = BTreeMap::new();
    for path in &paths {
        let case = Case::load(path).map_err(|e| e.to_string())?;
        let reason = if known.contains_key(&case.name) {
            "registered difference"
        } else if case.server.is_some() {
            "language server"
        } else if !case.settings.is_empty() {
            "settings"
        } else if case.mark.is_some() {
            "initial mark"
        } else if case.mode.is_some() {
            "forced mode"
        } else if !case.files.first().is_some_and(|f| f.path.ends_with(".txt")) {
            "other initial buffer"
        } else {
            selected.push(path.clone());
            continue;
        };
        *skipped.entry(reason).or_insert(0) += 1;
    }
    println!(
        "{} of {} terminal cases selected",
        selected.len(),
        paths.len()
    );
    for (reason, count) in skipped {
        println!("  {count} excluded for {reason}");
    }
    Ok(selected)
}

fn emacs_revision(emacs: &Path) -> Result<String, String> {
    let out = std::process::Command::new(emacs)
        .args([
            "-Q",
            "--batch",
            "--eval",
            "(princ emacs-repository-version)",
        ])
        .output()
        .map_err(|e| format!("can't run {}: {e}", emacs.display()))?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn expected_path(case: &Path) -> PathBuf {
    let stem = case.file_stem().unwrap_or_default().to_string_lossy();
    case.with_file_name(format!("{stem}.expected.txt"))
}

enum Outcome {
    Written { changed: bool },
    Same,
    Printed(String),
    Mismatch(String),
    Failed(String),
}

fn run_one(args: &Args, opts: &RunOptions, path: &Path) -> Outcome {
    let case = match Case::load(path) {
        Ok(c) => c,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    // Some recordings show a prompt after a temporary message has
    // cleared. Others test the message itself. Choose the capture time
    // before playback so a mismatch never triggers a retry.
    let mut opts = opts.clone();
    if args.final_quiet.is_none()
        && let Some(ms) = args.settle_ms.get(&case.name)
    {
        opts.final_quiet = Duration::from_millis(*ms);
    }
    let capture: Capture = match run_case(&case, &opts) {
        Ok(c) => c,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    if let Some(dir) = &args.raw {
        let _ = std::fs::write(dir.join(format!("{}.raw", case.name)), &capture.raw);
    }
    let got = capture.expected();
    let got_text = got.to_string();
    if args.print {
        return Outcome::Printed(got_text);
    }
    let exp_path = expected_path(path);
    let old = std::fs::read_to_string(&exp_path).ok();
    if args.check {
        let Some(old) = old else {
            return Outcome::Failed(format!("{} doesn't exist", exp_path.display()));
        };
        let want = match TtyExpected::parse(&old) {
            Ok(w) => w,
            Err(e) => return Outcome::Failed(format!("{}: {e}", exp_path.display())),
        };
        // The portable release check includes the terminal's actual faces.
        let attrs = args.program.is_none() || args.portable;
        let same = want.screen == got.screen
            && want.cursor == got.cursor
            && (!attrs || want.attrs == got.attrs);
        return if same {
            Outcome::Same
        } else {
            Outcome::Mismatch(diff(&want, &got, attrs))
        };
    }
    if let Err(e) = std::fs::write(&exp_path, &got_text) {
        return Outcome::Failed(format!("{}: {e}", exp_path.display()));
    }
    Outcome::Written {
        changed: old.as_deref() != Some(got_text.as_str()),
    }
}

/// A line-by-line comparison of two screens.
fn diff(want: &TtyExpected, got: &TtyExpected, attrs: bool) -> String {
    let mut out = String::new();
    let w: Vec<&str> = want.rows().collect();
    let g: Vec<&str> = got.rows().collect();
    for i in 0..w.len().max(g.len()) {
        let (a, b) = (w.get(i).copied(), g.get(i).copied());
        if a == b {
            out.push_str(&format!("   {:2} |{}\n", i, a.unwrap_or("")));
        } else {
            out.push_str(&format!("-  {:2} |{}\n", i, a.unwrap_or("<none>")));
            out.push_str(&format!("+  {:2} |{}\n", i, b.unwrap_or("<none>")));
        }
    }
    if want.cursor != got.cursor {
        out.push_str(&format!(
            "cursor: expected {:?}, got {:?}\n",
            want.cursor, got.cursor
        ));
    }
    if attrs {
        for r in &want.attrs {
            if !got.attrs.contains(r) {
                out.push_str(&format!(
                    "-  attrs {} {}-{} {}\n",
                    r.row, r.start, r.end, r.attrs
                ));
            }
        }
        for r in &got.attrs {
            if !want.attrs.contains(r) {
                out.push_str(&format!(
                    "+  attrs {} {}-{} {}\n",
                    r.row, r.start, r.end, r.attrs
                ));
            }
        }
    }
    out
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("oracle-tty: {e}");
            return ExitCode::from(2);
        }
    };
    let mut opts = match &args.program {
        Some(p) => RunOptions::other(p.clone()),
        None => {
            match emacs_revision(&args.emacs) {
                Ok(v) if v == EMACS_REVISION.trim() => {}
                Ok(v) => {
                    eprintln!(
                        "oracle-tty: {} is Emacs {v:?}; the oracle needs Emacs {}",
                        args.emacs.display(),
                        EMACS_REVISION.trim()
                    );
                    return ExitCode::FAILURE;
                }
                Err(e) => {
                    eprintln!("oracle-tty: {e}");
                    return ExitCode::FAILURE;
                }
            }
            let harness = match args.harness.canonicalize() {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("oracle-tty: {}: {e}", args.harness.display());
                    return ExitCode::FAILURE;
                }
            };
            RunOptions::emacs(args.emacs.clone(), harness)
        }
    };
    opts.keep_dir = args.keep;
    if let Some(d) = args.final_quiet {
        if d >= opts.key_timeout {
            eprintln!("oracle-tty: final quiet time must be shorter than the key timeout");
            return ExitCode::FAILURE;
        }
        opts.final_quiet = d;
    }
    if let Some(dir) = &args.raw
        && let Err(e) = std::fs::create_dir_all(dir)
    {
        eprintln!("oracle-tty: {}: {e}", dir.display());
        return ExitCode::FAILURE;
    }

    let start = Instant::now();
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<(Outcome, f64)>>> =
        Mutex::new((0..args.cases.len()).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..args.jobs.min(args.cases.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = args.cases.get(i) else {
                        break;
                    };
                    let t = Instant::now();
                    let outcome = run_one(&args, &opts, path);
                    results.lock().unwrap()[i] = Some((outcome, t.elapsed().as_secs_f64()));
                }
            });
        }
    });

    let mut failed = 0;
    let mut changed = 0;
    for (path, result) in args.cases.iter().zip(results.into_inner().unwrap()) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let (outcome, secs) = result.unwrap();
        match outcome {
            Outcome::Written { changed: true } => {
                changed += 1;
                println!("wrote   {name} ({secs:.1}s)");
            }
            Outcome::Written { changed: false } | Outcome::Same => {
                println!("ok      {name} ({secs:.1}s)")
            }
            Outcome::Printed(text) => println!("=== {name} ({secs:.1}s)\n{text}"),
            Outcome::Mismatch(d) => {
                failed += 1;
                println!("DIFF    {name}\n{d}");
            }
            Outcome::Failed(e) => {
                failed += 1;
                println!("FAIL    {name}: {e}");
            }
        }
    }
    println!(
        "{} cases, {failed} failed, {changed} changed, {:.1}s",
        args.cases.len(),
        start.elapsed().as_secs_f64()
    );
    if failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
