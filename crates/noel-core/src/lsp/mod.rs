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
mod dispatch;
pub mod eldoc;
pub mod flymake;
mod lifecycle;
pub mod programs;
pub mod refactor;
mod vue;
pub mod watch;
pub mod xref;

pub use dispatch::*;
pub use lifecycle::*;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use noel_lsp::transport::Waker;
use noel_lsp::types::{self, capable};
use noel_lsp::{Id, Incoming, Message, ResponseError, Transport, Value, json};
use noel_syntax::Lang;
use noel_text::{ColumnUnit, LspChanges};

use crate::buffer::{BufferId, Mode};
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec};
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
    Diagnostic(BufferId, i64),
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
    vue: Option<vue::Bridge>,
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
        cmd!(
            "eglot-list-connections",
            eglot_list_connections,
            CmdFlags::NONE,
            "",
            "List active EGLOT language server connections in `*EGLOT connections*'."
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
pub fn server_capable<'a>(ed: &'a Editor, sid: ServerId, path: &[&str]) -> Option<&'a Value> {
    let ignored = ed.get::<s::EglotIgnoredServerCapabilities>();
    ed.lsp.servers.get(&sid)?.capable(&ignored, path)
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
    if let Some(bridge) = ed.lsp.servers.get_mut(&sid).and_then(|s| s.vue.as_mut()) {
        bridge.document(method, &params);
    }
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
    if let Some(bridge) = &mut s.vue {
        bridge.track(id, method, &params);
    }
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
    // On a trigger character the command waits for the formatter. Send
    // every edit first, then queue formatting ahead of the background
    // work those edits trigger. Other requests (including barriers)
    // keep their usual order.
    let on_type = method == "textDocument/onTypeFormatting";
    let mut refresh = Vec::new();
    if on_type {
        refresh = managed_buffers(ed, sid);
        refresh.retain(|&b| send_changes(ed, b));
    } else {
        flush_server_changes(ed, sid);
    }
    let id = send_request(ed, sid, method, params, Pending::Waited);
    // Queue these even if the formatter fails or the user quits.
    for b in refresh {
        after_send(ed, b);
    }
    let Some(id) = id else {
        return Err(CmdError::user("[eglot] No current JSON-RPC connection"));
    };
    let start = Instant::now();
    // Fast replies need just the final frame. For a slower formatter,
    // show the local edit once while waiting. Count indentation against
    // the time to that frame. The next key still sees the completed
    // command, including the server's edits in the same undo group.
    let mut display = (on_type && ed.kmacro.depth == 0 && ed.unread.is_empty())
        .then(|| ed.clock.last_input + Duration::from_micros(500));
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
        let mut wait = Duration::from_millis(10);
        if !timeout.is_zero() {
            let left = timeout.saturating_sub(start.elapsed());
            if left.is_zero() {
                forget_request(ed, sid, id);
                return Err(CmdError::user(format!(
                    "jsonrpc-error: \"request id={id} failed:\", (jsonrpc-error-message . \"Timed out\")"
                )));
            }
            wait = wait.min(left);
        }
        if let Some(deadline) = display {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                display = None;
                if ed.needs_redisplay && !ed.input_closed && ed.exiting.is_none() {
                    ed.redisplay_while_formatting();
                }
                continue;
            }
            wait = wait.min(left);
        }
        match ed.lsp.rx.recv_timeout(wait) {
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
        if let Some(bridge) = &mut s.vue {
            bridge.cancel(id);
        }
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
    if send_changes(ed, b) {
        after_send(ed, b);
    }
}

/// True when the document version advanced and its decorations need refreshing.
fn send_changes(ed: &mut Editor, b: BufferId) -> bool {
    let Some(sid) = managing(ed, b) else {
        return false;
    };
    let full_only = ed.lsp.servers[&sid].sync_kind() == 1;
    let buf = ed.buf_mut(b);
    let Some(changes) = buf.text.take_lsp_changes() else {
        return false;
    };
    let m = buf.lsp.as_mut().unwrap();
    m.changes_due = None;
    let content: Vec<Value> = match changes {
        LspChanges::Incremental(c) if c.is_empty() => return false,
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
    true
}

fn after_send(ed: &mut Editor, b: BufferId) {
    flymake::pull(ed, b);
    decorations::after_send(ed, b);
}

fn managed_buffers(ed: &Editor, sid: ServerId) -> Vec<BufferId> {
    ed.lsp
        .servers
        .get(&sid)
        .map(|s| s.managed.clone())
        .unwrap_or_default()
}

/// Sends the kept changes of every buffer server `sid` manages.
pub fn flush_server_changes(ed: &mut Editor, sid: ServerId) {
    for b in managed_buffers(ed, sid) {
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
    range_in_unit(ed, b, r, unit_of(ed, b))
}

fn range_in_unit(
    ed: &Editor,
    b: BufferId,
    r: types::Range,
    unit: ColumnUnit,
) -> std::ops::Range<usize> {
    let pos = |p: types::Position| {
        ed.buf(b)
            .text
            .from_lsp_position(p.line as usize, p.character as usize, unit)
    };
    let a = pos(r.start);
    let e = pos(r.end);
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
