//! Keys typed from every position of a sample, against what the oracle
//! Emacs's mode does there (design §15.6): sentence and paragraph
//! motion, `M-h`, and `C-M-u` with its arguments.
//!
//! `just position-dumps` records `tests/positions/emacs/SAMPLE.txt` for
//! each sample in `tests/positions/samples.txt`
//! (`tests/positions/record.el` says how a recording reads). Where a
//! batch oracle case shows one position, these show a command's whole
//! shape in a mode: where it changes from one answer to the next.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use noel_core::testing::Harness;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A recording: the keys, each with its result from every position, and
/// the messages of the errors the results name.
struct Recording {
    keys: Vec<(String, Vec<String>)>,
    errors: Vec<String>,
}

fn recording(path: &Path) -> Recording {
    let src = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{}: {e} (run `just position-dumps`)", path.display()));
    let mut r = Recording {
        keys: Vec::new(),
        errors: Vec::new(),
    };
    // The first line is the mode's name.
    for line in src.lines().skip(1) {
        let (key, value) = line.split_once('\t').expect("a key, a tab and its results");
        let error = key
            .strip_prefix('e')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if error {
            r.errors.push(value.to_string());
        } else {
            let results = value.split(' ').map(str::to_string).collect();
            r.keys.push((key.to_string(), results));
        }
    }
    r
}

/// Keys not compared for a sample, and why.
const SKIP: &[(&str, &[&str], &str)] = &[(
    "long.lua",
    &["C-M-u", "M-2 C-M-u", "C-u C-M-u", "M-- C-M-u"],
    "lua-ts-mode's syntax table knows no long brackets: to the character \
     scan `C-M-u` falls back on, a `--[[` comment ends with its line and a \
     `[[` string is two lists; noel knows the comment and the string",
)];

/// One sample: its name, mode, text and recording.
struct Sample {
    name: String,
    mode: String,
    src: String,
    rec: Recording,
}

/// Types the sample's `k`th key from every position, and returns how
/// many results it compared and the ones that differ.
fn check(sample: &Sample, k: usize) -> (usize, Vec<String>) {
    let Sample {
        name,
        mode,
        src,
        rec,
    } = sample;
    let (key, results) = &rec.keys[k];
    assert_eq!(results.len(), src.len() + 1, "{name} [{key}]");
    if SKIP
        .iter()
        .any(|(sample, keys, _)| sample == name && keys.contains(&key.as_str()))
    {
        return (0, Vec::new());
    }
    let mut differences = Vec::new();
    let mut h = Harness::new().file(name, src);
    for (i, want) in results.iter().enumerate() {
        h.ed.set_point(i);
        h.ed.cur_mut().mark_active = false;
        h.ed.last_command = None;
        h.ed.clear_message();
        h.type_keys(key);
        let point = h.ed.point() + 1;
        let got = match (want.strip_prefix('e'), h.message()) {
            // An error leaves its message, and point where it got to.
            (Some(_), Some(m)) => format!("error at {point}: {m}"),
            _ if want.contains(',') => {
                let mark = h.ed.cur().mark_pos().map_or(0, |m| m + 1);
                format!("{point},{mark}")
            }
            _ => point.to_string(),
        };
        let want = match want.strip_prefix('e').and_then(|e| e.split_once('@')) {
            Some((n, at)) => format!("error at {at}: {}", rec.errors[n.parse::<usize>().unwrap()]),
            None => want.clone(),
        };
        if want != got {
            let from = src[..i].char_indices().rev().nth(11).map_or(0, |(j, _)| j);
            let to = (i + 12).min(src.len());
            differences.push(format!(
                "{name} ({mode}) [{key}] at {}: want {want}, got {got}   {:?}|{:?}",
                i + 1,
                &src[from..i],
                &src[i..to]
            ));
        }
    }
    (results.len(), differences)
}

#[test]
fn keys_from_every_position_match_emacs() {
    let root = root();
    let list = std::fs::read_to_string(root.join("tests/positions/samples.txt")).unwrap();
    let samples: Vec<Sample> = list
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|line| {
            let (path, mode) = line.split_once(' ').expect("a path and a mode");
            let name = Path::new(path).file_name().unwrap().to_str().unwrap();
            let src = std::fs::read_to_string(root.join(path)).unwrap();
            assert!(src.is_ascii(), "{name}: positions are bytes here");
            Sample {
                name: name.to_string(),
                mode: mode.to_string(),
                rec: recording(&root.join(format!("tests/positions/emacs/{name}.txt"))),
                src,
            }
        })
        .collect();
    // A key of a sample at a time, on every processor: an editor each,
    // as one can't move between threads.
    let tasks: Vec<(usize, usize)> = samples
        .iter()
        .enumerate()
        .flat_map(|(s, sample)| (0..sample.rec.keys.len()).map(move |k| (s, k)))
        .collect();
    let next = AtomicUsize::new(0);
    let done = Mutex::new((0, Vec::new()));
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(&(s, k)) = tasks.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (compared, mut differences) = check(&samples[s], k);
                    let mut done = done.lock().unwrap();
                    done.0 += compared;
                    done.1.append(&mut differences);
                }
            });
        }
    });
    let (compared, mut differences) = done.into_inner().unwrap();
    differences.sort();
    assert!(
        differences.is_empty(),
        "{} of {compared} results differ from Emacs:\n{}",
        differences.len(),
        differences
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
