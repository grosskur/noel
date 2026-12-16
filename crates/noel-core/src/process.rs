//! Subprocesses (design §18).
//!
//! Every subprocess runs `sh -c COMMAND` (or a program and its arguments,
//! for formatters) in its own process group, so that signalling the group
//! reaches its children too. The environment adds `TERM=dumb` and
//! `NOEL=1`.
//!
//! - Asynchronous processes (`M-x compile`, `M-&`) live in the
//!   [`ProcessTable`]. Their stdout and stderr are merged on a PTY or pipe; a
//!   reader thread sends what it reads and a waiter thread sends the exit
//!   status, both through the table's channel, and wake the event loop.
//!   The editor drains the channel ([`Editor::poll_processes`]), appends
//!   the output to the process's buffer and, once the process has exited
//!   and its output has ended, runs its sentinel.
//! - Synchronous ones (`M-!`, `M-|`, formatters) are waited for by the
//!   command that runs them ([`run_sync`]), which `C-g` and a timeout can
//!   cut short.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime};

use crate::buffer::BufferId;
use crate::command::CmdError;
use crate::editor::Editor;

/// What to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Program {
    /// A shell command line, run with `sh -c`.
    Shell(String),
    /// A program and its arguments.
    Argv(Vec<String>),
}

impl Program {
    /// The command that runs the program, before its directory and pipes
    /// are set.
    pub fn command(&self) -> Command {
        let mut c = match self {
            Program::Shell(s) => {
                let mut c = Command::new("sh");
                c.arg("-c").arg(s);
                c
            }
            Program::Argv(argv) => {
                let mut c = Command::new(&argv[0]);
                c.args(&argv[1..]);
                c
            }
        };
        c.env("TERM", "dumb").env("NOEL", "1");
        c.process_group(0);
        c
    }

    /// How the program reads in messages: the command line, or the
    /// arguments joined by spaces.
    pub fn describe(&self) -> String {
        match self {
            Program::Shell(s) => s.clone(),
            Program::Argv(a) => a.join(" "),
        }
    }
}

/// How an asynchronous process's output and exit are handled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcKind {
    /// `M-x compile` (and `recompile`) into `*compilation*`.
    Compilation,
    /// `M-&` into `*Async Shell Command*`.
    AsyncShell,
}

pub type ProcId = u64;

/// A running or finished asynchronous process.
pub struct Process {
    pub id: ProcId,
    /// The process's name, as `list-processes` would show it:
    /// `compilation`, `Shell`.
    pub name: String,
    pub kind: ProcKind,
    pub program: Program,
    pub dir: PathBuf,
    pub buffer: BufferId,
    /// The process group, which is the shell's pid.
    pub pgid: i32,
    pub started: SystemTime,
    pub started_at: Instant,
    /// Where output goes in the buffer (the process mark).
    pub mark: noel_text::MarkerId,
    /// The exit status, once the process has exited.
    pub status: Option<ExitStatus>,
    /// Whether the output pipe has reached its end.
    eof: bool,
    /// When the process exited, if its output hasn't ended yet: something
    /// it started may hold the pipe open, so the sentinel runs soon anyway.
    exited_at: Option<Instant>,
    /// The bytes of a UTF-8 sequence that a read cut in two.
    pending: Vec<u8>,
}

impl Process {
    /// Whether the process is still running, as far as the editor knows.
    pub fn running(&self) -> bool {
        self.status.is_none()
    }

    /// Whether its output has ended: nothing it started holds the pipe.
    pub fn output_ended(&self) -> bool {
        self.eof
    }
}

/// What a process's threads report.
#[derive(Debug)]
enum ProcEvent {
    Output(ProcId, Vec<u8>),
    Eof(ProcId),
    Exit(ProcId, ExitStatus),
}

/// How long the sentinel waits for the output to end after the process
/// has exited.
const EXIT_GRACE: Duration = Duration::from_millis(200);

/// The asynchronous processes (design §18).
pub struct ProcessTable {
    pub procs: HashMap<ProcId, Process>,
    next_id: ProcId,
    tx: Sender<ProcEvent>,
    rx: Receiver<ProcEvent>,
    waker: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl ProcessTable {
    pub fn new(waker: Option<Arc<dyn Fn() + Send + Sync>>) -> ProcessTable {
        let (tx, rx) = channel();
        ProcessTable {
            procs: HashMap::new(),
            next_id: 1,
            tx,
            rx,
            waker,
        }
    }

    /// The live process whose output goes to buffer `b`.
    pub fn for_buffer(&self, b: BufferId) -> Option<&Process> {
        self.procs.values().find(|p| p.buffer == b && p.running())
    }

    /// Whether a compilation is running, which every mode line shows
    /// (`compilation-in-progress`).
    pub fn compiling(&self) -> bool {
        self.procs
            .values()
            .any(|p| p.kind == ProcKind::Compilation && p.running())
    }

    /// Whether any process is still running.
    pub fn any_running(&self) -> bool {
        self.procs.values().any(Process::running)
    }

    /// The earliest time a sentinel waiting for output to end runs anyway.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.procs
            .values()
            .filter_map(|p| p.exited_at.filter(|_| !p.eof))
            .map(|t| t + EXIT_GRACE)
            .min()
    }
}

impl Drop for ProcessTable {
    /// Nothing outlives the editor: every running process group is
    /// killed.
    fn drop(&mut self) {
        for p in self.procs.values() {
            if p.running() {
                signal_group(p.pgid, libc::SIGKILL);
            }
        }
    }
}

/// Sends `sig` to the process group `pgid`.
pub fn signal_group(pgid: i32, sig: i32) {
    if pgid > 0 {
        // SAFETY: kill(2) takes plain integers; a stale group is harmless.
        unsafe {
            libc::kill(-pgid, sig);
        }
    }
}

/// What starting an asynchronous process needs.
pub struct Start {
    pub name: String,
    pub kind: ProcKind,
    pub program: Program,
    pub dir: PathBuf,
    pub buffer: BufferId,
}

/// Give asynchronous programs a terminal for line buffering, without
/// changing the bytes that reach their filters. Stdin stays closed, as
/// neither command provides an interactive shell.
fn pty_output((cols, rows): (u16, u16)) -> io::Result<(File, File)> {
    let mut size = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let (mut master, mut slave) = (-1, -1);
    // SAFETY: openpty writes both descriptors on success. No name or
    // initial termios is requested, and size lives through the call.
    let (reader, writer) = unsafe {
        if libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut size,
        ) != 0
        {
            return Err(io::Error::last_os_error());
        }
        (File::from_raw_fd(master), File::from_raw_fd(slave))
    };
    for fd in [&reader, &writer] {
        // SAFETY: both descriptors belong to the files above.
        if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    // SAFETY: tcgetattr initializes the structure on success. Clear
    // output processing so LF doesn't turn into CR LF on the way out.
    unsafe {
        let mut attrs = std::mem::MaybeUninit::uninit();
        if libc::tcgetattr(slave, attrs.as_mut_ptr()) != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut attrs = attrs.assume_init();
        attrs.c_oflag &= !libc::OPOST;
        if libc::tcsetattr(slave, libc::TCSANOW, &attrs) != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok((reader, writer))
}

fn process_output(pty: bool, size: (u16, u16)) -> io::Result<(File, File)> {
    if pty && let Ok(pair) = pty_output(size) {
        return Ok(pair);
    }
    // Also works in containers without a PTY device.
    let (reader, writer) = io::pipe()?;
    Ok((OwnedFd::from(reader).into(), OwnedFd::from(writer).into()))
}

impl Editor {
    /// Starts an asynchronous process whose output goes to the end of
    /// `start.buffer`.
    pub fn start_process(&mut self, start: Start) -> Result<ProcId, CmdError> {
        let (reader, writer) = process_output(
            self.get::<crate::settings::s::ProcessConnectionType>(),
            self.frontend.size(),
        )
        .map_err(|e| CmdError::Internal(e.into()))?;
        let mut cmd = start.program.command();
        cmd.current_dir(&start.dir)
            .stdin(Stdio::null())
            .stdout(
                writer
                    .try_clone()
                    .map_err(|e| CmdError::Internal(e.into()))?,
            )
            .stderr(writer);
        let child = cmd.spawn().map_err(|e| {
            CmdError::user(format!(
                "Searching for program: {}, {}",
                no_such_file(&e),
                program_name(&start.program)
            ))
        })?;
        // The write end now lives only in the child, so the reader
        // sees the end of the output when the child and its children are
        // done with it.
        drop(cmd);
        let id = self.procs.next_id;
        self.procs.next_id += 1;
        let pgid = child.id() as i32;
        spawn_reader(id, reader, self.procs.tx.clone(), self.procs.waker.clone());
        spawn_waiter(id, child, self.procs.tx.clone(), self.procs.waker.clone());
        let len = self.buffers[start.buffer].text.len();
        let mark = self.buffers[start.buffer]
            .text
            .add_marker(len, noel_text::Insertion::Advance);
        self.procs.procs.insert(
            id,
            Process {
                id,
                name: start.name,
                kind: start.kind,
                program: start.program,
                dir: start.dir,
                buffer: start.buffer,
                pgid,
                started: SystemTime::now(),
                started_at: Instant::now(),
                mark,
                status: None,
                eof: false,
                exited_at: None,
                pending: Vec::new(),
            },
        );
        self.needs_redisplay = true;
        Ok(id)
    }

    /// Handles what processes have reported: appends output to their
    /// buffers and runs the sentinels of those that are done.
    pub fn poll_processes(&mut self) {
        while let Ok(ev) = self.procs.rx.try_recv() {
            self.process_event(ev);
        }
        self.finish_processes();
    }

    /// Waits until every process has finished, or `timeout` passes,
    /// handling what they report. For tests and the exit path.
    pub fn wait_for_processes(&mut self, timeout: Duration) {
        let end = Instant::now() + timeout;
        while self.procs.any_running() || self.procs.procs.values().any(|p| !p.eof) {
            let now = Instant::now();
            if now >= end {
                break;
            }
            let wait = (end - now).min(EXIT_GRACE);
            match self.procs.rx.recv_timeout(wait) {
                Ok(ev) => self.process_event(ev),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.finish_processes();
        }
        self.poll_processes();
    }

    fn process_event(&mut self, ev: ProcEvent) {
        match ev {
            ProcEvent::Output(id, bytes) => {
                let Some(p) = self.procs.procs.get_mut(&id) else {
                    return;
                };
                p.pending.extend_from_slice(&bytes);
                let text = take_utf8(&mut p.pending);
                if !text.is_empty() {
                    self.process_output(id, &text);
                }
            }
            ProcEvent::Eof(id) => {
                let Some(p) = self.procs.procs.get_mut(&id) else {
                    return;
                };
                p.eof = true;
                if !p.pending.is_empty() {
                    let text =
                        String::from_utf8_lossy(&std::mem::take(&mut p.pending)).into_owned();
                    self.process_output(id, &text);
                }
            }
            ProcEvent::Exit(id, status) => {
                if let Some(p) = self.procs.procs.get_mut(&id) {
                    p.status = Some(status);
                    p.exited_at = Some(Instant::now());
                }
            }
        }
        self.needs_redisplay = true;
    }

    /// Runs the sentinels of processes that have exited and whose output
    /// has ended (or that exited a while ago), and forgets them.
    fn finish_processes(&mut self) {
        let now = Instant::now();
        let done: Vec<ProcId> = self
            .procs
            .procs
            .values()
            .filter(|p| {
                p.status.is_some() && (p.eof || p.exited_at.is_some_and(|t| now >= t + EXIT_GRACE))
            })
            .map(|p| p.id)
            .collect();
        for id in done {
            let p = self.procs.procs.remove(&id).unwrap();
            if let Some(b) = self.buffers.get_mut(p.buffer) {
                b.text.remove_marker(p.mark);
            }
            self.process_sentinel(&p);
        }
    }

    /// Inserts `text` at the process mark of process `id`'s buffer.
    fn process_output(&mut self, id: ProcId, text: &str) {
        let p = &self.procs.procs[&id];
        let (b, mark, kind) = (p.buffer, p.mark, p.kind);
        if !self.buffers.contains_key(b) {
            return;
        }
        match kind {
            ProcKind::Compilation => crate::compile::filter(self, id, b, mark, text),
            ProcKind::AsyncShell => crate::commands::shell::async_filter(self, b, mark, text),
        }
    }

    /// Runs process `p`'s sentinel, whose buffer may have been killed.
    fn process_sentinel(&mut self, p: &Process) {
        let status = p.status.unwrap();
        match p.kind {
            ProcKind::Compilation => crate::compile::sentinel(self, p, status),
            ProcKind::AsyncShell => crate::commands::shell::async_sentinel(self, p, status),
        }
    }

    /// Kills every process, as exiting does: `SIGKILL` to each group.
    pub fn kill_all_processes(&mut self) {
        for p in self.procs.procs.values() {
            if p.running() {
                signal_group(p.pgid, libc::SIGKILL);
            }
        }
    }
}

fn spawn_reader(
    id: ProcId,
    mut reader: File,
    tx: Sender<ProcEvent>,
    waker: Option<Arc<dyn Fn() + Send + Sync>>,
) {
    std::thread::Builder::new()
        .name("noel-proc-read".into())
        .spawn(move || {
            let mut buf = vec![0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if tx.send(ProcEvent::Output(id, buf[..n].to_vec())).is_err() {
                            return;
                        }
                        if let Some(w) = &waker {
                            w();
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            let _ = tx.send(ProcEvent::Eof(id));
            if let Some(w) = &waker {
                w();
            }
        })
        .expect("spawning a process reader thread");
}

fn spawn_waiter(
    id: ProcId,
    mut child: Child,
    tx: Sender<ProcEvent>,
    waker: Option<Arc<dyn Fn() + Send + Sync>>,
) {
    std::thread::Builder::new()
        .name("noel-proc-wait".into())
        .spawn(move || {
            let status = child
                .wait()
                .unwrap_or_else(|_| ExitStatus::from_raw(255 << 8));
            let _ = tx.send(ProcEvent::Exit(id, status));
            if let Some(w) = &waker {
                w();
            }
        })
        .expect("spawning a process waiter thread");
}

/// Takes the complete UTF-8 text from the front of `bytes`, leaving a
/// sequence that the read cut in two at its end for the next read.
/// Invalid bytes become U+FFFD.
fn take_utf8(bytes: &mut Vec<u8>) -> String {
    let n = bytes.len();
    let mut keep = 0;
    for k in 1..=n.min(3) {
        let b = bytes[n - k];
        if b & 0xc0 != 0x80 {
            let len = match b {
                0xf0.. => 4,
                0xe0.. => 3,
                0xc0.. => 2,
                _ => 1,
            };
            if len > k {
                keep = k;
            }
            break;
        }
    }
    let rest = bytes.split_off(n - keep);
    let text = String::from_utf8_lossy(bytes).into_owned();
    *bytes = rest;
    text
}

/// "No such file or directory", as Emacs words a failed start.
fn no_such_file(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "No such file or directory".to_string(),
        std::io::ErrorKind::PermissionDenied => "Permission denied".to_string(),
        _ => e.to_string(),
    }
}

fn program_name(p: &Program) -> String {
    match p {
        Program::Shell(_) => "sh".to_string(),
        Program::Argv(a) => a[0].clone(),
    }
}

/// What [`run_sync`] collects.
#[derive(Debug, Default)]
pub struct SyncOutput {
    /// Standard output, and with `merge`, standard error too.
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub status: Option<ExitStatus>,
}

/// Why [`run_sync`] stopped early.
#[derive(Debug)]
pub enum SyncError {
    /// The program couldn't be started, in Emacs's words.
    Start(String),
    /// `C-g`.
    Quit,
    Timeout,
}

/// Runs `program` in `dir`, feeding it `input` and waiting for it to
/// finish, and returns its output. With `merge`, standard error goes to
/// the same pipe as standard output, as `call-process` with a buffer for
/// both does. `C-g` (and `timeout`, if given) kills the process group.
pub fn run_sync(
    ed: &mut Editor,
    program: &Program,
    dir: &Path,
    input: Option<Vec<u8>>,
    merge: bool,
    timeout: Option<Duration>,
) -> Result<SyncOutput, SyncError> {
    let name = program_name(program);
    run_sync_command(ed, program.command(), &name, dir, input, merge, timeout)
}

/// [`run_sync`] with a command from [`Program::command`] that the caller
/// has changed further, such as its environment. `name` is the program's
/// name for the error when it can't be started.
pub fn run_sync_command(
    ed: &mut Editor,
    mut cmd: Command,
    name: &str,
    dir: &Path,
    input: Option<Vec<u8>>,
    merge: bool,
    timeout: Option<Duration>,
) -> Result<SyncOutput, SyncError> {
    cmd.current_dir(dir).stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut merged_reader = None;
    if merge {
        let (r, w) = std::io::pipe().map_err(|e| SyncError::Start(e.to_string()))?;
        cmd.stdout(w.try_clone().map_err(|e| SyncError::Start(e.to_string()))?)
            .stderr(w);
        merged_reader = Some(r);
    } else {
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    }
    let mut child = cmd.spawn().map_err(|e| {
        SyncError::Start(format!(
            "Searching for program: {}, {name}",
            no_such_file(&e),
        ))
    })?;
    drop(cmd);
    let pgid = child.id() as i32;
    let (tx, rx) = channel::<(bool, Vec<u8>)>();
    let read_into = |mut r: Box<dyn Read + Send>, is_err: bool, tx: Sender<(bool, Vec<u8>)>| {
        std::thread::spawn(move || {
            let mut out = Vec::new();
            let _ = r.read_to_end(&mut out);
            let _ = tx.send((is_err, out));
        });
    };
    let mut readers = 0;
    if let Some(r) = merged_reader {
        read_into(Box::new(r), false, tx.clone());
        readers += 1;
    } else {
        read_into(Box::new(child.stdout.take().unwrap()), false, tx.clone());
        read_into(Box::new(child.stderr.take().unwrap()), true, tx.clone());
        readers += 2;
    }
    drop(tx);
    if let Some(input) = input {
        let mut stdin = child.stdin.take().unwrap();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    let start = Instant::now();
    let mut out = SyncOutput::default();
    let kill = |why: SyncError, child: &mut Child| {
        signal_group(pgid, libc::SIGKILL);
        let _ = child.wait();
        Err(why)
    };
    while readers > 0 {
        if ed.check_quit().is_err() {
            return kill(SyncError::Quit, &mut child);
        }
        if timeout.is_some_and(|t| start.elapsed() >= t) {
            return kill(SyncError::Timeout, &mut child);
        }
        match rx.recv_timeout(Duration::from_millis(10)) {
            Ok((is_err, bytes)) => {
                if is_err {
                    out.stderr = bytes;
                } else {
                    out.stdout = bytes;
                }
                readers -= 1;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                out.status = Some(status);
                break;
            }
            Ok(None) => {
                if ed.check_quit().is_err() {
                    return kill(SyncError::Quit, &mut child);
                }
                if timeout.is_some_and(|t| start.elapsed() >= t) {
                    return kill(SyncError::Timeout, &mut child);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => break,
        }
    }
    Ok(out)
}

/// Turns a sync error into the command error Emacs would show.
pub fn sync_error(e: SyncError) -> CmdError {
    match e {
        SyncError::Start(s) => CmdError::user(s),
        SyncError::Quit => CmdError::Quit,
        SyncError::Timeout => CmdError::user("Timed out"),
    }
}

/// The exit code of `status`, or for a signal, 128 plus its number, as a
/// shell would report it.
pub fn exit_code(status: ExitStatus) -> i32 {
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_split_across_reads() {
        let mut b = "aé".as_bytes()[..2].to_vec();
        assert_eq!(take_utf8(&mut b), "a");
        assert_eq!(b, vec![0xc3]);
        b.push(0xa9);
        assert_eq!(take_utf8(&mut b), "é");
        assert!(b.is_empty());
        let mut b = vec![b'x', 0xff, b'y'];
        assert_eq!(take_utf8(&mut b), "x\u{fffd}y");
    }
}
