//! A language server process and its threads (design §27.2): a writer that
//! owns the server's stdin, so a server that stops reading never blocks
//! the editor; a reader that parses frames and JSON from its stdout; a
//! reader for its stderr; and a waiter for its exit. What they report goes
//! through one channel, tagged with the caller's key, and each report
//! wakes the event loop.

use std::io::{BufReader, Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use crate::jsonrpc::{Message, frame, read_message};

/// What a server's threads report.
#[derive(Debug)]
pub enum Incoming {
    /// A message, and its JSON as it came, for the events buffer.
    Message(Message, String),
    /// A response from the companion TypeScript server, or its exit.
    TypeScript(Option<serde_json::Value>),
    /// A message that couldn't be read, and why. The reader goes on with
    /// the next.
    Bad(String),
    /// Text the server wrote to stderr.
    Stderr(String),
    /// The server's stdout ended.
    Eof,
    /// The server exited: its exit code, or the signal that killed it.
    Exit {
        code: Option<i32>,
        signal: Option<i32>,
    },
}

pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// A running server.
pub struct Transport {
    /// The server's pid, which is also its process group.
    pub pid: i32,
    out: Option<Sender<Vec<u8>>>,
}

impl Transport {
    /// Starts `argv` in `dir` with pipes for its stdin, stdout and stderr,
    /// in a process group of its own, with `TERM=dumb` and `NOEL=1`, as
    /// noel's other subprocesses (design §18).
    pub fn spawn<K: Clone + Send + 'static>(
        key: K,
        argv: &[String],
        dir: &Path,
        events: Sender<(K, Incoming)>,
        waker: Option<Waker>,
    ) -> std::io::Result<Transport> {
        Self::start(key, argv, dir, events, waker, false)
    }

    /// tsserver reads newline-delimited requests but writes framed JSON.
    pub fn spawn_typescript<K: Clone + Send + 'static>(
        key: K,
        argv: &[String],
        dir: &Path,
        events: Sender<(K, Incoming)>,
        waker: Option<Waker>,
    ) -> std::io::Result<Transport> {
        Self::start(key, argv, dir, events, waker, true)
    }

    fn start<K: Clone + Send + 'static>(
        key: K,
        argv: &[String],
        dir: &Path,
        events: Sender<(K, Incoming)>,
        waker: Option<Waker>,
        typescript: bool,
    ) -> std::io::Result<Transport> {
        let Some((prog, args)) = argv.split_first() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "empty server command",
            ));
        };
        let mut cmd = Command::new(prog);
        cmd.args(args)
            .current_dir(dir)
            .env("TERM", "dumb")
            .env("NOEL", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        let mut child = cmd.spawn()?;
        let pid = child.id() as i32;
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let wake = move |w: &Option<Waker>| {
            if let Some(w) = w {
                w();
            }
        };

        let (tx, rx) = channel::<Vec<u8>>();
        std::thread::Builder::new()
            .name("noel-lsp-write".into())
            .spawn(move || {
                while let Ok(bytes) = rx.recv() {
                    if stdin.write_all(&bytes).and_then(|_| stdin.flush()).is_err() {
                        break;
                    }
                }
            })?;

        // The readers say when they are done, so that the exit is
        // reported after everything the server wrote, as Emacs runs a
        // process's sentinel after reading its output.
        let (done_tx, done_rx) = channel::<()>();
        let (k, ev, w, done) = (key.clone(), events.clone(), waker.clone(), done_tx.clone());
        std::thread::Builder::new()
            .name("noel-lsp-read".into())
            .spawn(move || {
                let _done = Done(done);
                let mut r = BufReader::with_capacity(1 << 16, stdout);
                loop {
                    let msg = match read_message(&mut r) {
                        Ok(Some(body)) if typescript => {
                            match serde_json::from_slice::<serde_json::Value>(&body) {
                                Ok(v) if v["type"] == "response" => Incoming::TypeScript(Some(v)),
                                Ok(_) => continue,
                                Err(e) => Incoming::Bad(e.to_string()),
                            }
                        }
                        Ok(Some(body)) => {
                            let text = String::from_utf8_lossy(&body).into_owned();
                            match serde_json::from_slice(&body)
                                .map_err(|e| e.to_string())
                                .and_then(Message::from_json)
                            {
                                Ok(m) => Incoming::Message(m, text),
                                Err(e) => Incoming::Bad(format!("{e}: {text}")),
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            let _ = ev.send((k.clone(), Incoming::Bad(e.to_string())));
                            break;
                        }
                    };
                    if ev.send((k.clone(), msg)).is_err() {
                        return;
                    }
                    wake(&w);
                }
                let _ = ev.send((k, Incoming::Eof));
                wake(&w);
            })?;

        let (k, ev, w, done) = (key.clone(), events.clone(), waker.clone(), done_tx);
        std::thread::Builder::new()
            .name("noel-lsp-stderr".into())
            .spawn(move || {
                let _done = Done(done);
                let mut buf = vec![0u8; 8192];
                let mut pending = Vec::new();
                loop {
                    match stderr.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            pending.extend_from_slice(&buf[..n]);
                            // Whole lines only, so a line isn't logged in two.
                            if let Some(i) = pending.iter().rposition(|&b| b == b'\n') {
                                let rest = pending.split_off(i + 1);
                                let text = String::from_utf8_lossy(&pending).into_owned();
                                pending = rest;
                                if ev.send((k.clone(), Incoming::Stderr(text))).is_err() {
                                    return;
                                }
                                wake(&w);
                            }
                        }
                    }
                }
                if !pending.is_empty() {
                    let text = String::from_utf8_lossy(&pending).into_owned();
                    let _ = ev.send((k, Incoming::Stderr(text)));
                    wake(&w);
                }
            })?;

        std::thread::Builder::new()
            .name("noel-lsp-wait".into())
            .spawn(move || {
                let status = child.wait();
                let (code, signal) = match status {
                    Ok(s) => (s.code(), s.signal()),
                    Err(_) => (None, None),
                };
                // Both readers, unless a process the server started
                // keeps its pipes open: then not much longer.
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
                for _ in 0..2 {
                    let left = deadline.saturating_duration_since(std::time::Instant::now());
                    if done_rx.recv_timeout(left).is_err() {
                        break;
                    }
                }
                let event = if typescript {
                    Incoming::TypeScript(None)
                } else {
                    Incoming::Exit { code, signal }
                };
                let _ = events.send((key, event));
                wake(&waker);
            })?;

        Ok(Transport { pid, out: Some(tx) })
    }

    /// Sends a message, returning its JSON for the events buffer.
    pub fn send(&self, msg: &Message) -> String {
        let json = msg.to_json().to_string();
        if let Some(out) = &self.out {
            let _ = out.send(frame(json.as_bytes()));
        }
        json
    }

    /// Queue a TypeScript server request on its writer thread.
    pub fn send_typescript(&self, request: &serde_json::Value) {
        if let Some(out) = &self.out {
            let mut bytes = request.to_string().into_bytes();
            bytes.push(b'\n');
            let _ = out.send(bytes);
        }
    }

    /// Closes the server's stdin once what was sent is written.
    pub fn close(&mut self) {
        self.out = None;
    }

    /// Sends `sig` to the server's process group.
    pub fn signal(&self, sig: i32) {
        if self.pid > 0 {
            // SAFETY: kill(2) takes plain integers; a stale group is
            // harmless.
            unsafe {
                libc::kill(-self.pid, sig);
            }
        }
    }

    /// Kills the server's process group.
    pub fn kill(&self) {
        self.signal(libc::SIGKILL);
    }
}

/// Sends on its channel when dropped, however its thread ends.
struct Done(std::sync::mpsc::Sender<()>);

impl Drop for Done {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    #[test]
    fn talks_to_a_server() {
        // `cat` echoes each framed message back: it is its own reply.
        let (tx, rx) = channel();
        let dir = std::env::temp_dir();
        let mut t = Transport::spawn(1u32, &["cat".to_string()], &dir, tx, None).unwrap();
        t.send(&Message::request(1, "x", json!({"a": "é"})));
        t.send(&Message::notification("y", json!(null)));
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        match next() {
            (1, Incoming::Message(Message::Request { method, params, .. }, _)) => {
                assert_eq!(method, "x");
                assert_eq!(params, json!({"a": "é"}));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            next(),
            (1, Incoming::Message(Message::Notification { .. }, _))
        ));
        t.close();
        let mut saw_eof = false;
        let mut saw_exit = false;
        while !(saw_eof && saw_exit) {
            match next() {
                (_, Incoming::Eof) => saw_eof = true,
                (_, Incoming::Exit { code, .. }) => {
                    assert_eq!(code, Some(0));
                    saw_exit = true;
                }
                (_, other) => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn reports_a_missing_program() {
        let (tx, _rx) = channel::<(u32, Incoming)>();
        let r = Transport::spawn(
            1,
            &["noel-no-such-server".to_string()],
            Path::new("/"),
            tx,
            None,
        );
        assert_eq!(r.err().unwrap().kind(), std::io::ErrorKind::NotFound);
    }
}
