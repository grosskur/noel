//! Headless command and redisplay costs for visible embedded languages.
//! Run with `cargo test --release -p noel-tty --test tree_latency -- --ignored --nocapture`.
//! This also builds with `rustc --test --edition 2024 -O` and just noel_core,
//! so the same driver and fixtures can measure two release checkouts.

use std::env;
use std::process::Command;
use std::time::{Duration, Instant};

use noel_core::{Event, parse_keys, testing::Harness};

const WARM_UP: usize = 10;
const KEYS: usize = 100;
const CHILD: &str = "NOEL_TREE_LATENCY_CASE";
const RUST: &str = include_str!("../../../tests/highlight/samples/ring.rs");
const JS: &str = r#"/**
 * List unfinished tasks for a project.
 * @param {number} projectId Project to load.
 * @returns {Promise<Task[]>} Tasks in priority order.
 */
export async function openTasks(projectId) {
  const query = sql`
    SELECT t.id, t.title, t.priority
    FROM tasks AS t
    JOIN projects AS p ON p.id = t.project_id
    WHERE p.id = $1 AND NOT t.done
    ORDER BY t.priority, t.id`;
  return db.query(query, [projectId]);
}

"#;

// Insert and remove a character at the given text, or scroll a page in
// each direction. The four-letter control keeps the fence offsets fixed.
const CASES: &[(&str, &str, usize, &str)] = &[
    ("unknown-above-small", "zzzz", 1, "Intro"),
    ("rust-above-small", "rust", 1, "Intro"),
    ("unknown-above", "zzzz", 23, "Intro"),
    ("rust-above", "rust", 23, "Intro"),
    ("unknown-inside", "zzzz", 23, "MAX_CAPACITY"),
    ("rust-inside", "rust", 23, "MAX_CAPACITY"),
    ("unknown-scroll", "zzzz", 23, ""),
    ("rust-scroll", "rust", 23, ""),
    ("js-host", "js", 100_000 / JS.len(), "openTasks"),
    ("js-doc", "js", 100_000 / JS.len(), "unfinished"),
    ("js-sql", "js", 100_000 / JS.len(), "tasks AS t"),
];

#[test]
#[ignore = "release benchmark"]
fn tree_latency() {
    if let Ok(name) = env::var(CHILD) {
        let &(_, lang, copies, target) = CASES.iter().find(|row| row.0 == name).unwrap();
        measure(&name, lang, copies, target);
        return;
    }
    // A fresh process per row makes the Linux peak RSS independent of
    // allocations retained by previous editors and tree-sitter parsers.
    println!(
        "\ncase\tbytes\tkeys\tcommand_p50_us\tcommand_p99_us\tredisplay_p50_us\tredisplay_p99_us\tframe_p50_us\tframe_p99_us\tpeak_rss_kib"
    );
    for &(name, ..) in CASES {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--ignored", "--exact", "tree_latency", "--nocapture"])
            .env(CHILD, name)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        println!("{}", stdout.lines().find(|s| s.starts_with(name)).unwrap());
    }
}

fn measure(name: &str, lang: &str, copies: usize, target: &str) {
    let (path, source) = if lang == "js" {
        ("tasks.js", JS.repeat(copies))
    } else {
        (
            "tasks.md",
            format!(
                "Intro paragraph.\n\n```{lang}\n{}\n```\n",
                RUST.repeat(copies)
            ),
        )
    };
    let mut h = Harness::with_size(100, 30).file(path, &source);
    let pos = source.find(target).unwrap();
    h.ed.set_point(pos);
    h.ed.redisplay();
    let buf = h.ed.cur_mut();
    let syntax = buf.syntax.as_mut().expect("syntax enabled");
    let opened = Instant::now();
    while !syntax.is_current() {
        assert!(syntax.is_parsing() && opened.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(1));
        syntax.poll(&buf.text);
    }
    h.ed.redisplay();
    let screen = h.screen();
    if lang == "js" {
        assert!(screen.contains("@param") && screen.contains("SELECT"));
    } else {
        assert!(screen.contains("MAX_CAPACITY"));
    }

    let scroll = target.is_empty();
    let keys = parse_keys(if scroll { "C-v M-v" } else { "x DEL" }).unwrap();
    let mut samples = Vec::with_capacity(KEYS);
    for i in 0..WARM_UP + KEYS {
        let before = h.ed.window_start(h.ed.selected);
        h.frontend
            .state
            .borrow_mut()
            .queue
            .push_back(Event::Key(keys[i % 2]));
        h.ed.input_closed = false;
        let start = Instant::now();
        h.ed.command_loop_iteration().unwrap();
        let command = start.elapsed();
        h.ed.redisplay();
        let total = start.elapsed();
        if i >= WARM_UP {
            samples.push([command, total - command, total]);
        }
        if scroll {
            let after = h.ed.window_start(h.ed.selected);
            assert!(if i % 2 == 0 {
                after > before
            } else {
                after < before
            });
        } else {
            let added = 1 - i % 2;
            assert_eq!(h.point(), pos + added);
            assert_eq!(h.ed.text_len(), source.len() + added);
            if added == 1 {
                assert_eq!(h.ed.cur().text.char_before(h.point()), Some('x'));
            }
        }
    }
    assert!(h.text() == source, "{name} changed the file");
    print!("\n{name}\t{}\t{KEYS}", source.len());
    for index in 0..3 {
        samples.sort_unstable_by_key(|s| s[index]);
        let us = |i: usize| samples[i][index].as_secs_f64() * 1e6;
        print!("\t{:.2}\t{:.2}", us(KEYS / 2), us(KEYS * 99 / 100));
    }
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let peak = status
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:")?.split_whitespace().next());
    println!("\t{}", peak.unwrap_or("-"));
}
