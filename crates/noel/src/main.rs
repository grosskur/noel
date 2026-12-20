//! The noel binary: command line, terminal setup, signals.
//!
//! `noel [-nw] [-q|-Q] [--check-config|--print-settings|--health [FILE]] [+LINE[:COL]] FILE...`

use std::path::PathBuf;
use std::process::ExitCode;

use noel_core::editor::{Editor, Options, Paths};
use noel_core::frontend::{Event, Signal};
use noel_core::testing::HeadlessFrontend;

struct Args {
    no_config: bool,
    check_config: bool,
    print_settings: bool,
    health: bool,
    /// Files to visit, each with an optional `+LINE[:COL]`.
    files: Vec<(PathBuf, Option<(usize, usize)>)>,
}

fn usage() -> ! {
    eprintln!(
        "usage: noel [-nw] [-q|-Q] [--check-config|--print-settings|--health [FILE]] [+LINE[:COL]] FILE..."
    );
    std::process::exit(2);
}

fn parse_args() -> Args {
    let mut a = Args {
        no_config: false,
        check_config: false,
        print_settings: false,
        health: false,
        files: Vec::new(),
    };
    let mut pos = None;
    let mut only_files = false;
    for arg in std::env::args_os().skip(1) {
        let s = arg.to_string_lossy();
        if !only_files {
            match s.as_ref() {
                "-nw" | "--no-window-system" => continue,
                "-q" | "-Q" | "--no-init-file" | "--quick" => {
                    a.no_config = true;
                    continue;
                }
                "--check-config" => {
                    a.check_config = true;
                    continue;
                }
                "--print-settings" => {
                    a.print_settings = true;
                    continue;
                }
                "--health" => {
                    a.health = true;
                    continue;
                }
                "--" => {
                    only_files = true;
                    continue;
                }
                "-h" | "--help" => usage(),
                "--version" => {
                    println!("{}", noel_core::commands::help::version_string());
                    std::process::exit(0);
                }
                _ => {}
            }
            if let Some(rest) = s.strip_prefix('+') {
                let (line, col) = rest.split_once(':').unwrap_or((rest, "0"));
                match (line.parse::<usize>(), col.parse::<usize>()) {
                    (Ok(l), Ok(c)) => {
                        pos = Some((l.max(1), c));
                        continue;
                    }
                    _ => usage(),
                }
            }
            if s.starts_with('-') && s.len() > 1 {
                eprintln!("noel: unknown option {s}");
                usage();
            }
        }
        a.files.push((PathBuf::from(arg), pos.take()));
    }
    if a.health
        && (a.files.len() > 1
            || pos.is_some()
            || a.files.first().is_some_and(|(_, pos)| pos.is_some())
            || a.print_settings
            || a.check_config)
    {
        usage();
    }
    a
}

/// XDG directories, falling back to `~/.local/state` and `~/.config`.
fn paths() -> Paths {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = |var: &str, fallback: &str| -> Option<PathBuf> {
        match std::env::var_os(var) {
            Some(v) if !v.is_empty() => Some(PathBuf::from(v)),
            _ => home.as_ref().map(|h| h.join(fallback)),
        }
    };
    Paths {
        state_dir: xdg("XDG_STATE_HOME", ".local/state").map(|d| d.join("noel")),
        config_file: xdg("XDG_CONFIG_HOME", ".config").map(|d| d.join("noel").join("config.toml")),
        home,
    }
}

fn diagnostic_editor(paths: Paths, no_config: bool) -> Editor {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    Editor::new(
        Box::new(HeadlessFrontend::new(80, 24)),
        Options {
            paths,
            cwd,
            no_config,
            text_mode_only: false,
            processors: None,
            batch_display: false,
        },
    )
}

fn health(paths: Paths, args: &Args) -> ExitCode {
    let ed = diagnostic_editor(paths, args.no_config);
    let file = args.files.first().map(|(path, _)| path.as_path());
    let (report, warnings) = noel_core::config::health::report(ed, file);
    print!("{report}");
    if warnings.is_empty() {
        ExitCode::SUCCESS
    } else {
        for warning in warnings {
            eprintln!("{warning}");
        }
        ExitCode::FAILURE
    }
}

/// `noel --check-config`: validate the user config and exit.
fn check_config(paths: Paths) -> ExitCode {
    let Some(file) = paths.config_file.clone() else {
        eprintln!("noel: no config file location (HOME is not set)");
        return ExitCode::FAILURE;
    };
    let mut ed = diagnostic_editor(paths, false);
    let warnings = noel_core::config::load_user_config(&mut ed);
    if warnings.is_empty() {
        println!("{}: OK", file.display());
        ExitCode::SUCCESS
    } else {
        for w in &warnings {
            println!("{w}");
        }
        ExitCode::FAILURE
    }
}

/// `noel --print-settings`: the settings with the user config applied
/// (none with `-Q`), as `config::settings_report` prints them.
fn print_settings(paths: Paths, no_config: bool) -> ExitCode {
    let mut ed = diagnostic_editor(paths, no_config);
    if !no_config {
        for w in noel_core::config::load_user_config(&mut ed) {
            eprintln!("{w}");
        }
    }
    print!("{}", noel_core::config::settings_report(&ed));
    ExitCode::SUCCESS
}

/// Visits the command-line files and arranges windows as Emacs does: the
/// last file in the selected window, a second window for another.
fn visit_files(ed: &mut Editor, files: &[(PathBuf, Option<(usize, usize)>)]) {
    let mut shown = Vec::new();
    for (path, pos) in files {
        match ed.visit_startup_file(path, *pos) {
            Ok(()) => shown.push(ed.current),
            Err(e) => {
                let msg = e.to_string();
                ed.message(msg);
            }
        }
    }
    if shown.len() >= 2 {
        let last = *shown.last().unwrap();
        let other = shown[shown.len() - 2];
        let w = noel_core::commands::windows::pop_to_buffer_other_window(ed, shown[0]);
        if other != shown[0] {
            ed.set_window_buffer(w, other);
        }
        let sel = ed
            .tree
            .leaves()
            .into_iter()
            .find(|&x| ed.win(x).buffer == last)
            .unwrap_or(ed.selected);
        ed.select_window(sel);
    }
}

fn main() -> ExitCode {
    let args = parse_args();
    let paths = paths();
    if args.health {
        return health(paths, &args);
    }
    if args.check_config {
        return check_config(paths);
    }
    if args.print_settings {
        return print_settings(paths, args.no_config);
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));

    noel_tty::install_panic_hook();
    let frontend = match noel_tty::TtyFrontend::new() {
        Ok(f) => f,
        Err(e) => {
            eprintln!("noel: cannot open the terminal: {e}");
            return ExitCode::FAILURE;
        }
    };
    let sender = frontend.event_sender();
    // Signals arrive as events (design §21).
    let signals = signal_hook::iterator::Signals::new([
        signal_hook::consts::SIGHUP,
        signal_hook::consts::SIGTERM,
        signal_hook::consts::SIGTSTP,
        signal_hook::consts::SIGCONT,
    ])
    .ok();
    if let Some(mut sigs) = signals {
        std::thread::spawn(move || {
            for sig in sigs.forever() {
                let s = match sig {
                    signal_hook::consts::SIGHUP => Signal::Hup,
                    signal_hook::consts::SIGTERM => Signal::Term,
                    signal_hook::consts::SIGTSTP => Signal::Tstp,
                    _ => Signal::Cont,
                };
                if sender.send(Event::Signal(s)).is_err() {
                    break;
                }
            }
        });
    }

    // Queries in the config directory override the built-in ones
    // (design §15.2).
    if !args.no_config {
        let dir = paths
            .config_file
            .as_ref()
            .and_then(|f| f.parent())
            .map(|d| d.join("queries"));
        noel_syntax::set_query_dir(dir);
    }
    let options = Options {
        paths,
        cwd,
        no_config: args.no_config,
        text_mode_only: false,
        processors: None,
        batch_display: false,
    };
    let mut ed = Editor::new(Box::new(frontend), options);
    if !args.no_config {
        let warnings = noel_core::config::load_user_config(&mut ed);
        noel_core::config::show_warnings(&mut ed, &warnings);
    }
    visit_files(&mut ed, &args.files);
    // Commands and redisplay catch their own panics; a panic anywhere else
    // in the command loop still saves what it can (design §22). The panic
    // hook has already restored the terminal and printed the message.
    let code = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ed.run())) {
        Ok(code) => code,
        Err(panic) => {
            let msg = panic
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".into());
            noel_core::files::record_crash(&mut ed, "the command loop", &msg);
            70
        }
    };
    noel_core::files::delete_all_auto_saves(&mut ed);
    drop(ed);
    noel_tty::restore_terminal();
    ExitCode::from(code.clamp(0, 255) as u8)
}
