//! Language servers, as eglot talks to them (design §27).
//!
//! A server belongs to a project (the Git repository around a buffer, or
//! the buffer's directory) and a row of the server table
//! ([`programs::ROWS`]), and manages every buffer visiting a file under
//! its root in one of the row's languages. Its process and threads are
//! `noel-lsp`'s [`Transport`]; what they report comes through one
//! channel, drained on [`Event::Wake`](crate::frontend::Event::Wake) and
//! by the timers, and while a command waits for an answer.
//!
//! A managed buffer is a document. Its text keeps the changes the server
//! hasn't been told of ([`noel_text::Text::track_lsp_changes`]), which go
//! out `eglot-send-changes-idle-time` after the last one, or before any
//! request. The features eglot drives live in the submodules: xref,
//! flymake, eldoc, completion at point, refactoring and formatting,
//! semantic tokens and inlay hints.

pub mod capf;
pub mod decorations;
pub mod eldoc;
pub mod flymake;
pub mod programs;
pub mod refactor;
pub mod watch;
pub mod xref;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use noel_lsp::transport::Waker;
use noel_lsp::types::{self, capable};
use noel_lsp::{Id, Incoming, Message, ResponseError, Transport, Value, json, path_to_uri};
use noel_syntax::Lang;
use noel_text::{ColumnUnit, LspChanges};

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, Require};
use crate::settings::s;

pub type ServerId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// `initialize` has been sent, not yet answered.
    Connecting,
    Running,
    /// `shutdown` has been sent.
    ShuttingDown,
    Exited,
}

/// What to do with a request's answer.
#[derive(Clone, Debug)]
pub enum Pending {
    Initialize,
    /// A command waits for it: the answer is kept for the command.
    Waited,
    Shutdown,
    Eldoc(eldoc::Asked),
    Decorations(decorations::Asked),
    /// Nothing; the answer is only logged.
    Ignore,
}

/// Work the server reports progress on (`$/progress`).
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub title: String,
    pub message: Option<String>,
    pub percentage: Option<u32>,
    /// When an ended report goes (eglot keeps it 2 s).
    pub done_at: Option<Instant>,
}

/// Which languages a server manages and how it starts: a row of the
/// server table, or a language's `eglot-server-program`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    /// Identifies the row: servers are per project and row.
    pub key: String,
    pub langs: Vec<Lang>,
    /// The Emacs modes eglot's row names, for messages.
    pub modes: Vec<String>,
    pub programs: Vec<Vec<String>>,
}

pub struct Server {
    pub id: ServerId,
    pub contact: Contact,
    pub root: PathBuf,
    pub nickname: String,
    pub argv: Vec<String>,
    /// `serverInfo`'s name once known, else the program's.
    pub name: String,
    transport: Option<Transport>,
    pub state: State,
    pub capabilities: Value,
    pub unit: ColumnUnit,
    pub managed: Vec<BufferId>,
    pending: HashMap<i64, (Pending, String)>,
    replies: HashMap<i64, Result<Value, ResponseError>>,
    pub events: BufferId,
    pub stderr: BufferId,
    /// The last error the server answered with (`jsonrpc-last-error`).
    pub last_error: Option<String>,
    pub progress: BTreeMap<String, Progress>,
    /// When `initialize` was answered: only a server that got that far
    /// is reconnected after an unexpected exit, as eglot arms
    /// `eglot-autoreconnect` then.
    pub running_since: Option<Instant>,
    /// When to give up waiting for `initialize` (`eglot-connect-timeout`).
    pub connect_deadline: Option<Instant>,
    /// `shutdown` was asked for, so its exit isn't unexpected.
    pub shutdown_requested: bool,
    /// The command that started it waits for `initialize`'s answer.
    connect_waiter: bool,
}

impl Server {
    fn send(&self, msg: &Message) -> String {
        match &self.transport {
            Some(t) => t.send(msg),
            None => msg.to_json().to_string(),
        }
    }

    /// Whether the server has a capability (`eglot-server-capable`), and
    /// it isn't in `eglot-ignored-server-capabilities`.
    pub fn capable(&self, ignored: &[String], path: &[&str]) -> Option<&Value> {
        let first = path.first()?;
        if ignored.iter().any(|i| i.trim_start_matches(':') == *first) {
            return None;
        }
        capable(&self.capabilities, path)
    }

    /// `textDocumentSync`'s change kind: 0 none, 1 full, 2 incremental.
    fn sync_kind(&self) -> i64 {
        match self.capabilities.get("textDocumentSync") {
            Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
            Some(Value::Object(o)) => o.get("change").and_then(Value::as_i64).unwrap_or(0),
            _ => 0,
        }
    }
}

/// A buffer a server manages.
#[derive(Clone, Debug)]
pub struct Managed {
    pub server: ServerId,
    pub uri: String,
    pub language_id: String,
    /// The version the server was last told of (eglot's `docver`).
    pub docver: i64,
    /// When the changes not yet sent go out.
    pub changes_due: Option<Instant>,
    pub diagnostics: flymake::Diagnostics,
    pub eldoc: eldoc::State,
    pub decorations: decorations::State,
}

/// The servers, and what they report.
pub struct Servers {
    pub servers: BTreeMap<ServerId, Server>,
    next_id: ServerId,
    next_request: i64,
    tx: Sender<(ServerId, Incoming)>,
    rx: Receiver<(ServerId, Incoming)>,
    waker: Option<Waker>,
    /// `eglot-workspace-configuration` from the user config, a section per
    /// server.
    pub workspace_configuration: Value,
    /// The user config's `[eglot-initialization-options.PROGRAM]`: what
    /// `initialize` sends a server program, as eglot's contacts carry
    /// `:initializationOptions`.
    pub initialization_options: Value,
    /// Buffers `eglot-ensure` starts a server for once the command that
    /// visited them ends.
    pub ensure: Vec<BufferId>,
    /// Diagnostics for files no buffer visits, by path, for the project
    /// listing.
    pub unvisited: HashMap<PathBuf, (ServerId, Vec<types::Diagnostic>)>,
    /// The listing buffers of diagnostics, kept up to date.
    pub listings: Vec<BufferId>,
    /// An ended server's events buffer, reused when it reconnects.
    reconnecting: Option<(BufferId, BufferId)>,
    /// eldoc's timer and what it shows (design §27.6).
    pub eldoc: eldoc::Eldoc,
    /// The completion at point in progress (design §27.7).
    pub capf: Option<capf::Session>,
    /// Where xref jumped from (design §27.4).
    pub xref_history: xref::History,
    /// Watched files, for servers that register them.
    pub watches: watch::Watches,
}

/// What a buffer of eglot's facilities lists.
#[derive(Clone, Debug)]
pub enum Listing {
    /// `*xref*`'s locations.
    Xref(xref::Results),
    /// A flymake listing's diagnostics.
    Diagnostics(flymake::Listed),
}

impl Servers {
    pub fn new(waker: Option<Waker>) -> Servers {
        let (tx, rx) = channel();
        Servers {
            servers: BTreeMap::new(),
            next_id: 1,
            next_request: 1,
            tx,
            rx,
            waker,
            workspace_configuration: json!({}),
            initialization_options: json!({}),
            ensure: Vec::new(),
            unvisited: HashMap::new(),
            listings: Vec::new(),
            reconnecting: None,
            eldoc: eldoc::Eldoc::default(),
            capf: None,
            xref_history: xref::History::default(),
            watches: watch::Watches::default(),
        }
    }

    /// The earliest time changes are due to go out.
    pub fn next_deadline(&self, ed: &Editor) -> Option<Instant> {
        let mut d: Option<Instant> = None;
        for s in self.servers.values() {
            for &b in &s.managed {
                if let Some(t) = ed.buffers.get(b).and_then(|b| b.lsp.as_ref()?.changes_due) {
                    d = Some(d.map_or(t, |x| x.min(t)));
                }
            }
            for p in s.progress.values() {
                if let Some(t) = p.done_at {
                    d = Some(d.map_or(t, |x| x.min(t)));
                }
            }
            if let (State::Connecting, Some(t)) = (s.state, s.connect_deadline) {
                d = Some(d.map_or(t, |x| x.min(t)));
            }
        }
        if let Some(t) = self.eldoc.due {
            d = Some(d.map_or(t, |x| x.min(t)));
        }
        d
    }
}

impl Drop for Servers {
    fn drop(&mut self) {
        for s in self.servers.values() {
            if let Some(t) = &s.transport {
                t.kill();
            }
        }
    }
}

pub fn commands() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "eglot",
            eglot,
            CmdFlags::NONE,
            "",
            "Start an LSP server for the current buffer's language and project.\nThe server manages every buffer visiting a file of the project in one of\nits languages. With a prefix argument, ask for the program to run."
        ),
        cmd!(
            "eglot-shutdown",
            eglot_shutdown,
            CmdFlags::NONE,
            "SERVER",
            "Politely ask the current buffer's LSP server to quit.\nIts buffers stop being managed."
        ),
        cmd!(
            "eglot-shutdown-all",
            eglot_shutdown_all,
            CmdFlags::NONE,
            "",
            "Politely ask every LSP server to quit."
        ),
        cmd!(
            "eglot-reconnect",
            eglot_reconnect,
            CmdFlags::NONE,
            "SERVER",
            "Restart the current buffer's LSP server."
        ),
        cmd!(
            "eglot-events-buffer",
            eglot_events_buffer,
            CmdFlags::NONE,
            "SERVER",
            "Display the current LSP server's events buffer, with every message\nto and from it."
        ),
        cmd!(
            "eglot-stderr-buffer",
            eglot_stderr_buffer,
            CmdFlags::NONE,
            "SERVER",
            "Display what the current LSP server has written to its stderr."
        ),
        cmd!(
            "eglot-clear-status",
            eglot_clear_status,
            CmdFlags::NONE,
            "SERVER",
            "Clear the last error from the current LSP server, which the mode\nline shows."
        ),
        cmd!(
            "eglot-forget-pending-continuations",
            eglot_forget_pending,
            CmdFlags::NONE,
            "SERVER",
            "Forget the current LSP server's unanswered requests."
        ),
    ]
}

// ----------------------------------------------------------------
// Messages.

/// `eglot--message`: `[eglot] TEXT`.
pub fn message(ed: &mut Editor, text: impl AsRef<str>) {
    ed.message(format!("[eglot] {}", text.as_ref()));
}

/// `eglot--warn`: `[eglot] (warning) TEXT`, also logged in `*Warnings*`.
pub fn warn(ed: &mut Editor, text: impl AsRef<str>) {
    let text = text.as_ref();
    ed.message(format!("[eglot] (warning) {text}"));
    // `warning-minimum-level` is `:error` for these: logged, not shown.
    crate::config::log_warnings(ed, "eglot", &[text.to_string()]);
}

fn user(text: impl AsRef<str>) -> CmdError {
    CmdError::user(format!("[eglot] {}", text.as_ref()))
}

// ----------------------------------------------------------------
// Which server.

/// The project root for a buffer: its Git repository's, or its
/// directory (eglot's transient project).
pub fn project_root(ed: &Editor, b: BufferId) -> PathBuf {
    let dir = ed.buf(b).default_directory.clone();
    crate::commands::project::git_root(&dir).unwrap_or(dir)
}

/// The project's nickname: its root's last component (`project-name`).
fn nickname(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}

/// The contact for buffers in `lang`: its `eglot-server-program`, or its
/// row of the table.
pub fn contact_for(ed: &Editor, b: BufferId, lang: Lang) -> Option<Contact> {
    let over = ed.get_in::<s::EglotServerProgram>(b);
    let mode = Mode::Lang(lang).command().to_string();
    if !over.is_empty() {
        return Some(Contact {
            key: program_key(lang),
            langs: vec![lang],
            modes: vec![mode],
            programs: vec![over],
        });
    }
    let r = programs::row_for(lang)?;
    let row = &programs::ROWS[r];
    Some(Contact {
        key: format!("row:{r}"),
        langs: row.langs.iter().map(|(l, _)| *l).collect(),
        modes: row.modes.iter().map(|m| m.to_string()).collect(),
        programs: row
            .programs
            .iter()
            .map(|p| p.iter().map(|s| s.to_string()).collect())
            .collect(),
    })
}

/// The server that manages, or would manage, buffer `b`, which must
/// visit a file to be managed.
pub fn server_for(ed: &Editor, b: BufferId) -> Option<ServerId> {
    if let Some(m) = &ed.buf(b).lsp {
        return Some(m.server);
    }
    ed.buf(b).file.as_ref()?;
    project_server(ed, b)
}

/// As `eglot-current-server` finds it: the server for buffer `b`'s
/// language and project, whether `b` visits a file or not.
fn project_server(ed: &Editor, b: BufferId) -> Option<ServerId> {
    if let Some(m) = &ed.buf(b).lsp {
        return Some(m.server);
    }
    let lang = ed.buf(b).mode.lang()?;
    let key = contact_key(ed, b, lang);
    let root = project_root(ed, b);
    ed.lsp
        .servers
        .values()
        .find(|s| s.contact.key == key && s.root == root && s.state != State::Exited)
        .map(|s| s.id)
}

/// The key of the server for `lang` in buffer `b`: its row's, its
/// configured program's, or, for a language with neither, the one
/// `M-x eglot` starts with the program it is given.
fn contact_key(ed: &Editor, b: BufferId, lang: Lang) -> String {
    contact_for(ed, b, lang).map_or_else(|| program_key(lang), |c| c.key)
}

fn program_key(lang: Lang) -> String {
    format!("program:{}", lang.info().name)
}

/// The current buffer's server, or eglot's error.
pub fn current_server(ed: &Editor) -> Result<ServerId, CmdError> {
    ed.buf(ed.current)
        .lsp
        .as_ref()
        .map(|m| m.server)
        .filter(|id| ed.lsp.servers.contains_key(id))
        .ok_or_else(|| CmdError::user("[eglot] No current JSON-RPC connection"))
}

/// The server managing buffer `b`, if one does and is running.
pub fn managing(ed: &Editor, b: BufferId) -> Option<ServerId> {
    let m = ed.buffers.get(b)?.lsp.as_ref()?;
    let s = ed.lsp.servers.get(&m.server)?;
    (s.state == State::Running).then_some(s.id)
}

/// Whether `thing` is in `eglot-stay-out-of`.
pub fn stays_out_of(ed: &Editor, thing: &str) -> bool {
    ed.get::<s::EglotStayOutOf>().iter().any(|t| t == thing)
}

/// The server's capability at `path`, minding ignored capabilities.
pub fn server_capable(ed: &Editor, sid: ServerId, path: &[&str]) -> Option<Value> {
    let ignored = ed.get::<s::EglotIgnoredServerCapabilities>();
    ed.lsp.servers.get(&sid)?.capable(&ignored, path).cloned()
}

// ----------------------------------------------------------------
// Logs.

/// The connection's name, as eglot gives it jsonrpc: `EGLOT (noel/(go-mode
/// ...))`, its project's nickname and the row's modes.
pub fn jsonrpc_name(s: &Server) -> String {
    format!("EGLOT ({}/({}))", s.nickname, s.contact.modes.join(" "))
}

fn events_name(nick: &str, name: &str) -> String {
    format!("*EGLOT ({nick}/{name}) events*")
}

/// Appends `text` to buffer `b`, which is read-only, keeping it under
/// `limit` characters (0: no limit) by dropping whole lines from its start.
fn append_log(ed: &mut Editor, b: BufferId, text: &str, limit: usize) {
    let Some(buf) = ed.buffers.get_mut(b) else {
        return;
    };
    let t = &mut buf.text;
    t.set_read_only(false);
    let len = t.len();
    let _ = t.insert_before_markers(len, text);
    if limit > 0 && t.len() > limit {
        let cut = t.len() - limit;
        let cut = t.line_start(t.line_of(cut) + 1).min(t.len());
        let _ = t.delete(0..cut);
    }
    t.set_read_only(true);
}

fn timestamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let (h, m, s) = crate::display::modeline::local_hms(now.as_secs() as i64);
    format!("{h:02}:{m:02}:{s:02}.{:03}", now.subsec_millis())
}

/// Logs a message to the server's events buffer as jsonrpc does:
/// `[jsonrpc] e[12:00:01.234] --> method[id] JSON`.
fn log(ed: &mut Editor, sid: ServerId, outgoing: bool, msg: &Message, json: &str) {
    let Some(s) = ed.lsp.servers.get(&sid) else {
        return;
    };
    let events = s.events;
    let (method, id) = match msg {
        Message::Request { id, method, .. } => (method.as_str(), Some(id.to_string())),
        Message::Notification { method, .. } => (method.as_str(), None),
        Message::Response { id, .. } => {
            let m = s
                .pending
                .get(&match id {
                    Id::Num(n) => *n,
                    _ => -1,
                })
                .map(|(_, m)| m.as_str())
                .unwrap_or("");
            (m, Some(id.to_string()))
        }
    };
    let arrow = if outgoing { "-->" } else { "<--" };
    let line = format!(
        "[jsonrpc] e[{}] {arrow} {method}{} {json}\n",
        timestamp(),
        id.map(|i| format!("[{i}]")).unwrap_or_default()
    );
    let limit = ed.get::<s::EglotEventsBufferSize>().max(0) as usize;
    if ed.get::<s::EglotEventsBufferSize>() != 0 {
        append_log(ed, events, &line, limit);
    }
}

fn log_internal(ed: &mut Editor, sid: ServerId, text: &str) {
    let Some(s) = ed.lsp.servers.get(&sid) else {
        return;
    };
    let events = s.events;
    let line = format!("[jsonrpc] i[{}] {text}\n", timestamp());
    let limit = ed.get::<s::EglotEventsBufferSize>().max(0) as usize;
    append_log(ed, events, &line, limit);
}

// ----------------------------------------------------------------
// Sending.

/// Sends a notification.
pub fn notify(ed: &mut Editor, sid: ServerId, method: &str, params: Value) {
    let msg = Message::notification(method, params);
    let Some(s) = ed.lsp.servers.get(&sid) else {
        return;
    };
    if s.state == State::Exited {
        return;
    }
    let json = s.send(&msg);
    log(ed, sid, true, &msg, &json);
}

/// Sends a request whose answer `pending` says what to do with,
/// returning its id.
pub fn send_request(
    ed: &mut Editor,
    sid: ServerId,
    method: &str,
    params: Value,
    pending: Pending,
) -> Option<i64> {
    let id = ed.lsp.next_request;
    let s = ed.lsp.servers.get_mut(&sid)?;
    if s.state == State::Exited {
        return None;
    }
    ed.lsp.next_request += 1;
    let msg = Message::request(id, method, params);
    s.pending.insert(id, (pending, method.to_string()));
    let json = s.send(&msg);
    log(ed, sid, true, &msg, &json);
    ed.needs_redisplay = true;
    Some(id)
}

/// The error a failed request signals, as jsonrpc words it.
fn request_error(id: i64, e: &ResponseError) -> CmdError {
    let data = match &e.data {
        Some(d) => format!("(jsonrpc-error-data . {d})"),
        None => "(jsonrpc-error-data)".to_string(),
    };
    CmdError::user(format!(
        "jsonrpc-error: \"request id={id} failed:\", (jsonrpc-error-code . {}), (jsonrpc-error-message . {}), {data}",
        e.code,
        lisp_string(&e.message)
    ))
}

/// A string as `prin1` writes it: in double quotes, with `"` and `\`
/// escaped.
fn lisp_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// `jsonrpc-error` with a message, as the command loop shows the error
/// when nothing catches it: the message, then the error object's code
/// and message.
pub fn jsonrpc_error(msg: &str) -> CmdError {
    let m = lisp_string(msg);
    CmdError::user(format!(
        "jsonrpc-error: {m}, (jsonrpc-error-code . -32603), (jsonrpc-error-message . {m})"
    ))
}

/// Sends a request and waits for its answer, as `eglot--request` does:
/// changes not yet sent go first; `C-g` gives up on it, telling the
/// server (`eglot-advertise-cancellation`); and it times out after
/// `jsonrpc-default-request-timeout`.
pub fn request(
    ed: &mut Editor,
    sid: ServerId,
    method: &str,
    params: Value,
) -> Result<Value, CmdError> {
    let timeout = Duration::from_millis(ed.get::<s::JsonrpcDefaultRequestTimeout>().max(0) as u64);
    match request_within(ed, sid, method, params, timeout)? {
        Ok(v) => Ok(v),
        Err((id, e)) if e.code == 0 => {
            let _ = id;
            Err(user(e.message))
        }
        Err((id, e)) => Err(request_error(id, &e)),
    }
}

/// [`request`], waiting up to `timeout`; the server's error is returned
/// rather than made a command error.
#[allow(clippy::type_complexity)]
pub fn request_within(
    ed: &mut Editor,
    sid: ServerId,
    method: &str,
    params: Value,
    timeout: Duration,
) -> Result<Result<Value, (i64, ResponseError)>, CmdError> {
    flush_server_changes(ed, sid);
    let Some(id) = send_request(ed, sid, method, params, Pending::Waited) else {
        return Err(CmdError::user("[eglot] No current JSON-RPC connection"));
    };
    let start = Instant::now();
    loop {
        if let Some(r) = ed
            .lsp
            .servers
            .get_mut(&sid)
            .and_then(|s| s.replies.remove(&id))
        {
            return Ok(r.map_err(|e| (id, e)));
        }
        let alive = ed
            .lsp
            .servers
            .get(&sid)
            .is_some_and(|s| s.state != State::Exited);
        if !alive {
            return Err(CmdError::user(format!(
                "jsonrpc-error: \"request id={id} failed:\", (jsonrpc-error-message . \"Server died\")"
            )));
        }
        if ed.check_quit().is_err() {
            forget_request(ed, sid, id);
            return Err(CmdError::Quit);
        }
        if timeout > Duration::ZERO && start.elapsed() >= timeout {
            forget_request(ed, sid, id);
            return Err(CmdError::user(format!(
                "jsonrpc-error: \"request id={id} failed:\", (jsonrpc-error-message . \"Timed out\")"
            )));
        }
        match ed.lsp.rx.recv_timeout(Duration::from_millis(10)) {
            Ok((s, ev)) => handle_incoming(ed, s, ev),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {}
        }
    }
}

/// Forgets request `id`, telling the server it was canceled.
fn forget_request(ed: &mut Editor, sid: ServerId, id: i64) {
    if let Some(s) = ed.lsp.servers.get_mut(&sid) {
        s.pending.remove(&id);
    }
    if ed.get::<s::EglotAdvertiseCancellation>() {
        notify(ed, sid, "$/cancelRequest", json!({"id": id}));
    }
}

/// Handles what the servers have reported so far.
pub fn poll(ed: &mut Editor) {
    while let Ok((sid, ev)) = ed.lsp.rx.try_recv() {
        handle_incoming(ed, sid, ev);
    }
    watch::poll(ed);
    // A server's own edits (`workspace/applyEdit`) are changes too.
    arm_changes(ed);
}

/// Changes made outside a command, by a timer or a server's edit: they
/// go out after `eglot-send-changes-idle-time`, as eglot's
/// `after-change-functions` arrange for every change.
pub fn arm_changes(ed: &mut Editor) {
    schedule_changes(ed, false);
}

/// Schedules the changes of managed buffers that have some to send,
/// restarting the idle time after a command, or else only where none
/// is scheduled; diagnostics move with the text either way.
fn schedule_changes(ed: &mut Editor, restart: bool) {
    let idle = Duration::from_millis(ed.get::<s::EglotSendChangesIdleTime>().max(0) as u64);
    let now = Instant::now();
    let bufs: Vec<BufferId> = ed
        .lsp
        .servers
        .values()
        .flat_map(|s| s.managed.iter().copied())
        .collect();
    for b in bufs {
        let Some(buf) = ed.buffers.get_mut(b) else {
            continue;
        };
        if !buf.text.lsp_changes_pending() {
            continue;
        }
        flymake::changed(buf);
        if let Some(m) = &mut buf.lsp
            && (restart || m.changes_due.is_none())
        {
            m.changes_due = Some(now + idle);
        }
    }
}

/// Waits up to `timeout` until every server has answered everything
/// before a `noel/barrier`, for tests: whatever they sent before is
/// handled by then.
pub fn sync_all(ed: &mut Editor, timeout: Duration) {
    let ids: Vec<ServerId> = ed.lsp.servers.keys().copied().collect();
    for sid in ids {
        if ed
            .lsp
            .servers
            .get(&sid)
            .is_some_and(|s| s.state == State::Connecting)
        {
            let end = Instant::now() + timeout;
            while ed
                .lsp
                .servers
                .get(&sid)
                .is_some_and(|s| s.state == State::Connecting)
                && Instant::now() < end
            {
                if let Ok((s, ev)) = ed.lsp.rx.recv_timeout(Duration::from_millis(10)) {
                    handle_incoming(ed, s, ev);
                }
            }
        }
        if ed
            .lsp
            .servers
            .get(&sid)
            .is_some_and(|s| s.state == State::Running)
        {
            let _ = request_within(ed, sid, "noel/barrier", Value::Null, timeout);
        }
    }
    poll(ed);
}

// ----------------------------------------------------------------
// Starting.

/// `M-x eglot`.
pub fn eglot(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let b = ed.current;
    let Some(lang) = ed.buf(b).mode.lang() else {
        return Err(user(format!(
            "Can’t guess mode to manage for ‘{}’",
            ed.buf(b).name
        )));
    };
    if let Some(sid) = project_server(ed, b) {
        if !ed.y_or_n_p("[eglot] Shut down current connection before attempting new one?")? {
            return Err(CmdError::user("[eglot] Connection attempt aborted by user"));
        }
        shutdown(ed, sid, false);
    }
    let contact = contact_for(ed, b, lang);
    let argv = guess_program(ed, contact.as_ref(), lang, true, !arg.is_none())?;
    let contact = contact.unwrap_or_else(|| Contact {
        key: program_key(lang),
        langs: vec![lang],
        modes: vec![Mode::Lang(lang).command().to_string()],
        programs: vec![argv.clone()],
    });
    let root = project_root(ed, b);
    connect(ed, contact, root, argv)
}

/// `eglot--guess-contact`'s choice of program: the first alternative on
/// `PATH`; interactively, a choice among several, or a prompt when none
/// is found or with a prefix argument.
fn guess_program(
    ed: &mut Editor,
    contact: Option<&Contact>,
    lang: Lang,
    interactive: bool,
    ask: bool,
) -> Result<Vec<String>, CmdError> {
    let base = "Enter program to execute (or <host>:<port>): ";
    let programs = contact.map(|c| c.programs.clone()).unwrap_or_default();
    let available: Vec<&Vec<String>> = programs
        .iter()
        .filter(|p| programs::executable_find(&p[0]).is_some())
        .collect();
    if interactive && !ask && available.len() > 1 {
        let names: Vec<String> = available.iter().map(|p| p[0].clone()).collect();
        let pick = ed.completing_read(
            "[eglot] More than one server executable available: ",
            names.clone(),
            Require::Yes,
            "",
            HistKind::Minibuffer,
            vec![names[0].clone()],
        )?;
        return Ok(available
            .iter()
            .find(|p| p[0] == pick)
            .map(|p| (*p).clone())
            .unwrap_or_else(|| available[0].clone()));
    }
    if !ask && let Some(p) = available.first() {
        return Ok((*p).clone());
    }
    if !interactive {
        return Err(if programs.len() > 1 {
            let names: Vec<&str> = programs.iter().map(|p| p[0].as_str()).collect();
            CmdError::user(format!(
                "None of '{}' are valid executables",
                names.join(", ")
            ))
        } else if let Some(p) = programs.first() {
            CmdError::user(format!(
                "Searching for program: No such file or directory, {}",
                p[0]
            ))
        } else {
            user(format!(
                "Couldn’t guess LSP server for ‘{}’",
                Mode::Lang(lang).command()
            ))
        });
    }
    // One program, not found, or a prefix argument: ask.
    let (prompt, initial) = if ask {
        (
            base.to_string(),
            programs.first().map(|p| shell_join(p)).unwrap_or_default(),
        )
    } else if programs.is_empty() {
        (
            format!(
                "[eglot] Couldn’t guess LSP server for ‘{}’\n{base}",
                Mode::Lang(lang).command()
            ),
            String::new(),
        )
    } else if programs.len() == 1 {
        let p = &programs[0];
        (
            format!(
                "[eglot] I guess you want to run ‘{}’, but I can’t find ‘{}’ in PATH!\n{base}",
                shell_join(p),
                p[0]
            ),
            shell_join(p),
        )
    } else {
        // Alternatives, none installed: eglot-alternatives leaves it to
        // the prompt, which has no guess.
        (
            format!(
                "[eglot] Couldn’t guess LSP server for ‘{}’\n{base}",
                Mode::Lang(lang).command()
            ),
            String::new(),
        )
    };
    let opts = crate::minibuffer::ReadOpts {
        initial,
        history: Some(HistKind::Shell),
        ..Default::default()
    };
    let input = ed.read_from_minibuffer(&prompt, opts)?;
    let argv = shell_split(&input);
    if argv.is_empty() {
        return Err(CmdError::user("[eglot] No program to run"));
    }
    if argv.len() == 1 && argv[0].contains(':') && !argv[0].contains('/') {
        return Err(user(
            "noel can only start programs, not connect to <host>:<port>",
        ));
    }
    Ok(argv)
}

/// `combine-and-quote-strings`.
fn shell_join(argv: &[String]) -> String {
    argv.iter()
        .map(|a| {
            if a.is_empty() || a.contains(|c: char| c.is_whitespace() || "\"'\\$`".contains(c)) {
                format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\""))
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `split-string-and-unquote`.
fn shell_split(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                in_word = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => cur.extend(chars.next()),
                        c => cur.push(c),
                    }
                }
            }
            c if c.is_whitespace() => {
                if in_word {
                    out.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            c => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        out.push(cur);
    }
    out
}

/// `eglot-ensure` for the buffers visited during the command that just
/// ended.
pub fn run_ensure(ed: &mut Editor) {
    let bufs = std::mem::take(&mut ed.lsp.ensure);
    for b in bufs {
        if !ed.buffers.contains_key(b) || ed.buf(b).lsp.is_some() {
            continue;
        }
        if server_for(ed, b).is_some() {
            // Started for another buffer meanwhile.
            manage_matching(ed);
            continue;
        }
        let Some(lang) = ed.buf(b).mode.lang() else {
            continue;
        };
        let contact = contact_for(ed, b, lang);
        let result = guess_program(ed, contact.as_ref(), lang, false, false).and_then(|argv| {
            let contact = contact
                .clone()
                .ok_or_else(|| CmdError::user("no contact"))?;
            let root = project_root(ed, b);
            connect(ed, contact, root, argv)
        });
        if let Err(CmdError::User(e)) = result {
            warn(ed, e.trim_start_matches("[eglot] "));
        }
    }
}

/// Starts a server and sends `initialize`, waiting up to
/// `eglot-sync-connect` for its answer (`eglot--connect`).
fn connect(ed: &mut Editor, contact: Contact, root: PathBuf, argv: Vec<String>) -> CmdResult {
    // A reconnection's buffers, those of them still alive.
    let reuse = ed.lsp.reconnecting.take();
    let alive = |ed: &Editor, b: Option<BufferId>| b.filter(|&b| ed.buffers.contains_key(b));
    let reuse_events = alive(ed, reuse.map(|r| r.0));
    let reuse_stderr = alive(ed, reuse.map(|r| r.1));
    if !root.is_dir() {
        return Err(user(format!("Project '{}' is gone!", nickname(&root))));
    }
    let nick = nickname(&root);
    let prog = Path::new(&argv[0])
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| argv[0].clone());
    let log_buffer = |ed: &mut Editor, reused: Option<BufferId>, name: String| {
        reused.unwrap_or_else(|| {
            let b = ed.create_buffer(&name, BufferKind::Special, Mode::Fundamental);
            ed.buf_mut(b).text.set_undo_enabled(false);
            ed.buf_mut(b).text.set_read_only(true);
            ed.buf_mut(b).default_directory = root.clone();
            b
        })
    };
    let events = log_buffer(ed, reuse_events, events_name(&nick, &prog));
    let stderr = log_buffer(ed, reuse_stderr, format!(" *EGLOT ({nick}/{prog}) stderr*"));
    let timeout_ms = ed.get::<s::EglotConnectTimeout>();
    let sid = ed.lsp.next_id;
    ed.lsp.next_id += 1;
    let transport = Transport::spawn(sid, &argv, &root, ed.lsp.tx.clone(), ed.lsp.waker.clone())
        .map_err(|e| {
            CmdError::user(format!(
                "Searching for program: {}, {}",
                match e.kind() {
                    std::io::ErrorKind::NotFound => "No such file or directory".to_string(),
                    std::io::ErrorKind::PermissionDenied => "Permission denied".to_string(),
                    _ => e.to_string(),
                },
                argv[0]
            ))
        });
    let transport = match transport {
        Ok(t) => t,
        Err(e) => {
            crate::commands::buffers::kill_buffer_internal(ed, events);
            crate::commands::buffers::kill_buffer_internal(ed, stderr);
            return Err(e);
        }
    };
    let server = Server {
        id: sid,
        contact,
        root: root.clone(),
        nickname: nick,
        argv: argv.clone(),
        name: prog,
        transport: Some(transport),
        state: State::Connecting,
        capabilities: json!({}),
        unit: ColumnUnit::Utf16,
        managed: Vec::new(),
        pending: HashMap::new(),
        replies: HashMap::new(),
        events,
        stderr,
        last_error: None,
        progress: BTreeMap::new(),
        running_since: None,
        connect_deadline: (timeout_ms >= 0)
            .then(|| Instant::now() + Duration::from_millis(timeout_ms as u64)),
        shutdown_requested: false,
        connect_waiter: true,
    };
    ed.lsp.servers.insert(sid, server);
    log_internal(
        ed,
        sid,
        &format!("Running language server: {}", argv.join(" ")),
    );
    let init_options = initialization_options(ed, sid);
    let root_uri = path_to_uri(&root);
    let mut params = json!({
        "processId": std::process::id(),
        "clientInfo": {"name": "noel", "version": env!("CARGO_PKG_VERSION")},
        "rootPath": root.display().to_string(),
        "rootUri": root_uri,
        "initializationOptions": init_options,
        "capabilities": client_capabilities(),
        "workspaceFolders": [{"uri": root_uri, "name": ed.lsp.servers[&sid].nickname}],
    });
    if init_options_is_null(&params) {
        params
            .as_object_mut()
            .unwrap()
            .remove("initializationOptions");
    }
    send_request(ed, sid, "initialize", params, Pending::Initialize);
    // eglot-sync-connect: wait a while, then go on in the background.
    let wait = Duration::from_millis(ed.get::<s::EglotSyncConnect>().max(0) as u64);
    let start = Instant::now();
    while let Some(State::Connecting) = ed.lsp.servers.get(&sid).map(|s| s.state) {
        if connect_timed_out(ed, sid) {
            return Err(user(timed_out_message(timeout_ms)));
        }
        if start.elapsed() >= wait {
            let name = jsonrpc_name(&ed.lsp.servers[&sid]);
            if let Some(s) = ed.lsp.servers.get_mut(&sid) {
                s.connect_waiter = false;
            }
            message(ed, format!("Waiting in background for server ‘{name}’"));
            return Ok(());
        }
        if ed.check_quit().is_err() {
            shutdown(ed, sid, false);
            return Err(CmdError::Quit);
        }
        if let Ok((s, ev)) = ed.lsp.rx.recv_timeout(Duration::from_millis(10)) {
            handle_incoming(ed, s, ev);
        }
    }
    if let Some(s) = ed.lsp.servers.get_mut(&sid) {
        s.connect_waiter = false;
    }
    match ed.lsp.servers.get(&sid).map(|s| s.state) {
        Some(State::Running) => Ok(()),
        _ => Err(user("Connection failed")),
    }
}

/// Gives up on server `sid` if `eglot-connect-timeout` has passed
/// without an answer to `initialize`, shutting it down as eglot's
/// timeout does. Whether it did.
fn connect_timed_out(ed: &mut Editor, sid: ServerId) -> bool {
    let due = ed.lsp.servers.get(&sid).is_some_and(|s| {
        s.state == State::Connecting && s.connect_deadline.is_some_and(|t| Instant::now() >= t)
    });
    if due {
        shutdown(ed, sid, false);
    }
    due
}

/// `Timed out after N seconds`, N as Emacs prints the setting.
fn timed_out_message(ms: i64) -> String {
    let secs = if ms % 1000 == 0 {
        (ms / 1000).to_string()
    } else {
        format!("{}", ms as f64 / 1000.0)
    };
    format!("Timed out after {secs} seconds")
}

fn init_options_is_null(params: &Value) -> bool {
    params["initializationOptions"].is_null()
}

/// The `initializationOptions` the config gives the server's program,
/// by its file name.
fn initialization_options(ed: &Editor, sid: ServerId) -> Value {
    let s = &ed.lsp.servers[&sid];
    let prog = Path::new(&s.argv[0])
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    ed.lsp
        .initialization_options
        .get(&prog)
        .cloned()
        .unwrap_or(Value::Null)
}

/// What noel can do, as `emacs -Q`'s eglot says it in
/// `eglot-client-capabilities`, less what noel doesn't do (design §27.2,
/// §27.11). `tests/lsp/known-divergences.txt` lists the differences.
pub fn client_capabilities() -> Value {
    json!({
        "workspace": {
            "applyEdit": true,
            "executeCommand": {"dynamicRegistration": false},
            "workspaceEdit": {
                "documentChanges": true,
                "resourceOperations": ["create", "delete", "rename"],
                "failureHandling": "abort",
            },
            "didChangeWatchedFiles": {"dynamicRegistration": watch::SUPPORTED, "relativePatternSupport": true},
            "symbol": {"dynamicRegistration": false},
            "configuration": true,
            "workspaceFolders": true,
            "semanticTokens": {"refreshSupport": true},
            "inlayHint": {"refreshSupport": true},
        },
        "textDocument": {
            "synchronization": {"dynamicRegistration": false, "willSave": true, "willSaveWaitUntil": true, "didSave": true},
            "completion": {
                "dynamicRegistration": false,
                "completionItem": {
                    "snippetSupport": false,
                    "deprecatedSupport": true,
                    // With no Markdown renderer (`eglot--accepted-formats`).
                    "documentationFormat": ["plaintext"],
                    "resolveSupport": {"properties": ["documentation", "details", "additionalTextEdits"]},
                    "tagSupport": {"valueSet": [1]},
                    "insertReplaceSupport": true,
                },
                "contextSupport": true,
            },
            "hover": {"dynamicRegistration": false, "contentFormat": ["plaintext"]},
            "signatureHelp": {
                "dynamicRegistration": false,
                "signatureInformation": {
                    "parameterInformation": {"labelOffsetSupport": true},
                    "documentationFormat": ["plaintext"],
                    "activeParameterSupport": true,
                },
            },
            "references": {"dynamicRegistration": false},
            "definition": {"dynamicRegistration": false, "linkSupport": true},
            "declaration": {"dynamicRegistration": false, "linkSupport": true},
            "implementation": {"dynamicRegistration": false, "linkSupport": true},
            "typeDefinition": {"dynamicRegistration": false, "linkSupport": true},
            "documentSymbol": {
                "dynamicRegistration": false,
                "hierarchicalDocumentSymbolSupport": true,
                "symbolKind": {"valueSet": (1..=26).collect::<Vec<u32>>()},
            },
            "documentHighlight": {"dynamicRegistration": false},
            "codeAction": {
                "dynamicRegistration": false,
                "resolveSupport": {"properties": ["edit", "command"]},
                "dataSupport": true,
                "codeActionLiteralSupport": {"codeActionKind": {"valueSet": [
                    "quickfix", "refactor", "refactor.extract", "refactor.inline",
                    "refactor.rewrite", "source", "source.organizeImports"]}},
                "isPreferredSupport": true,
            },
            "formatting": {"dynamicRegistration": false},
            "rangeFormatting": {"dynamicRegistration": false},
            "rename": {"dynamicRegistration": false, "prepareSupport": true},
            "inlayHint": {"dynamicRegistration": false},
            "semanticTokens": {
                "dynamicRegistration": false,
                "requests": {"full": {"delta": true}},
                "tokenTypes": decorations::TOKEN_TYPES.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
                "tokenModifiers": decorations::TOKEN_MODIFIERS.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
                "formats": ["relative"],
                // Painted as eglot paints them: a token ends at the end
                // of its line, and a later one's faces go over an
                // earlier one's.
                "overlappingTokenSupport": true,
                "multilineTokenSupport": true,
            },
            "publishDiagnostics": {
                "relatedInformation": false,
                "versionSupport": true,
                "codeDescriptionSupport": false,
                "tagSupport": {"valueSet": [1, 2]},
            },
        },
        "window": {
            "showDocument": {"support": true},
            "showMessage": {"messageActionItem": {"additionalPropertiesSupport": true}},
            "workDoneProgress": true,
        },
        "general": {"positionEncodings": ["utf-8", "utf-32", "utf-16"]},
        "experimental": {},
    })
}

/// `initialize`'s answer: the server runs (`eglot--connect`'s success).
fn initialized(ed: &mut Editor, sid: ServerId, result: Value) {
    let caps = result.get("capabilities").cloned().unwrap_or(json!({}));
    let name = result
        .get("serverInfo")
        .and_then(|i| i.get("name"))
        .and_then(Value::as_str)
        .map(String::from);
    let unit = match caps.get("positionEncoding").and_then(Value::as_str) {
        Some("utf-8") => ColumnUnit::Utf8,
        Some("utf-32") => ColumnUnit::Utf32,
        _ => ColumnUnit::Utf16,
    };
    let (nick, events, stderr) = {
        let s = ed.lsp.servers.get_mut(&sid).unwrap();
        s.capabilities = caps;
        s.unit = unit;
        if let Some(n) = name {
            s.name = n;
        }
        s.state = State::Running;
        s.running_since = Some(Instant::now());
        s.connect_deadline = None;
        (s.nickname.clone(), s.events, s.stderr)
    };
    let name = ed.lsp.servers[&sid].name.clone();
    // The buffers take the server's name, as eglot renames them.
    let ev_name = events_name(&nick, &name);
    if ed.buffers.contains_key(events) && ed.find_buffer(&ev_name).is_none_or(|b| b == events) {
        ed.buf_mut(events).name = ev_name;
    }
    let st_name = format!(" *EGLOT ({nick}/{name}) stderr*");
    if ed.buffers.contains_key(stderr) && ed.find_buffer(&st_name).is_none_or(|b| b == stderr) {
        ed.buf_mut(stderr).name = st_name;
    }
    notify(ed, sid, "initialized", json!({}));
    // eglot-connect-hook: eglot-signal-didChangeConfiguration.
    let settings = workspace_configuration(ed, sid);
    notify(
        ed,
        sid,
        "workspace/didChangeConfiguration",
        json!({"settings": settings}),
    );
    manage_matching(ed);
    let modes = ed.lsp.servers[&sid].contact.modes.join(" ");
    message(
        ed,
        format!("Connected! Server ‘{name}’ now managing ‘({modes})’ buffers in project ‘{nick}’."),
    );
    ed.needs_redisplay = true;
}

/// Makes every live buffer a running server should manage managed by
/// it.
pub fn manage_matching(ed: &mut Editor) {
    let bufs: Vec<BufferId> = ed.buffer_list.clone();
    for b in bufs {
        if ed.buf(b).lsp.is_some() || ed.buf(b).file.is_none() {
            continue;
        }
        if let Some(sid) = server_for(ed, b)
            && ed.lsp.servers[&sid].state == State::Running
        {
            manage(ed, sid, b);
        }
    }
}

/// A file was visited: a running server for it manages it; otherwise,
/// with `eglot-ensure`, one starts once the command ends.
pub fn visited(ed: &mut Editor, b: BufferId) {
    if ed.buf(b).lsp.is_some() {
        return;
    }
    match server_for(ed, b) {
        Some(sid) if ed.lsp.servers[&sid].state == State::Running => manage(ed, sid, b),
        Some(_) => {}
        None => {
            if ed.buf(b).mode.lang().is_some() && ed.get_in::<s::EglotEnsure>(b) {
                ed.lsp.ensure.push(b);
            }
        }
    }
}

/// `eglot--managed-mode` on, and `textDocument/didOpen`.
fn manage(ed: &mut Editor, sid: ServerId, b: BufferId) {
    let Some(lang) = ed.buf(b).mode.lang() else {
        return;
    };
    let Some(path) = ed.buf(b).file.as_ref().map(|f| f.path.clone()) else {
        return;
    };
    let uri = path_to_uri(&path);
    let language_id = programs::language_id(lang, Mode::Lang(lang).command());
    let unit = ed.lsp.servers[&sid].unit;
    let buf = ed.buf_mut(b);
    buf.text.track_lsp_changes(Some(unit));
    buf.lsp = Some(Managed {
        server: sid,
        uri: uri.clone(),
        language_id: language_id.clone(),
        docver: 0,
        changes_due: None,
        diagnostics: flymake::Diagnostics::default(),
        eldoc: eldoc::State::default(),
        decorations: decorations::State::default(),
    });
    let text = buf.text.to_string_lossless();
    ed.lsp.servers.get_mut(&sid).unwrap().managed.push(b);
    // eglot opens, changes and closes documents whatever the server's
    // `textDocumentSync` says, sending changes whole only for kind 1.
    notify(
        ed,
        sid,
        "textDocument/didOpen",
        json!({"textDocument": {"uri": uri, "languageId": language_id, "version": 0, "text": text}}),
    );
    flymake::managed(ed, b);
    decorations::refresh(ed, b);
    ed.needs_redisplay = true;
}

/// `eglot--managed-mode` off, with `textDocument/didClose` unless the
/// server is gone.
pub fn unmanage(ed: &mut Editor, b: BufferId, close: bool) {
    let Some(m) = ed.buffers.get_mut(b).and_then(|buf| buf.lsp.take()) else {
        return;
    };
    ed.buf_mut(b).text.track_lsp_changes(None);
    if let Some(s) = ed.lsp.servers.get_mut(&m.server) {
        s.managed.retain(|&x| x != b);
    }
    if close {
        notify(
            ed,
            m.server,
            "textDocument/didClose",
            json!({"textDocument": {"uri": m.uri}}),
        );
    }
    flymake::update_listings(ed);
    ed.needs_redisplay = true;
    // eglot-autoshutdown: the last buffer gone, so is the server.
    if close
        && ed.get::<s::EglotAutoshutdown>()
        && ed.lsp.servers.get(&m.server).is_some_and(|s| {
            s.managed.is_empty() && s.state == State::Running && !s.shutdown_requested
        })
    {
        shutdown(ed, m.server, false);
    }
}

/// A buffer is being killed.
pub fn killed(ed: &mut Editor, b: BufferId) {
    unmanage(ed, b, true);
    ed.lsp.ensure.retain(|&x| x != b);
    ed.lsp.listings.retain(|&x| x != b);
}

/// A buffer's file changed (`C-x C-w`) or its mode did: it stops being
/// managed, and is managed again if a server should.
pub fn file_or_mode_changed(ed: &mut Editor, b: BufferId) {
    unmanage(ed, b, true);
    visited(ed, b);
}

// ----------------------------------------------------------------
// Synchronizing.

/// Before command `cmd` runs (`pre-command-hook`).
pub fn pre_command(ed: &mut Editor, cmd: Option<&str>) {
    eldoc::pre_command(ed, cmd);
}

/// After a command: changed managed buffers' changes go out after
/// `eglot-send-changes-idle-time`; `eglot-ensure` runs; eldoc's timer
/// restarts.
pub fn post_command(ed: &mut Editor) {
    schedule_changes(ed, true);
    if !ed.lsp.ensure.is_empty() {
        run_ensure(ed);
    }
    // eglot--post-self-insert-hook: formatting as you type.
    let typed = match ed.last_command {
        Some("self-insert-command") => match &ed.last_input {
            Some(crate::editor::Input::Key(k)) => match k.code {
                crate::key::KeyCode::Char(c) => Some(c),
                _ => None,
            },
            _ => None,
        },
        Some("newline") => Some('\n'),
        _ => None,
    };
    if let Some(c) = typed
        && managing(ed, ed.current).is_some()
    {
        refactor::after_self_insert(ed, c);
    }
    eldoc::post_command(ed);
    capf::post_command(ed);
}

/// Sends the changes buffer `b` has kept (`didChange`).
pub fn flush_changes(ed: &mut Editor, b: BufferId) {
    let Some(sid) = managing(ed, b) else { return };
    let full_only = ed.lsp.servers[&sid].sync_kind() == 1;
    let buf = ed.buf_mut(b);
    let Some(changes) = buf.text.take_lsp_changes() else {
        return;
    };
    let m = buf.lsp.as_mut().unwrap();
    m.changes_due = None;
    let content: Vec<Value> = match changes {
        LspChanges::Incremental(c) if c.is_empty() => return,
        LspChanges::Incremental(_) | LspChanges::Full if full_only => {
            vec![json!({"text": buf.text.to_string_lossless()})]
        }
        LspChanges::Full => vec![json!({"text": buf.text.to_string_lossless()})],
        LspChanges::Incremental(c) => c
            .into_iter()
            .map(|c| {
                json!({
                    "range": {"start": {"line": c.start.0, "character": c.start.1},
                              "end": {"line": c.end.0, "character": c.end.1}},
                    "text": c.text,
                })
            })
            .collect(),
    };
    m.docver += 1;
    let params = json!({
        "textDocument": {"uri": m.uri, "version": m.docver},
        "contentChanges": content,
    });
    notify(ed, sid, "textDocument/didChange", params);
    decorations::after_send(ed, b);
}

/// Sends the kept changes of every buffer server `sid` manages.
pub fn flush_server_changes(ed: &mut Editor, sid: ServerId) {
    let bufs = ed
        .lsp
        .servers
        .get(&sid)
        .map(|s| s.managed.clone())
        .unwrap_or_default();
    for b in bufs {
        flush_changes(ed, b);
    }
}

/// Timers: changes due go out; progress reports that ended go.
pub fn run_timers(ed: &mut Editor) {
    poll(ed);
    let now = Instant::now();
    let due: Vec<BufferId> = ed
        .lsp
        .servers
        .values()
        .flat_map(|s| s.managed.iter().copied())
        .filter(|&b| {
            ed.buffers
                .get(b)
                .and_then(|b| b.lsp.as_ref()?.changes_due)
                .is_some_and(|t| now >= t)
        })
        .collect();
    for b in due {
        flush_changes(ed, b);
    }
    let timeout_ms = ed.get::<s::EglotConnectTimeout>();
    let connecting: Vec<ServerId> = ed.lsp.servers.keys().copied().collect();
    for sid in connecting {
        if connect_timed_out(ed, sid) {
            ed.message(format!("[eglot] {}", timed_out_message(timeout_ms)));
        }
    }
    for s in ed.lsp.servers.values_mut() {
        let before = s.progress.len();
        s.progress.retain(|_, p| p.done_at.is_none_or(|t| now < t));
        if s.progress.len() != before {
            ed.needs_redisplay = true;
        }
    }
    eldoc::run_timers(ed);
}

/// The text document identifier of a managed buffer.
pub fn text_document(ed: &Editor, b: BufferId) -> Value {
    let uri = ed
        .buf(b)
        .lsp
        .as_ref()
        .map(|m| m.uri.clone())
        .unwrap_or_default();
    json!({"uri": uri})
}

/// `pos` in buffer `b` as an LSP position, in its server's unit.
pub fn position(ed: &Editor, b: BufferId, pos: usize) -> Value {
    let unit = unit_of(ed, b);
    let (line, character) = ed.buf(b).text.lsp_position(pos, unit);
    json!({"line": line, "character": character})
}

/// `range` in buffer `b` as an LSP range.
pub fn range(ed: &Editor, b: BufferId, range: std::ops::Range<usize>) -> Value {
    json!({"start": position(ed, b, range.start), "end": position(ed, b, range.end)})
}

/// `textDocument` and `position` params for `pos`.
pub fn position_params(ed: &Editor, b: BufferId, pos: usize) -> Value {
    json!({"textDocument": text_document(ed, b), "position": position(ed, b, pos)})
}

/// The unit of buffer `b`'s server's columns.
pub fn unit_of(ed: &Editor, b: BufferId) -> ColumnUnit {
    ed.buf(b)
        .lsp
        .as_ref()
        .and_then(|m| ed.lsp.servers.get(&m.server))
        .map_or(ColumnUnit::Utf16, |s| s.unit)
}

/// The buffer position of an LSP position.
pub fn pos_of(ed: &Editor, b: BufferId, p: types::Position) -> usize {
    let unit = unit_of(ed, b);
    ed.buf(b)
        .text
        .from_lsp_position(p.line as usize, p.character as usize, unit)
}

/// The byte range of an LSP range.
pub fn range_of(ed: &Editor, b: BufferId, r: types::Range) -> std::ops::Range<usize> {
    let a = pos_of(ed, b, r.start);
    let e = pos_of(ed, b, r.end);
    a.min(e)..e.max(a)
}

/// Before writing: `willSave`, and `willSaveWaitUntil`'s edits if they
/// come within half a second; errors are ignored.
pub fn will_save(ed: &mut Editor, b: BufferId) {
    let Some(sid) = managing(ed, b) else { return };
    let params = json!({"textDocument": text_document(ed, b), "reason": 1});
    if server_capable(ed, sid, &["textDocumentSync", "willSave"]).is_some() {
        notify(ed, sid, "textDocument/willSave", params.clone());
    }
    if server_capable(ed, sid, &["textDocumentSync", "willSaveWaitUntil"]).is_some()
        && let Ok(Ok(v)) = request_within(
            ed,
            sid,
            "textDocument/willSaveWaitUntil",
            params,
            Duration::from_millis(500),
        )
    {
        let edits: Vec<types::TextEdit> = serde_json::from_value(v).unwrap_or_default();
        let _ = refactor::apply_text_edits(ed, b, &edits, None);
    }
}

/// After writing: `didSave`, with the text, as eglot sends it.
pub fn did_save(ed: &mut Editor, b: BufferId) {
    let Some(sid) = managing(ed, b) else { return };
    flush_changes(ed, b);
    if server_capable(ed, sid, &["textDocumentSync", "save"]).is_some() {
        let text = ed.buf(b).text.to_string_lossless();
        notify(
            ed,
            sid,
            "textDocument/didSave",
            json!({"textDocument": text_document(ed, b), "text": text}),
        );
    }
}

// ----------------------------------------------------------------
// What servers say.

fn handle_incoming(ed: &mut Editor, sid: ServerId, ev: Incoming) {
    if !ed.lsp.servers.contains_key(&sid) {
        return;
    }
    match ev {
        Incoming::Message(msg, json) => {
            log(ed, sid, false, &msg, &json);
            match msg {
                Message::Response { id, result } => response(ed, sid, id, result),
                Message::Notification { method, params } => notification(ed, sid, &method, params),
                Message::Request { id, method, params } => {
                    let result = server_request(ed, sid, &method, params);
                    let msg = Message::Response { id, result };
                    if let Some(s) = ed.lsp.servers.get(&sid) {
                        let json = s.send(&msg);
                        log(ed, sid, true, &msg, &json);
                    }
                }
            }
        }
        Incoming::Bad(e) => log_internal(ed, sid, &format!("Invalid message from server: {e}")),
        Incoming::Stderr(text) => {
            let s = &ed.lsp.servers[&sid];
            let (stderr, events) = (s.stderr, s.events);
            append_log(ed, stderr, &text, 0);
            let limit = ed.get::<s::EglotEventsBufferSize>().max(0) as usize;
            for line in text.lines() {
                append_log(ed, events, &format!("[stderr] {line}\n"), limit);
            }
        }
        Incoming::Eof => {}
        Incoming::Exit { code, signal } => exited(ed, sid, code, signal),
    }
}

fn response(ed: &mut Editor, sid: ServerId, id: Id, result: Result<Value, ResponseError>) {
    let Id::Num(n) = id else { return };
    let Some(s) = ed.lsp.servers.get_mut(&sid) else {
        return;
    };
    let Some((pending, _)) = s.pending.remove(&n) else {
        return;
    };
    if let Err(e) = &result
        && e.code != ResponseError::REQUEST_CANCELLED
    {
        s.last_error = Some(e.message.clone());
    }
    ed.needs_redisplay = true;
    match pending {
        Pending::Initialize => match result {
            Ok(v) => initialized(ed, sid, v),
            Err(e) => {
                message(ed, format!("Server initialization failed: {}", e.message));
                shutdown(ed, sid, false);
            }
        },
        Pending::Waited => {
            if let Some(s) = ed.lsp.servers.get_mut(&sid) {
                s.replies.insert(n, result);
            }
        }
        Pending::Shutdown => {
            notify(ed, sid, "exit", Value::Null);
            if let Some(s) = ed.lsp.servers.get_mut(&sid)
                && let Some(t) = &mut s.transport
            {
                t.close();
            }
        }
        Pending::Eldoc(asked) => {
            if let Ok(v) = result {
                eldoc::answered(ed, asked, v);
            }
        }
        Pending::Decorations(asked) => {
            if let Ok(v) = result {
                decorations::answered(ed, asked, v);
            }
        }
        Pending::Ignore => {}
    }
}

fn notification(ed: &mut Editor, sid: ServerId, method: &str, params: Value) {
    match method {
        "textDocument/publishDiagnostics" => {
            if let Ok(p) = serde_json::from_value(params) {
                flymake::published(ed, sid, p);
            }
        }
        "window/showMessage" => {
            let p: types::ShowMessageParams = serde_json::from_value(params).unwrap_or_default();
            ed.message(format!("[eglot] {}", p.message));
        }
        "$/progress" => progress(ed, sid, params),
        // window/logMessage and telemetry/event go only to the events
        // buffer; other notifications are ignored, as eglot does outside
        // its strict mode.
        _ => {}
    }
}

/// `$/progress`: work the server reports on, in the mode line
/// (`eglot-report-progress` t) or as messages (`messages`).
fn progress(ed: &mut Editor, sid: ServerId, params: Value) {
    let how = ed.get::<s::EglotReportProgress>();
    if how == "nil" {
        return;
    }
    let token = match &params["token"] {
        Value::String(s) => s.clone(),
        v => v.to_string(),
    };
    let Ok(v) = serde_json::from_value::<types::WorkDoneProgress>(params["value"].clone()) else {
        return;
    };
    let nick = ed.lsp.servers[&sid].nickname.clone();
    let s = ed.lsp.servers.get_mut(&sid).unwrap();
    let now = Instant::now();
    let text = match v.kind.as_str() {
        "begin" => {
            let msg = [Some(v.title.clone().unwrap_or_default()), v.message.clone()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            s.progress.insert(
                token.clone(),
                Progress {
                    title: v.title.clone().unwrap_or_default(),
                    message: Some(msg),
                    percentage: Some(v.percentage.unwrap_or(0)),
                    done_at: None,
                },
            );
            s.progress.get(&token).cloned()
        }
        "report" => s.progress.get_mut(&token).map(|p| {
            p.message = v.message.clone();
            p.percentage = Some(v.percentage.unwrap_or(0));
            p.clone()
        }),
        "end" => s.progress.get_mut(&token).map(|p| {
            p.message = v.message.clone();
            p.percentage = Some(v.percentage.unwrap_or(100));
            p.done_at = Some(now + Duration::from_secs(2));
            p.clone()
        }),
        _ => None,
    };
    if how == "messages"
        && let Some(p) = text
    {
        let pct = p.percentage.unwrap_or(0);
        let done = if pct >= 100 { "done" } else { "" };
        let msg = p.message.unwrap_or_default();
        ed.message(format!(
            "[eglot] {nick} {token}: {}... {pct}% {msg}{done}",
            p.title
        ));
    }
    ed.needs_redisplay = true;
}

/// Answers a request from the server.
fn server_request(
    ed: &mut Editor,
    sid: ServerId,
    method: &str,
    params: Value,
) -> Result<Value, ResponseError> {
    match method {
        "workspace/configuration" => {
            let config = workspace_configuration(ed, sid);
            let items = params["items"].as_array().cloned().unwrap_or_default();
            Ok(Value::Array(
                items
                    .iter()
                    .map(|i| {
                        let section = i["section"].as_str().unwrap_or("");
                        if section.is_empty() {
                            return config.clone();
                        }
                        let mut v = &config;
                        for k in section.split('.') {
                            v = &v[k];
                        }
                        v.clone()
                    })
                    .collect(),
            ))
        }
        "workspace/applyEdit" => {
            let edit = types::WorkspaceEdit::from_json(&params["edit"]);
            match refactor::apply_workspace_edit(ed, &edit, "eglot") {
                Ok(None) => Ok(json!({"applied": true})),
                Ok(Some(why)) => Ok(json!({"applied": false, "failureReason": why})),
                Err(e) => Ok(json!({"applied": false, "failureReason": e.to_string()})),
            }
        }
        "window/showMessageRequest" => {
            // The chosen action goes back whole, with any properties
            // besides its title (`additionalPropertiesSupport`).
            let raw = params["actions"].as_array().cloned().unwrap_or_default();
            let p: types::ShowMessageRequestParams =
                serde_json::from_value(params).unwrap_or_default();
            let mut titles: Vec<String> = p.actions.iter().map(|a| a.title.clone()).collect();
            if titles.is_empty() {
                titles.push("OK".into());
            }
            let prompt = format!("[eglot] {}", p.message);
            match ed.completing_read(
                &prompt,
                titles,
                Require::Yes,
                "",
                HistKind::Minibuffer,
                vec![],
            ) {
                Ok(t) if !p.actions.is_empty() => {
                    let i = p.actions.iter().position(|a| a.title == t);
                    Ok(i.and_then(|i| raw.get(i).cloned())
                        .unwrap_or_else(|| json!({"title": t})))
                }
                _ => Ok(Value::Null),
            }
        }
        "window/showDocument" => {
            let uri = params["uri"].as_str().unwrap_or("");
            let Some(path) = noel_lsp::uri_to_path(uri) else {
                return Ok(json!({"success": false}));
            };
            let Ok(b) = crate::files::find_file_noselect(ed, &path) else {
                return Ok(json!({"success": false}));
            };
            crate::commands::buffers::switch_to_buffer_in_selected(ed, b);
            if let Ok(r) = serde_json::from_value::<types::Range>(params["selection"].clone()) {
                let p = pos_of(ed, b, r.start);
                ed.set_point(p);
            }
            Ok(json!({"success": true}))
        }
        "workspace/workspaceFolders" => {
            let s = &ed.lsp.servers[&sid];
            Ok(json!([{"uri": path_to_uri(&s.root), "name": s.nickname}]))
        }
        "client/registerCapability" => {
            for r in params["registrations"].as_array().into_iter().flatten() {
                let m = r["method"].as_str().unwrap_or("");
                let id = r["id"].as_str().unwrap_or("");
                if m == "workspace/didChangeWatchedFiles" && watch::SUPPORTED {
                    let watchers = r["registerOptions"]["watchers"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    watch::register(ed, sid, id, &watchers);
                } else {
                    warn(
                        ed,
                        format!("Server tried to register unsupported capability ‘{m}’"),
                    );
                }
            }
            Ok(Value::Null)
        }
        "client/unregisterCapability" => {
            // `unregisterations`: the protocol's own spelling.
            for r in params["unregisterations"].as_array().into_iter().flatten() {
                let m = r["method"].as_str().unwrap_or("");
                let id = r["id"].as_str().unwrap_or("");
                if m == "workspace/didChangeWatchedFiles" && watch::SUPPORTED {
                    watch::unregister(ed, sid, id);
                } else {
                    warn(
                        ed,
                        format!("Server tried to unregister unsupported capability ‘{m}’"),
                    );
                }
            }
            Ok(Value::Null)
        }
        "workspace/semanticTokens/refresh" | "workspace/inlayHint/refresh" => {
            let bufs = ed.lsp.servers[&sid].managed.clone();
            for b in bufs {
                decorations::refresh(ed, b);
            }
            Ok(Value::Null)
        }
        // window/workDoneProgress/create, workspace/diagnostic/refresh,
        // and requests eglot doesn't know: nil, outside its strict mode.
        _ => Ok(Value::Null),
    }
}

/// The workspace configuration for a server: the user config's, with
/// the project config's over it, once trusted.
pub fn workspace_configuration(ed: &mut Editor, sid: ServerId) -> Value {
    let mut config = ed.lsp.workspace_configuration.clone();
    let root = ed.lsp.servers[&sid].root.clone();
    if let Some(p) = crate::project::workspace_configuration(ed, &root)
        && let (Some(o), Some(p)) = (config.as_object_mut(), p.as_object())
    {
        for (k, v) in p {
            o.insert(k.clone(), v.clone());
        }
    }
    config
}

/// A server's process exited: its buffers stop being managed, and it
/// reconnects if that wasn't asked for and its connection lasted
/// `eglot-autoreconnect` seconds.
fn exited(ed: &mut Editor, sid: ServerId, code: Option<i32>, signal: Option<i32>) {
    let Some(s) = ed.lsp.servers.get_mut(&sid) else {
        return;
    };
    s.state = State::Exited;
    s.transport = None;
    let managed = s.managed.clone();
    let requested = s.shutdown_requested;
    let running_since = s.running_since;
    let bufs = (s.events, s.stderr);
    // jsonrpc's sentinel: the events buffer's last line, and a message
    // with the status (`process-exit-status`, a signal's number if one
    // killed it).
    let status = code.or(signal).unwrap_or(0);
    let limit = ed.get::<s::EglotEventsBufferSize>().max(0) as usize;
    append_log(
        ed,
        bufs.0,
        "\n----------b---y---e---b---y---e----------\n",
        limit,
    );
    ed.message(format!("[jsonrpc] Server exited with status {status}"));
    for b in managed {
        unmanage(ed, b, false);
    }
    ed.lsp.unvisited.retain(|_, (s, _)| *s != sid);
    watch::server_gone(ed, sid);
    flymake::update_listings(ed);
    let server = ed.lsp.servers.remove(&sid).unwrap();
    ed.needs_redisplay = true;
    if requested {
        return;
    }
    // Never initialized, or `eglot-autoreconnect` nil: eglot inhibits
    // reconnecting, and says nothing.
    let limit = ed.get::<s::EglotAutoreconnect>();
    let Some(since) = running_since.filter(|_| limit >= 0) else {
        return;
    };
    if since.elapsed() >= Duration::from_millis(limit as u64) {
        warn(ed, "Reconnecting after unexpected server exit.");
        ed.lsp.reconnecting = Some(bufs);
        let _ = connect(ed, server.contact, server.root, server.argv);
    } else {
        warn(ed, "Not auto-reconnecting, last one didn’t last long.");
    }
}

// ----------------------------------------------------------------
// For imenu and next-error.

/// `eglot-imenu`: buffer `b`'s index from the server's document symbols,
/// if it has them and imenu isn't stayed out of (design §27.9). Nested
/// symbols are a menu of their children; flat symbol information is
/// grouped by kind, then by container.
pub fn imenu_index(
    ed: &mut Editor,
    b: BufferId,
) -> Result<Option<Vec<noel_syntax::imenu::Entry>>, CmdError> {
    use noel_syntax::imenu::Entry;
    let Some(sid) = managing(ed, b) else {
        return Ok(None);
    };
    if stays_out_of(ed, "imenu") || server_capable(ed, sid, &["documentSymbolProvider"]).is_none() {
        return Ok(None);
    }
    let v = request(
        ed,
        sid,
        "textDocument/documentSymbol",
        json!({"textDocument": text_document(ed, b)}),
    )?;
    let Value::Array(a) = &v else {
        return Ok(Some(Vec::new()));
    };
    if a.first().is_some_and(|x| x.get("location").is_some()) {
        // SymbolInformation: by kind, then by container, in the order
        // they first appear, as `seq-group-by` groups them.
        type Groups = Vec<(Option<String>, Vec<Entry>)>;
        let mut kinds: Vec<(String, Groups)> = Vec::new();
        for x in a {
            let Ok(si) = serde_json::from_value::<types::SymbolInformation>(x.clone()) else {
                continue;
            };
            let kind = types::kind_name(&types::SYMBOL_KINDS, si.kind)
                .unwrap_or("Unknown")
                .to_string();
            let r: types::Range = si
                .location
                .get("range")
                .cloned()
                .and_then(|r| serde_json::from_value(r).ok())
                .unwrap_or_default();
            let pos = pos_of(ed, b, r.start);
            let k = match kinds.iter_mut().position(|(n, _)| *n == kind) {
                Some(i) => i,
                None => {
                    kinds.push((kind, Vec::new()));
                    kinds.len() - 1
                }
            };
            let groups = &mut kinds[k].1;
            let g = match groups.iter().position(|(c, _)| *c == si.container_name) {
                Some(i) => i,
                None => {
                    groups.push((si.container_name.clone(), Vec::new()));
                    groups.len() - 1
                }
            };
            groups[g].1.push(Entry::Item(si.name, pos));
        }
        let mut out = Vec::new();
        for (kind, groups) in kinds {
            let mut items = Vec::new();
            for (container, mut elems) in groups {
                elems.sort_by_key(|e| match e {
                    Entry::Item(_, p) => *p,
                    _ => 0,
                });
                match container {
                    Some(c) => items.push(Entry::Menu(c, elems)),
                    None => items.extend(elems),
                }
            }
            out.push(Entry::Menu(kind, items));
        }
        return Ok(Some(out));
    }
    fn dfs(ed: &Editor, b: BufferId, s: &types::DocumentSymbol) -> Entry {
        if s.children.is_empty() {
            Entry::Item(s.name.clone(), pos_of(ed, b, s.range.start))
        } else {
            Entry::Menu(
                s.name.clone(),
                s.children.iter().map(|c| dfs(ed, b, c)).collect(),
            )
        }
    }
    let syms = types::document_symbols(&v);
    Ok(Some(syms.iter().map(|s| dfs(ed, b, s)).collect()))
}

/// `next-error` in an eglot buffer: `*xref*`, a flymake listing, or a
/// buffer whose `next-error-function` is `flymake-goto-next-error`.
pub fn next_error(ed: &mut Editor, b: BufferId, n: i64, reset: bool, select: bool) -> CmdResult {
    match &ed.buf(b).lsp_listing {
        Some(Listing::Xref(_)) => xref::next_error(ed, b, n, reset, select),
        Some(Listing::Diagnostics(_)) => flymake::next_error(ed, b, n, reset, select),
        None => {
            let cur = ed.current;
            if b != cur {
                if let Some(w) = ed.windows_showing(b).first().copied() {
                    ed.select_window(w);
                } else {
                    crate::commands::buffers::switch_to_buffer_in_selected(ed, b);
                }
                ed.current = b;
            }
            if reset {
                ed.set_point(0);
            }
            flymake::goto_next(ed, n, None, false)
        }
    }
}

// ----------------------------------------------------------------
// Stopping.

/// `eglot-shutdown`: `shutdown`, then `exit`, then a kill if the server
/// is still there after a while.
pub fn shutdown(ed: &mut Editor, sid: ServerId, preserve_buffers: bool) {
    let Some(s) = ed.lsp.servers.get_mut(&sid) else {
        return;
    };
    s.shutdown_requested = true;
    let name = jsonrpc_name(s);
    watch::server_gone(ed, sid);
    let s = &ed.lsp.servers[&sid];
    let bufs = (s.events, s.stderr);
    if s.state == State::Exited {
        return;
    }
    message(ed, format!("Asking {name} politely to terminate"));
    let managed = ed.lsp.servers[&sid].managed.clone();
    for b in managed {
        unmanage(ed, b, true);
    }
    let Some(state) = ed.lsp.servers.get(&sid).map(|s| s.state) else {
        return;
    };
    if state == State::Connecting {
        if let Some(t) = &ed.lsp.servers[&sid].transport {
            t.kill();
        }
    } else {
        ed.lsp.servers.get_mut(&sid).unwrap().state = State::ShuttingDown;
        let _ = request_within(
            ed,
            sid,
            "shutdown",
            Value::Null,
            Duration::from_millis(1500),
        );
        notify(ed, sid, "exit", Value::Null);
        if let Some(s) = ed.lsp.servers.get_mut(&sid)
            && let Some(t) = &mut s.transport
        {
            t.close();
        }
    }
    // Wait a little for the exit; then kill.
    let end = Instant::now() + Duration::from_millis(1500);
    while ed.lsp.servers.contains_key(&sid) && Instant::now() < end {
        if let Ok((s, ev)) = ed.lsp.rx.recv_timeout(Duration::from_millis(10)) {
            handle_incoming(ed, s, ev);
        }
    }
    if let Some(s) = ed.lsp.servers.get(&sid) {
        if let Some(t) = &s.transport {
            t.kill();
        }
        let end = Instant::now() + Duration::from_millis(500);
        while ed.lsp.servers.contains_key(&sid) && Instant::now() < end {
            if let Ok((s, ev)) = ed.lsp.rx.recv_timeout(Duration::from_millis(10)) {
                handle_incoming(ed, s, ev);
            }
        }
        // Not reaped yet: done with it all the same, as the sentinel
        // will be once the kill takes.
        if ed.lsp.servers.contains_key(&sid) {
            exited(ed, sid, None, Some(libc::SIGKILL));
        }
    }
    // `jsonrpc-shutdown` with cleanup, and the events buffer: gone,
    // unless kept (`C-u M-x eglot-shutdown`, `eglot-reconnect`).
    if !preserve_buffers {
        for b in [bufs.0, bufs.1] {
            if ed.buffers.contains_key(b) {
                crate::commands::buffers::kill_buffer_internal(ed, b);
            }
        }
    }
    ed.needs_redisplay = true;
}

/// The server a command acts on: the current buffer's.
fn read_server(ed: &mut Editor) -> Result<ServerId, CmdError> {
    current_server(ed)
}

pub fn eglot_shutdown(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let sid = read_server(ed)?;
    shutdown(ed, sid, !arg.is_none());
    Ok(())
}

pub fn eglot_shutdown_all(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let ids: Vec<ServerId> = ed.lsp.servers.keys().copied().collect();
    for sid in ids {
        shutdown(ed, sid, !arg.is_none());
    }
    Ok(())
}

pub fn eglot_reconnect(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let sid = read_server(ed)?;
    let (contact, root, argv, bufs) = {
        let s = &ed.lsp.servers[&sid];
        (
            s.contact.clone(),
            s.root.clone(),
            s.argv.clone(),
            (s.events, s.stderr),
        )
    };
    shutdown(ed, sid, true);
    ed.lsp.reconnecting = Some(bufs);
    connect(ed, contact, root, argv)?;
    message(ed, "Reconnected!");
    Ok(())
}

fn show_buffer(ed: &mut Editor, b: BufferId) -> CmdResult {
    if !ed.buffers.contains_key(b) {
        return Err(user("Can’t find an Eglot events buffer!"));
    }
    let w = crate::commands::windows::display_buffer(ed, b).0;
    let len = ed.buf(b).len();
    ed.set_window_point(w, len);
    Ok(())
}

pub fn eglot_events_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let sid = read_server(ed)?;
    let b = ed.lsp.servers[&sid].events;
    show_buffer(ed, b)
}

pub fn eglot_stderr_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let sid = read_server(ed)?;
    let b = ed.lsp.servers[&sid].stderr;
    show_buffer(ed, b)
}

pub fn eglot_clear_status(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let sid = read_server(ed)?;
    ed.lsp.servers.get_mut(&sid).unwrap().last_error = None;
    ed.needs_redisplay = true;
    Ok(())
}

pub fn eglot_forget_pending(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let sid = read_server(ed)?;
    ed.lsp
        .servers
        .get_mut(&sid)
        .unwrap()
        .pending
        .retain(|_, (p, _)| matches!(p, Pending::Waited | Pending::Initialize | Pending::Shutdown));
    ed.needs_redisplay = true;
    Ok(())
}

// ----------------------------------------------------------------
// The mode line.

/// Text with faces over column ranges of it.
pub type Painted = (String, Vec<(std::ops::Range<usize>, &'static str)>);

/// The ` [eglot:noel/1/42%] ` part of a managed buffer's mode line, where
/// `mode-line-misc-info` goes, and the faces of its parts as column
/// ranges within it.
pub fn mode_line(ed: &Editor, b: BufferId) -> Option<Painted> {
    let m = ed.buf(b).lsp.as_ref()?;
    let s = ed.lsp.servers.get(&m.server)?;
    let mut text = String::from(" [");
    let mut faces = Vec::new();
    let mut put = |text: &mut String, part: &str, face: &'static str| {
        let start = text.chars().count();
        text.push_str(part);
        faces.push((start..text.chars().count(), face));
    };
    put(&mut text, "eglot", "eglot-mode-line");
    text.push(':');
    put(&mut text, &s.nickname, "eglot-mode-line");
    if s.last_error.is_some() {
        text.push('/');
        put(&mut text, "error", "compilation-mode-line-fail");
    }
    let pending = s
        .pending
        .values()
        .filter(|(p, _)| !matches!(p, Pending::Ignore))
        .count();
    if pending > 0 {
        text.push('/');
        put(&mut text, &pending.to_string(), "warning");
    }
    let pcts: Vec<u32> = s.progress.values().filter_map(|p| p.percentage).collect();
    if !pcts.is_empty() && ed.get::<s::EglotReportProgress>() == "t" {
        let avg = pcts.iter().map(|&p| p as f64).sum::<f64>() / pcts.len() as f64;
        text.push('/');
        // `%d' of the average, which truncates it.
        put(&mut text, &format!("{}%", avg as i64), "eglot-mode-line");
    }
    text.push_str("] ");
    Some((text, faces))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_joins_like_emacs() {
        assert_eq!(
            shell_split("gopls  -rpc.trace"),
            vec!["gopls", "-rpc.trace"]
        );
        assert_eq!(shell_split("\"a b\" c"), vec!["a b", "c"]);
        assert_eq!(shell_join(&["a b".into(), "c".into()]), "\"a b\" c");
    }
}
