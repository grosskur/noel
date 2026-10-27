//! Records what `M-x version` reports besides the package version: the
//! target, and when built from a git checkout, the commit and its date.

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = std::env::var("TARGET").unwrap_or_default();
    println!("cargo:rustc-env=GMACS_TARGET={target}");
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let (commit, date) = git(&["log", "-1", "--format=%h %cs"])
        .and_then(|s| {
            let (c, d) = s.split_once(' ')?;
            Some((c.to_string(), d.to_string()))
        })
        .unwrap_or_default();
    println!("cargo:rustc-env=GMACS_COMMIT={commit}");
    println!("cargo:rustc-env=GMACS_COMMIT_DATE={date}");
    // Run again when the commit changes: HEAD, the branch it names, and
    // packed refs. A path that doesn't exist would make every build run
    // this again, so only existing ones are watched.
    let mut watch = vec!["HEAD".to_string(), "packed-refs".to_string()];
    if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watch.push(r);
    }
    for w in watch {
        if let Some(p) = git(&["rev-parse", "--path-format=absolute", "--git-path", &w])
            && Path::new(&p).exists()
        {
            println!("cargo:rerun-if-changed={p}");
        }
    }
}
