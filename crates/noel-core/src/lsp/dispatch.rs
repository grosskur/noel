//! Handling incoming LSP messages, progress, server requests, imenu, and mode line.

use std::time::{Duration, Instant};

use noel_lsp::{Id, Incoming, Message, ResponseError, Value, json, path_to_uri};

use crate::buffer::BufferId;
use crate::editor::Editor;
use crate::settings::s;

use super::*;

// ----------------------------------------------------------------
// What servers say.

pub(super) fn handle_incoming(ed: &mut Editor, sid: ServerId, ev: Incoming) {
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
        Incoming::TypeScript(v) => vue::incoming(ed, sid, v),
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

pub(super) fn response(
    ed: &mut Editor,
    sid: ServerId,
    id: Id,
    result: Result<Value, ResponseError>,
) {
    let Id::Num(n) = id else { return };
    let Some(s) = ed.lsp.servers.get_mut(&sid) else {
        return;
    };
    if let Some(bridge) = &mut s.vue
        && bridge.fallback(n, &result)
    {
        return;
    }
    let Some((pending, method)) = s.pending.remove(&n) else {
        return;
    };
    if let Err(e) = &result
        && e.code != ResponseError::REQUEST_CANCELLED
        && !(e.code == ResponseError::CONTENT_MODIFIED && matches!(pending, Pending::Eldoc(_)))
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
        Pending::Eldoc(asked) => eldoc::answered(ed, sid, asked, &method, result),
        Pending::Decorations(asked) => {
            if super::managing(ed, asked.buffer) == Some(sid)
                && let Ok(v) = result
            {
                decorations::answered(ed, asked, v);
            }
        }
        Pending::Diagnostic(b, ver) => {
            if let Ok(v) = result {
                flymake::pulled(ed, sid, b, ver, v);
            }
        }
        Pending::Ignore => {}
    }
}

fn notification(ed: &mut Editor, sid: ServerId, method: &str, params: Value) {
    match method {
        "tsserver/request" => vue::request(ed, sid, params),
        "textDocument/publishDiagnostics" => {
            if let Ok(mut p) = serde_json::from_value(params) {
                if let Some(bridge) = &mut ed.lsp.servers.get_mut(&sid).unwrap().vue {
                    bridge.merge(&mut p);
                }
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
            match refactor::apply_server_edit(ed, &edit, Some(sid)) {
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
        "workspace/diagnostic/refresh" => {
            let bufs = ed.lsp.servers[&sid].managed.clone();
            for b in bufs {
                flymake::pull(ed, b);
            }
            Ok(Value::Null)
        }
        // window/workDoneProgress/create and requests eglot doesn't know:
        // nil, outside its strict mode.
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
pub(super) fn exited(ed: &mut Editor, sid: ServerId, code: Option<i32>, signal: Option<i32>) {
    let Some(s) = ed.lsp.servers.get_mut(&sid) else {
        return;
    };
    s.state = State::Exited;
    s.transport = None;
    s.vue = None;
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
