//! `just bench-compare` builds two release binaries from one benchmark
//! harness. Alternate them to limit drift from CPU load or temperature.

use std::collections::BTreeMap;
use std::env;
use std::process::Command;

#[derive(Debug)]
struct Row {
    p50: u64,
    p99: u64,
    cpu99: u64,
    budget: u64,
    keys: u64,
}

type Run = BTreeMap<String, Row>;

fn parse(log: &str) -> Run {
    let mut rows = Run::new();
    for line in log.lines().filter(|s| s.starts_with("timing\t")) {
        let mut fields = line.split('\t').skip(1);
        let name = fields.next().unwrap();
        let mut number = || fields.next().unwrap().parse().unwrap();
        let row = Row {
            p50: number(),
            p99: number(),
            cpu99: number(),
            budget: number(),
            keys: number(),
        };
        assert!(!name.is_empty() && fields.next().is_none(), "{line}");
        assert!(
            row.keys > 0 && row.p50 <= row.p99 && row.budget > 0,
            "{line}"
        );
        assert!(
            rows.insert(name.to_owned(), row).is_none(),
            "duplicate {name}"
        );
    }
    assert!(!rows.is_empty(), "no timing rows");
    rows
}

fn measure(bin: &str) -> Run {
    let output = Command::new(bin)
        .env("NOEL_BENCH_COMPARE", "1")
        .env_remove("NOEL_BENCH_STRICT")
        .env_remove("NOEL_BENCH_WORKLOADS_ONLY")
        .output()
        .expect("start latency benchmark");
    let log = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{bin}: {}\n{log}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    parse(&log)
}

fn medians(runs: &[Run]) -> Run {
    let mut result = Run::new();
    assert!(!runs.len().is_multiple_of(2));
    for run in runs {
        assert!(runs[0].keys().eq(run.keys()), "different workloads");
    }
    for (name, row) in &runs[0] {
        let median = |f: fn(&Row) -> u64| {
            let mut ns: Vec<_> = runs.iter().map(|r| f(&r[name])).collect();
            ns.sort_unstable();
            ns[ns.len() / 2]
        };
        for run in runs {
            same_workload(row, &run[name]);
        }
        result.insert(
            name.clone(),
            Row {
                p50: median(|r| r.p50),
                p99: median(|r| r.p99),
                cpu99: median(|r| r.cpu99),
                budget: row.budget,
                keys: row.keys,
            },
        );
    }
    result
}

fn same_workload(a: &Row, b: &Row) {
    assert_eq!(
        (a.keys, a.budget),
        (b.keys, b.budget),
        "incompatible timings"
    );
}

// An absolute floor keeps noise on very fast workloads from becoming a
// large percentage. An absolute budget also catches small regressions
// across several revisions.
fn check(before: u64, after: u64, budget: u64) -> &'static str {
    if after > budget {
        "OVER BUDGET"
    } else if after > before + (before * 15 / 100).max(100_000) {
        "REGRESSION"
    } else {
        "ok"
    }
}

#[test]
#[ignore = "just bench-compare builds the release workloads first"]
fn compare_releases() {
    let base = env::var("NOEL_BENCH_BASE").unwrap();
    let new = env::var("NOEL_BENCH_NEW").unwrap();
    let n: usize = env::var("NOEL_BENCH_RUNS").unwrap().parse().unwrap();
    assert!(!n.is_multiple_of(2), "use a positive odd number of runs");
    let cpu = match env::var("NOEL_BENCH_CLOCK").as_deref() {
        Err(_) | Ok("wall") => false,
        Ok("cpu") => true,
        _ => panic!("NOEL_BENCH_CLOCK must be wall or cpu"),
    };
    let mut a = Vec::new();
    let mut b = Vec::new();
    for i in 0..n {
        println!("Pair {} of {n}", i + 1);
        if i.is_multiple_of(2) {
            a.push(measure(&base));
            b.push(measure(&new));
        } else {
            b.push(measure(&new));
            a.push(measure(&base));
        }
    }
    let a = medians(&a);
    let b = medians(&b);
    assert!(a.keys().eq(b.keys()), "different workloads");
    let ms = |ns: u64| ns as f64 / 1e6;
    println!(
        "Median milliseconds (base -> working tree), gating on {} p99",
        if cpu { "CPU" } else { "wall" }
    );
    println!(
        "{:34}  {:^15}  {:^15}  {:^15}  Budget  Result",
        "Workload", "Wall p50", "Wall p99", "CPU p99"
    );
    let mut failed = 0;
    for (name, old) in a {
        let new = &b[&name];
        same_workload(&old, new);
        let wall = check(old.p99, new.p99, new.budget);
        let verdict = if cpu {
            check(old.cpu99, new.cpu99, new.budget)
        } else {
            wall
        };
        let warn = if cpu && wall != "ok" {
            format!(" (wall {wall})")
        } else {
            String::new()
        };
        println!(
            "{name:34}  {:6.2} -> {:5.2}  {:6.2} -> {:5.2}  {:6.2} -> {:5.2}  {:6.2}  {verdict}{warn}",
            ms(old.p50),
            ms(new.p50),
            ms(old.p99),
            ms(new.p99),
            ms(old.cpu99),
            ms(new.cpu99),
            ms(new.budget),
        );
        failed += usize::from(verdict != "ok");
    }
    assert_eq!(failed, 0, "latency thresholds exceeded");
}

#[test]
fn checks_both_regressions_and_budgets() {
    assert_eq!(check(1_000_000, 1_150_000, 2_000_000), "ok");
    assert_eq!(check(1_000_000, 1_150_001, 2_000_000), "REGRESSION");
    assert_eq!(check(100_000, 190_000, 2_000_000), "ok");
    assert_eq!(check(2_000_000, 2_000_001, 2_000_000), "OVER BUDGET");
}

#[test]
fn takes_medians_for_each_clock_independently() {
    let runs = [
        parse("timing\tx\t1\t9\t7\t12\t10"),
        parse("timing\tx\t2\t4\t1\t12\t10"),
        parse("timing\tx\t3\t5\t2\t12\t10"),
    ];
    let x = &medians(&runs)["x"];
    assert_eq!((x.p50, x.p99, x.cpu99), (2, 5, 2));
}

#[test]
#[should_panic(expected = "different workloads")]
fn rejects_missing_rows() {
    let run = "timing\tx\t1\t2\t3\t4\t5";
    medians(&[
        parse(run),
        parse(run),
        parse(&format!("{run}\ntiming\ty\t1\t2\t3\t4\t5")),
    ]);
}
