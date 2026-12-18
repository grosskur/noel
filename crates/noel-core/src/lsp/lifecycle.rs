//! Language server startup, shutdown, buffer management, and user commands.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use noel_lsp::{Transport, Value, json, path_to_uri};
use noel_text::ColumnUnit;

use crate::buffer::{BufferId, BufferKind, Mode};
use crate::command::{CmdError, CmdResult, PrefixArg};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, Require};
use crate::settings::s;

use super::*;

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
pub(super) fn shell_join(argv: &[String]) -> String {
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
pub(super) fn shell_split(s: &str) -> Vec<String> {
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
pub(super) fn connect(
    ed: &mut Editor,
    contact: Contact,
    root: PathBuf,
    argv: Vec<String>,
) -> CmdResult {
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
        vue: None,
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
pub(super) fn connect_timed_out(ed: &mut Editor, sid: ServerId) -> bool {
    let due = ed.lsp.servers.get(&sid).is_some_and(|s| {
        s.state == State::Connecting && s.connect_deadline.is_some_and(|t| Instant::now() >= t)
    });
    if due {
        shutdown(ed, sid, false);
    }
    due
}

/// `Timed out after N seconds`, N as Emacs prints the setting.
pub(super) fn timed_out_message(ms: i64) -> String {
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
            "diagnostic": {"dynamicRegistration": false},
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
pub(super) fn initialized(ed: &mut Editor, sid: ServerId, result: Value) {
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
    if name == "@vue/language-server"
        && unit == ColumnUnit::Utf16
        && ed.lsp.servers[&sid].contact.langs.contains(&Lang::Vue)
    {
        match vue::Bridge::start(ed, sid) {
            Ok(bridge) => ed.lsp.servers.get_mut(&sid).unwrap().vue = Some(bridge),
            Err(e) => log_internal(ed, sid, &format!("Vue TypeScript service unavailable: {e}")),
        }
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
    flymake::pull(ed, b);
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

/// `M-x eglot-list-connections`: list active language server connections
/// in `*EGLOT connections*`.
pub fn eglot_list_connections(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if ed.lsp.servers.is_empty() {
        message(ed, "No active EGLOT connections");
        return Ok(());
    }
    let mut rows: Vec<(String, String, String, String, String)> = ed
        .lsp
        .servers
        .values()
        .map(|s| {
            let status = match s.state {
                State::Connecting => "connecting",
                State::Running => "running",
                State::ShuttingDown => "shutting down",
                State::Exited => "exited",
            };
            (
                s.name.clone(),
                s.nickname.clone(),
                s.contact.modes.join(", "),
                s.managed.len().to_string(),
                status.to_string(),
            )
        })
        .collect();
    rows.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));

    let w0 = rows
        .iter()
        .map(|r| r.0.len())
        .max()
        .unwrap_or(0)
        .max("Server".len());
    let w1 = rows
        .iter()
        .map(|r| r.1.len())
        .max()
        .unwrap_or(0)
        .max("Project".len());
    let w2 = rows
        .iter()
        .map(|r| r.2.len())
        .max()
        .unwrap_or(0)
        .max("Modes".len());
    let w3 = rows
        .iter()
        .map(|r| r.3.len())
        .max()
        .unwrap_or(0)
        .max("Buffers".len());

    let header = format!(
        "{:<w0$}  {:<w1$}  {:<w2$}  {:>w3$}  Status",
        "Server", "Project", "Modes", "Buffers"
    );
    let mut text = String::new();
    for (name, proj, modes, bufs, status) in &rows {
        text.push_str(&format!(
            "{name:<w0$}  {proj:<w1$}  {modes:<w2$}  {bufs:>w3$}  {status}\n"
        ));
    }

    let b = ed.get_buffer_create("*EGLOT connections*", BufferKind::Special, Mode::Help);
    ed.buf_mut(b).text.set_undo_enabled(false);
    ed.buf_mut(b).set_contents(&text);
    ed.buf_mut(b).text.set_read_only(true);
    ed.buf_mut(b).text.set_modified(false);
    ed.buf_mut(b).text.set_point(0);
    ed.buf_mut(b).header_line = Some(header);
    crate::commands::windows::display_buffer(ed, b);
    Ok(())
}
