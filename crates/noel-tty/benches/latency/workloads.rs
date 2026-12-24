//! Additional frame workloads and filesystem latency. Setup, pacing and
//! waiting for a pending syntax tree are outside the timed frame.

use std::cell::RefCell;
use std::fs;
use std::io::Write;
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use noel_core::grid::Grid;
use noel_core::process::{ProcKind, Program, Start};
use noel_core::settings::{SettingId, Value};
use noel_core::testing::{Harness, HeadlessFrontend};
use noel_core::{
    BufferKind, CmdError, Event, Frontend, Mode, Poll, TermCaps, commands, files, lsp, parse_keys,
};
use noel_tty::Renderer;

use super::{frame, percentile, report, text_file};

pub(super) fn run(keys: &str, rust: &str) {
    let start = Instant::now();
    let broken = format!("fn broken( {{ let missing = ;\n{rust}");
    let mut malformed = Harness::with_size(100, 30).file("broken.rs", &broken);
    measure("100 KB malformed Rust", &mut malformed, start, keys, false);

    let start = Instant::now();
    let mut many = Harness::with_size(100, 30).file("bench.txt", &text_file(100_000));
    for i in 0..255 {
        let path = many.dir.path().join(format!("buffer-{i}.txt"));
        fs::write(&path, "background buffer\n").unwrap();
        files::find_file_noselect(&mut many.ed, &path).unwrap();
    }
    measure("100 KB, 256 open files", &mut many, start, keys, false);
    process_output(keys);
    if let Some(server) = std::env::var_os("NOEL_BENCH_LSP") {
        live_server(server.into_string().expect("UTF-8 server path"), keys);
    } else {
        println!("Live C server skipped (set NOEL_BENCH_LSP to a clangd executable)");
    }
    // Historical checkouts can block on the FIFO. Storage measurements
    // are separate from the comparable keystroke workloads.
    if std::env::var_os("NOEL_BENCH_COMPARE").is_none() {
        filesystem();
    }
}

// An on-type request can draw before command_loop_iteration returns.
// Encode every such frame with the same renderer as the final one.
struct LiveFrontend {
    inner: HeadlessFrontend,
    renderer: Renderer,
    out: Vec<u8>,
    draws: Rc<RefCell<Vec<super::Start>>>,
}

impl Frontend for LiveFrontend {
    fn draw(&mut self, grid: &Grid, full: bool) {
        self.inner.draw(grid, full);
        self.out.clear();
        self.renderer.render(grid, full, &mut self.out);
        self.draws.borrow_mut().push(super::Start::now());
    }

    fn poll(&mut self, deadline: Option<Instant>) -> Poll {
        self.inner.poll(deadline)
    }
    fn input_pending(&mut self) -> bool {
        self.inner.input_pending()
    }
    fn bell(&mut self) {
        self.inner.bell();
    }
    fn copy_to_clipboard(&mut self, text: &str) {
        self.inner.copy_to_clipboard(text);
    }
    fn suspend(&mut self) {
        self.inner.suspend();
    }
    fn size(&self) -> (u16, u16) {
        self.inner.size()
    }
    fn caps(&self) -> TermCaps {
        self.inner.caps()
    }
}

fn measure(name: &str, h: &mut Harness, start: Instant, keys: &str, pace: bool) {
    let mut renderer = Renderer::new(true);
    let mut out = Vec::new();
    h.ed.redisplay();
    renderer.render(h.ed.last_grid.as_ref().unwrap(), true, &mut out);
    let open = start.elapsed();
    super::await_first_tree(h, &mut renderer, &mut out);
    let live = h.ed.cur().lsp.is_some();
    let draws = Rc::new(RefCell::new(Vec::with_capacity(2)));
    let mut first = Vec::new();
    if live {
        h.ed.frontend = Box::new(LiveFrontend {
            inner: h.frontend.clone(),
            renderer: std::mem::replace(&mut renderer, Renderer::new(true)),
            out: std::mem::take(&mut out),
            draws: draws.clone(),
        });
    }
    let mut frames = Vec::new();
    let mut pending = Vec::new();
    for key in parse_keys(keys).unwrap() {
        if pace {
            thread::sleep(Duration::from_millis(1));
            // A real frontend wakes the editor on server and process
            // output. The headless frontend has no wake channel.
            h.frontend.state.borrow_mut().queue.push_back(Event::Wake);
        }
        let started = super::Start::now();
        if live {
            super::dispatch(h, key);
        } else {
            frame(h, &mut renderer, &mut out, key);
        }
        if h.ed.cur().lsp.is_some() {
            let b = h.ed.current;
            lsp::flush_changes(&mut h.ed, b);
        }
        frames.push(started.elapsed());
        if live {
            let mut draws = draws.borrow_mut();
            let shown = &draws[0];
            first.push(super::Sample {
                wall: shown.wall - started.wall,
                cpu: shown.cpu - started.cpu,
            });
            draws.clear();
        }
        let b = h.ed.cur_mut();
        if let Some(syntax) = &mut b.syntax
            && !syntax.is_current()
        {
            while !syntax.is_current() {
                assert!(syntax.is_parsing() && started.wall.elapsed() < Duration::from_secs(30));
                thread::sleep(Duration::from_micros(100));
                syntax.poll(&b.text);
            }
            pending.push(started.wall.elapsed());
        }
    }
    if h.ed.cur().syntax.is_some() {
        println!(
            "{name}: {} pending trees in {} frames",
            pending.len(),
            frames.len()
        );
        if !pending.is_empty() {
            distribution("key to current syntax (pending)", pending);
        }
    }
    if live {
        report(
            "100 KB C, first frame",
            open,
            first,
            Duration::from_millis(2),
        );
    }
    report(name, open, frames, Duration::from_millis(2));
}

/// Run the benchmark executable itself as a paced output producer, so
/// that the process reader and filter remain active across keystrokes.
pub(super) fn produce_output() {
    let line = "process output ".repeat(20);
    for i in 0..400 {
        println!("{i} {line}");
        thread::sleep(Duration::from_millis(1));
    }
}

fn process_output(keys: &str) {
    let start = Instant::now();
    let mut h = Harness::with_size(100, 30).file("bench.txt", &text_file(100_000));
    let buffer = h.ed.create_buffer(
        "*Async Shell Command*",
        BufferKind::Special,
        Mode::ShellCommand,
    );
    let exe = std::env::current_exe()
        .unwrap()
        .into_os_string()
        .into_string()
        .unwrap();
    h.ed.start_process(Start {
        name: "Shell".into(),
        kind: ProcKind::AsyncShell,
        program: Program::Argv(vec![exe, "--process-output".into()]),
        dir: h.dir.path().to_owned(),
        buffer,
    })
    .unwrap();
    measure("100 KB with process output", &mut h, start, keys, true);
    let during = h.ed.buf(buffer).len();
    assert!(during > 0, "no process output arrived during typing");
    h.ed.wait_for_processes(Duration::from_secs(5));
    assert!(h.ed.buf(buffer).contents().contains("399 process output "));
    println!("{during} bytes processed while typing");
}

fn live_server(server: String, keys: &str) {
    let start = Instant::now();
    let mut h = Harness::with_size(100, 30);
    h.ed.settings
        .user
        .insert(SettingId::EglotServerProgram, Value::StrList(vec![server]));
    let line = "/* A line of sample C source. */\n";
    let src = format!(
        "int main(void) {{ return 0; }}\n{}",
        line.repeat(100_000 / line.len())
    );
    let mut h = h.file("bench.c", &src).keys("M-x eglot RET");
    lsp::sync_all(&mut h.ed, Duration::from_secs(10));
    let sid = lsp::managing(&h.ed, h.ed.current).expect("C server did not start");
    measure("100 KB C with live server", &mut h, start, keys, true);
    lsp::sync_all(&mut h.ed, Duration::from_secs(10));
    assert_eq!(lsp::managing(&h.ed, h.ed.current), Some(sid));
    assert!(h.ed.cur().lsp.as_ref().unwrap().docver > 0);
    lsp::shutdown(&mut h.ed, sid, false);
}

fn distribution(name: &str, mut samples: Vec<Duration>) {
    let p50 = percentile(&mut samples, 0.5);
    let p99 = percentile(&mut samples, 0.99);
    println!(
        "{name:<34} {:>5} runs  p50 {p50:>9.2?}  p99 {p99:>9.2?}",
        samples.len()
    );
}

fn filesystem() {
    // TMPDIR selects a real storage device for these measurements.
    let src = text_file(1_000_000);
    let mut h = Harness::new().file("sync.txt", &src);
    let b = h.ed.current;
    let dir = h.dir.path().to_owned();
    for i in 0..32 {
        let sub = dir.join(format!("tree-{i}"));
        fs::create_dir(&sub).unwrap();
        for j in 0..32 {
            fs::write(sub.join(format!("file-{j}.txt")), "").unwrap();
        }
    }
    let mut walks = Vec::new();
    let mut writes = Vec::new();
    for _ in 0..20 {
        let start = Instant::now();
        let paths = commands::project::files_of(&mut h.ed, &dir).unwrap();
        walks.push(start.elapsed());
        assert!(paths.len() >= 1025);
        h.ed.buf_mut(b).text.insert(0, "x").unwrap();
        let start = Instant::now();
        commands::files::save_buffer_impl(&mut h.ed, b).unwrap();
        writes.push(start.elapsed());
    }
    assert_eq!(fs::read_to_string(dir.join("sync.txt")).unwrap(), h.text());
    distribution("non-Git project walk, 1K files", walks);
    distribution("1 MB save, rollback copy and sync", writes);
    delayed_read();
}

/// A FIFO delays EOF for 50 ms to simulate a blocked filesystem read.
/// Mark the start only after the worker opened the FIFO. The cancelled
/// command must return without publishing a partial buffer.
fn delayed_read() {
    let mut h = Harness::new();
    let path = h.dir.path().join("slow");
    assert!(
        Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let mut samples = Vec::new();
    for _ in 0..10 {
        let sender = path.clone();
        let quit = h.frontend.state.borrow().interrupt.clone();
        let writer = thread::spawn(move || {
            let mut pipe = fs::OpenOptions::new().write(true).open(sender).unwrap();
            pipe.write_all(b"partial").unwrap();
            thread::sleep(Duration::from_millis(2));
            let start = Instant::now();
            quit.store(true, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(50));
            drop(pipe);
            start
        });
        let result = files::find_file_noselect(&mut h.ed, &path);
        let returned = Instant::now();
        let start = writer.join().unwrap();
        assert!(matches!(result, Err(CmdError::Quit)));
        assert!(files::find_file_buffer(&h.ed, &path).is_none());
        samples.push(returned.duration_since(start));
    }
    distribution("C-g during 50 ms stalled read", samples);
}
