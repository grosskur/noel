//! Indentation tools that need files outside the repository, so they are
//! `#[ignore]`d.
//!
//! The corpus measurement (design §24.6) reindents every line of the
//! author's own code and reports, per language, how many lines keep their
//! indentation:
//!
//! ```text
//! cargo test --release -p noel-syntax --test indent_corpus corpus -- --ignored --nocapture
//! ```
//!
//! It reads the git repositories directly under `NOEL_INDENT_CORPUS`
//! (default `~/code`) whose history is mostly by `NOEL_INDENT_AUTHOR`
//! (default Alan Grosskurth), and takes their tracked files, except
//! `vendor/`, `third_party/`, `node_modules/`, generated files, and files
//! the language's formatter would change (gofmt, rustfmt, and dprint when
//! `NOEL_DPRINT` names the binary and `NOEL_DPRINT_CONFIG` its config).
//! Languages without a formatter on hand are measured over every file,
//! with the indentation offset guessed from the file.
//!
//! `NOEL_INDENT_LANGS=go,rust` limits the languages, and
//! `NOEL_INDENT_SHOW=N` prints up to N lines that would change for each
//! language, to turn into test cases. Nothing from the corpus belongs in
//! the repository.
//!
//! `NOEL_INDENT_DUMP=FILE ... cargo test -p noel-syntax --test
//! indent_corpus dump -- --ignored --nocapture` prints syntax trees.

#[path = "indent/common.rs"]
mod common;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use noel_syntax::{Detected, IndentOptions, IndentStrategy, Lang, detect};

#[test]
#[ignore]
fn corpus() {
    let home = std::env::var("HOME").unwrap_or_default();
    let root = std::env::var("NOEL_INDENT_CORPUS").unwrap_or(format!("{home}/code"));
    let author = std::env::var("NOEL_INDENT_AUTHOR").unwrap_or("Alan Grosskurth".into());
    let only: Option<Vec<String>> = std::env::var("NOEL_INDENT_LANGS")
        .ok()
        .map(|s| s.split(',').map(str::to_string).collect());
    let show: usize = std::env::var("NOEL_INDENT_SHOW")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut repos: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.join(".git").exists())
        .collect();
    repos.sort();

    let retype: usize = std::env::var("NOEL_INDENT_RETYPE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut totals: BTreeMap<&str, (usize, common::Report)> = BTreeMap::new();
    let mut spent: BTreeMap<&str, std::time::Duration> = BTreeMap::new();
    let mut retyped: BTreeMap<&str, common::Report> = BTreeMap::new();
    let mut shown: BTreeMap<&str, usize> = BTreeMap::new();
    let mut skipped: BTreeMap<&str, usize> = BTreeMap::new();
    let mut measured_repos = Vec::new();
    for repo in &repos {
        let authors = git(repo, &["log", "--format=%an"]);
        let total = authors.lines().count();
        let mine = authors.lines().filter(|a| *a == author).count();
        if total == 0 || mine * 2 <= total {
            continue;
        }
        measured_repos.push(repo.file_name().unwrap().to_string_lossy().to_string());
        for file in git(repo, &["ls-files"]).lines() {
            if ["vendor/", "third_party/", "node_modules/"]
                .iter()
                .any(|d| file.starts_with(d) || file.contains(&format!("/{d}")))
            {
                continue;
            }
            let path = repo.join(file);
            let Ok(src) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Detected::Lang(lang) = detect(&path, &src) else {
                continue;
            };
            let info = lang.info();
            if info.indent == IndentStrategy::None {
                continue;
            }
            if only
                .as_ref()
                .is_some_and(|o| !o.iter().any(|l| l == info.name))
            {
                continue;
            }
            if generated(file, &src) {
                continue;
            }
            match formatted(lang, &path, &src) {
                Some(true) | None => {}
                Some(false) => {
                    *skipped.entry(info.name).or_default() += 1;
                    continue;
                }
            }
            let tw = 8;
            let mut opts = IndentOptions::new(lang, tw);
            let mut tabs = info.tabs.unwrap_or(false);
            if guess_offset(lang) {
                tabs = tabs_in(&src);
                if tabs {
                    opts.offset = tw;
                } else if let Some(off) = offset_of(&src) {
                    opts.offset = off;
                }
            }
            let started = std::time::Instant::now();
            let r = common::reindent_with(lang, &src, &opts, tabs);
            *spent.entry(info.name).or_default() += started.elapsed();
            let n = shown.entry(info.name).or_default();
            let lines: Vec<&str> = src.split('\n').collect();
            for (line, want, have) in &r.failures {
                if *n >= show {
                    break;
                }
                *n += 1;
                println!(
                    "{}:{line}: want {:?} have {:?}",
                    path.display(),
                    common::show(want),
                    common::show(have)
                );
                for (i, l) in lines
                    .iter()
                    .enumerate()
                    .take(*line + 1)
                    .skip(line.saturating_sub(4))
                {
                    let mark = if i + 1 == *line { '>' } else { ' ' };
                    println!("  {mark} {l}");
                }
            }
            let e = totals.entry(info.name).or_default();
            e.0 += 1;
            e.1.add(r);
            if retype > 0 {
                let r = common::retype(lang, &src, &opts, retype);
                for (line, want, have) in &r.failures {
                    if *n >= show {
                        break;
                    }
                    *n += 1;
                    println!(
                        "{}:{line}: blank line: got {want} want {have}",
                        path.display()
                    );
                    for (i, l) in lines
                        .iter()
                        .enumerate()
                        .take(*line + 1)
                        .skip(line.saturating_sub(4))
                    {
                        let mark = if i + 1 == *line { '>' } else { ' ' };
                        println!("  {mark} {l}");
                    }
                }
                retyped.entry(info.name).or_default().add(r);
            }
        }
    }

    println!("repositories: {}", measured_repos.join(", "));
    println!(
        "{:<11} {:>6} {:>8} {:>9} {:>7} {:>8} {:>9} {:>8}",
        "language", "files", "lines", "unchanged", "%", "kept", "1st cand", "µs/line"
    );
    for (name, (files, r)) in &totals {
        let pct = 100.0 * r.unchanged as f64 / r.lines.max(1) as f64;
        let first = if r.cycled > 0 {
            format!("{:.1}%", 100.0 * r.first as f64 / r.cycled as f64)
        } else {
            "-".into()
        };
        // Parsing included.
        let per_line = spent[name].as_secs_f64() * 1e6 / r.lines.max(1) as f64;
        println!(
            "{name:<11} {files:>6} {:>8} {:>9} {pct:>6.2}% {:>8} {first:>9} {per_line:>8.1}",
            r.lines, r.unchanged, r.kept
        );
    }
    if retype > 0 {
        println!("blank lines (every {retype}th line emptied and reindented):");
        println!(
            "{:<11} {:>8} {:>9} {:>7} {:>10}",
            "language", "lines", "right", "%", "reachable"
        );
        for (name, r) in &retyped {
            let pct = 100.0 * r.unchanged as f64 / r.lines.max(1) as f64;
            let reach = if r.cycled > 0 {
                format!("{:.1}%", 100.0 * r.first as f64 / r.cycled as f64)
            } else {
                "-".into()
            };
            println!(
                "{name:<11} {:>8} {:>9} {pct:>6.2}% {reach:>10}",
                r.lines, r.unchanged
            );
        }
    }
    for (name, n) in &skipped {
        println!("{name}: skipped {n} files the formatter would change");
    }
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn generated(file: &str, src: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    let head: String = src.lines().take(5).collect::<Vec<_>>().join("\n");
    src.len() > 512 * 1024
        || head.contains("Code generated")
        || head.contains("DO NOT EDIT")
        || head.contains("@generated")
        || head.contains("autogenerated")
        || name.ends_with(".pb.go")
        || name.contains("_pb.")
        || name.contains(".gen.")
        || name.contains(".generated.")
        || name.contains(".min.")
        || name.ends_with(".expected.json")
        || name == "package-lock.json"
        || file.starts_with("dist/")
        || file.contains("/dist/")
}

/// Whether the language's formatter would leave `src` alone, or `None`
/// when there is no formatter to ask.
fn formatted(lang: Lang, path: &Path, src: &str) -> Option<bool> {
    match lang {
        Lang::Go => {
            let out = Command::new("gofmt").arg("-l").arg(path).output().ok()?;
            Some(out.status.success() && out.stdout.is_empty())
        }
        Lang::Rust => {
            let dir = path.parent()?;
            Some(["2024", "2021"].iter().any(|ed| {
                pipe(
                    Command::new("rustfmt")
                        .args(["--edition", ed, "--emit", "stdout"])
                        .current_dir(dir),
                    src,
                )
                .is_some_and(|out| out == src)
            }))
        }
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript => {
            // dprint is the formatter noel runs; a repository may format
            // with Biome or Prettier instead, which indent the same way.
            let name = path.file_name()?.to_str()?;
            let mut asked = false;
            if let (Ok(dprint), Ok(config)) = (
                std::env::var("NOEL_DPRINT"),
                std::env::var("NOEL_DPRINT_CONFIG"),
            ) {
                asked = true;
                let out = pipe(
                    Command::new(dprint).args(["fmt", "--config", &config, "--stdin", name]),
                    src,
                );
                if out.is_some_and(|out| out == src) {
                    return Some(true);
                }
            }
            if let Ok(prettier) = std::env::var("NOEL_PRETTIER") {
                asked = true;
                let out = pipe(
                    Command::new(prettier)
                        .arg("--stdin-filepath")
                        .arg(path)
                        .current_dir(path.parent()?),
                    src,
                );
                if out.is_some_and(|out| out == src) {
                    return Some(true);
                }
            }
            // Biome from the repository, with its configuration.
            let mut dir = path.parent();
            while let Some(d) = dir {
                let biome = d.join("node_modules/.bin/biome");
                if d.join("biome.json").exists() && biome.exists() {
                    asked = true;
                    let out = pipe(
                        Command::new(biome)
                            .arg("format")
                            .arg(format!("--stdin-file-path={}", path.display()))
                            .current_dir(d),
                        src,
                    );
                    if out.is_some_and(|out| out == src) {
                        return Some(true);
                    }
                    break;
                }
                dir = d.parent();
            }
            asked.then_some(false)
        }
        _ => None,
    }
}

fn pipe(cmd: &mut Command, input: &str) -> Option<String> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let input = input.to_string();
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let out = child.wait_with_output().ok()?;
    let _ = writer.join();
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Languages whose offset differs from file to file in the corpus,
/// because nothing formats them: guess it from the file, as a user would
/// set it for the project.
fn guess_offset(lang: Lang) -> bool {
    !matches!(
        lang,
        Lang::Go
            | Lang::Rust
            | Lang::TypeScript
            | Lang::Tsx
            | Lang::JavaScript
            | Lang::Make
            | Lang::Zig
            | Lang::Cmake
    )
}

/// Whether `src` indents with tabs: its first indented non-comment-star line does.
fn tabs_in(src: &str) -> bool {
    src.lines()
        .find(|l| {
            let t = l.trim_start();
            l.starts_with([' ', '\t']) && !t.is_empty() && !t.starts_with('*')
        })
        .is_some_and(|l| l.starts_with('\t'))
}

/// The most common indentation step in `src`. The `*` lines of a block
/// comment sit one column in from its `/*`, so they would count as steps
/// of 1, outnumbering the real ones in a file with a doc comment on every
/// declaration.
fn offset_of(src: &str) -> Option<usize> {
    let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
    let mut prev = 0;
    for line in src.lines() {
        let star = line
            .trim_start()
            .strip_prefix('*')
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '/']));
        if line.trim().is_empty() || line.starts_with('\t') || star {
            continue;
        }
        let ind = line.len() - line.trim_start_matches(' ').len();
        if ind > prev && ind - prev <= 8 {
            *counts.entry(ind - prev).or_default() += 1;
        }
        prev = ind;
    }
    counts
        .into_iter()
        .max_by_key(|&(k, n)| (n, k))
        .map(|(k, _)| k)
}

#[test]
#[ignore]
fn dump() {
    let Ok(paths) = std::env::var("NOEL_INDENT_DUMP") else {
        return;
    };
    for path in paths.split_whitespace() {
        dump_file(path);
    }
}

/// Measure indentation on a flat or nested directory of source files
/// (`NOEL_INDENT_DIR`), reporting parse errors, unchanged line rate,
/// top failure clusters (`NOEL_INDENT_CLUSTERS=N`), and optional blank-line
/// retype rate (`NOEL_INDENT_RETYPE=N`).
#[test]
#[ignore]
fn dir() {
    let Ok(root) = std::env::var("NOEL_INDENT_DIR") else {
        return;
    };
    let clusters_limit: usize = std::env::var("NOEL_INDENT_CLUSTERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(25);
    let show: usize = std::env::var("NOEL_INDENT_SHOW")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let retype: usize = std::env::var("NOEL_INDENT_RETYPE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut files = Vec::new();
    let mut stack = vec![PathBuf::from(&root)];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                files.push(p);
            }
        }
    }
    files.sort();
    let mut total = common::Report::default();
    let mut retyped = common::Report::default();
    let mut file_count = 0usize;
    let mut error_files = 0usize;
    let mut error_lines_bad = 0usize;
    type ClusterKey = (String, String, String, isize);
    let mut clusters: BTreeMap<ClusterKey, (usize, String)> = BTreeMap::new();
    let mut shown = 0usize;
    let lang_filter = std::env::var("NOEL_INDENT_LANG").ok();
    for path in &files {
        let Ok(src) = std::fs::read_to_string(path) else {
            continue;
        };
        let Detected::Lang(lang) = detect(path, &src) else {
            continue;
        };
        if let Some(want) = &lang_filter
            && lang.info().name != want
        {
            continue;
        }
        let info = lang.info();
        if info.indent == IndentStrategy::None {
            continue;
        }
        file_count += 1;
        let tabs = info.tabs.unwrap_or_else(|| tabs_in(&src));
        let mut opts = IndentOptions::new(lang, if tabs { info.indent_offset.max(2) } else { 8 });
        if matches!(lang, Lang::Astro | Lang::Vue | Lang::Svelte) {
            opts.css_offset = opts.offset;
            opts.js_offset = opts.offset;
        }
        let tree = common::parse(lang, &src);
        let has_err = tree.root_node().has_error();
        if has_err {
            error_files += 1;
        }
        let r = common::reindent_with(lang, &src, &opts, tabs);
        if has_err {
            error_lines_bad += r.failures.len();
        }
        let text = noel_text::Text::from_str(&src);
        let lines: Vec<&str> = src.split('\n').collect();
        for (line_1, want, have) in &r.failures {
            let line = line_1 - 1;
            let start = text.line_start(line);
            let mut bol = start;
            while matches!(text.byte_at(bol), Some(b' ' | b'\t')) {
                bol += 1;
            }
            let mut node = tree
                .root_node()
                .descendant_for_byte_range(bol, bol)
                .unwrap();
            while let Some(p) = node.parent() {
                if p.start_byte() == bol && p.id() != tree.root_node().id() {
                    node = p;
                } else {
                    break;
                }
            }
            let parent = node.parent().map_or("NONE", |p| p.kind()).to_string();
            let gp = node
                .parent()
                .and_then(|p| p.parent())
                .map_or("NONE", |p| p.kind())
                .to_string();
            let diff = want.len() as isize - have.len() as isize;
            let key = (node.kind().to_string(), parent, gp, diff);
            let entry = clusters.entry(key).or_insert_with(|| {
                let ctx: Vec<String> = lines
                    .iter()
                    .enumerate()
                    .take(*line_1 + 1)
                    .skip(line_1.saturating_sub(4))
                    .map(|(i, l)| format!("  {} {l}", if i + 1 == *line_1 { '>' } else { ' ' }))
                    .collect();
                (
                    0,
                    format!(
                        "{}:{line_1}: got {} want {}\n{}",
                        path.file_name().unwrap().to_string_lossy(),
                        want.len(),
                        have.len(),
                        ctx.join("\n")
                    ),
                )
            });
            entry.0 += 1;
            if shown < show {
                shown += 1;
                println!(
                    "{}:{line_1}: got {} want {}",
                    path.display(),
                    want.len(),
                    have.len()
                );
                for (i, l) in lines
                    .iter()
                    .enumerate()
                    .take(*line_1 + 1)
                    .skip(line_1.saturating_sub(4))
                {
                    let mark = if i + 1 == *line_1 { '>' } else { ' ' };
                    println!("  {mark} {l}");
                }
            }
        }
        total.add(r);
        if retype > 0 {
            retyped.add(common::retype(lang, &src, &opts, retype));
        }
    }
    let pct = 100.0 * total.unchanged as f64 / total.lines.max(1) as f64;
    println!(
        "{root}: {file_count} files ({error_files} with parse errors, {error_lines_bad} err-file mismatches), {}/{} lines unchanged ({pct:.2}%), {} kept",
        total.unchanged, total.lines, total.kept
    );
    if retype > 0 {
        let rpct = 100.0 * retyped.unchanged as f64 / retyped.lines.max(1) as f64;
        println!(
            "  retype (1/{retype}): {}/{} ({rpct:.2}%)",
            retyped.unchanged, retyped.lines
        );
    }
    let mut ranked: Vec<_> = clusters.into_iter().collect();
    ranked.sort_by_key(|a| std::cmp::Reverse(a.1.0));
    for ((node, parent, gp, diff), (count, sample)) in ranked.into_iter().take(clusters_limit) {
        println!("\n[{count:5}] node={node:?} parent={parent:?} gp={gp:?} delta={diff:+}");
        println!("{sample}");
    }
}

fn dump_file(path: &str) {
    println!("== {path}");
    let src = std::fs::read_to_string(path).unwrap();
    let Detected::Lang(lang) = detect(Path::new(path), &src) else {
        panic!("no language for {path}");
    };
    let tree = common::parse(lang, &src);
    let mut cursor = tree.walk();
    let mut depth = 0;
    loop {
        let node = cursor.node();
        let field = cursor
            .field_name()
            .map(|f| format!("{f}: "))
            .unwrap_or_default();
        let kind = if node.is_named() {
            node.kind().to_string()
        } else {
            format!("{:?}", node.kind())
        };
        let p = node.start_position();
        println!(
            "{:indent$}{field}{kind} {}:{}",
            "",
            p.row + 1,
            p.column,
            indent = depth * 2
        );
        if cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
            depth -= 1;
        }
    }
}
