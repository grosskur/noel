//! Vue language tools split a single document between the Vue server and
//! TypeScript. Both processes see unsaved edits. Vue's private requests
//! go to the TypeScript plugin, and its empty answers for script code
//! get a second look from tsserver.

use super::*;
use noel_lsp::{path_to_uri, uri_to_path};

enum Reply {
    Vue(Value),
    Editor(i64, &'static str),
    Diagnostics(String, i64, usize),
}

#[derive(Default)]
struct Document {
    version: i64,
    vue: Vec<types::Diagnostic>,
    ts: [Vec<types::Diagnostic>; 2],
}

pub(super) struct Bridge {
    ts: Transport,
    root: PathBuf,
    seq: u64,
    pending: HashMap<u64, Reply>,
    fallback: HashMap<i64, (&'static str, Value)>,
    docs: HashMap<String, Document>,
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.ts.kill();
    }
}

impl Bridge {
    pub fn start(ed: &Editor, sid: ServerId) -> std::io::Result<Self> {
        let server = &ed.lsp.servers[&sid];
        let mut argv = vec![
            "tsserver".to_owned(),
            "--disableAutomaticTypingAcquisition".into(),
            "--globalPlugins".into(),
            "@vue/typescript-plugin".into(),
        ];
        // npm installs the plugin alongside the Vue language server.
        if let Some(bin) =
            programs::executable_find(&server.argv[0]).and_then(|p| p.canonicalize().ok())
            && let Some(dir) = bin
                .ancestors()
                .find(|d| d.ends_with("node_modules"))
                .and_then(Path::parent)
        {
            argv.extend([
                "--pluginProbeLocations".into(),
                dir.to_string_lossy().into_owned(),
            ]);
        }
        let ts = Transport::spawn_typescript(
            sid,
            &argv,
            &server.root,
            ed.lsp.tx.clone(),
            ed.lsp.waker.clone(),
        )?;
        let mut bridge = Self {
            ts,
            root: server.root.clone(),
            seq: 0,
            pending: HashMap::new(),
            fallback: HashMap::new(),
            docs: HashMap::new(),
        };
        // ScriptKind.Deferred lets the Vue plugin interpret the file.
        let extension = json!({"extension":".vue","isMixedContent":true,"scriptKind":7});
        bridge.send(
            "configure",
            json!({"extraFileExtensions":[extension]}),
            None,
        );
        Ok(bridge)
    }

    fn send(&mut self, cmd: &str, args: Value, reply: Option<Reply>) {
        self.seq += 1;
        if let Some(reply) = reply {
            self.pending.insert(self.seq, reply);
        }
        self.ts.send_typescript(
            &json!({"seq":self.seq, "type":"request", "command":cmd, "arguments":args}),
        );
    }

    pub fn document(&mut self, method: &str, params: &Value) {
        let doc = &params["textDocument"];
        let Some(uri) = doc["uri"].as_str() else {
            return;
        };
        let Some(file) = uri_to_path(uri) else { return };
        let version = doc["version"].as_i64().unwrap_or_default();
        match method {
            "textDocument/didOpen" => {
                self.docs.insert(uri.to_owned(), Document::default());
                self.open(&file, &doc["text"]);
            }
            "textDocument/didChange" => {
                let Some(changes) = params["contentChanges"].as_array() else {
                    return;
                };
                for c in changes {
                    if let Some(r) = c.get("range") {
                        let mut args = location(&file, &r["start"]);
                        args["endLine"] = one(&r["end"]["line"]);
                        args["endOffset"] = one(&r["end"]["character"]);
                        args["insertString"] = c["text"].clone();
                        self.send("change", args, None);
                    } else {
                        self.send("close", json!({"file":file}), None);
                        self.open(&file, &c["text"]);
                    }
                }
            }
            "textDocument/didClose" => {
                self.docs.remove(uri);
                self.send("close", json!({"file":file}), None);
                return;
            }
            _ => return,
        }
        let Some(doc) = self.docs.get_mut(uri) else {
            return;
        };
        doc.version = version;
        doc.ts = Default::default();
        for (i, cmd) in ["syntacticDiagnosticsSync", "semanticDiagnosticsSync"]
            .into_iter()
            .enumerate()
        {
            self.send(
                cmd,
                json!({"file":file}),
                Some(Reply::Diagnostics(uri.to_owned(), version, i)),
            );
        }
    }

    fn open(&mut self, file: &Path, text: &Value) {
        self.send(
            "open",
            json!({"file":file,"fileContent":text,"projectRootPath":self.root}),
            None,
        );
    }

    pub fn merge(&mut self, p: &mut types::PublishDiagnosticsParams) {
        if let Some(doc) = self.docs.get_mut(&p.uri)
            && p.version.is_none_or(|v| v == doc.version)
        {
            doc.vue.clone_from(&p.diagnostics);
            p.diagnostics.extend(doc.ts.iter().flatten().cloned());
        }
    }

    pub fn track(&mut self, id: i64, method: &str, params: &Value) {
        let command = match method {
            "textDocument/hover" => "quickinfo",
            "textDocument/definition" => "definition",
            "textDocument/completion" => "completionInfo",
            _ => return,
        };
        if let Some(uri) = params["textDocument"]["uri"].as_str()
            && self.docs.contains_key(uri)
            && let Some(file) = uri_to_path(uri)
        {
            self.fallback
                .insert(id, (command, location(&file, &params["position"])));
        }
    }

    pub fn cancel(&mut self, id: i64) {
        self.fallback.remove(&id);
        self.pending
            .retain(|_, p| !matches!(p, Reply::Editor(n,_) if *n==id));
    }

    pub fn fallback(&mut self, id: i64, result: &Result<Value, ResponseError>) -> bool {
        let Some((cmd, args)) = self.fallback.remove(&id) else {
            return false;
        };
        let Ok(v) = result else {
            return false;
        };
        if v.is_null()
            || v.as_array().is_some_and(Vec::is_empty)
            || v["items"].as_array().is_some_and(Vec::is_empty)
        {
            self.send(cmd, args, Some(Reply::Editor(id, cmd)));
            return true;
        }
        false
    }
}

// Both protocols count UTF-16 code units. TypeScript starts at one.
fn one(n: &Value) -> Value {
    json!(n.as_u64().unwrap_or(0).saturating_add(1))
}
fn location(file: &Path, pos: &Value) -> Value {
    json!({"file": file, "line": one(&pos["line"]), "offset":one(&pos["character"])})
}
fn position(p: &Value) -> Value {
    let line = p["line"].as_u64().unwrap_or(1).saturating_sub(1);
    let character = p["offset"].as_u64().unwrap_or(1).saturating_sub(1);
    json!({"line":line, "character":character})
}
fn range(v: &Value) -> Value {
    json!({"start":position(&v["start"]),"end":position(&v["end"])})
}

fn answer(cmd: &str, v: &Value) -> Value {
    match cmd {
        "quickinfo" if v["displayString"].is_string() => {
            json!({"contents":v["displayString"],"range":range(v)})
        }
        "completionInfo" => Value::Array(
            v["entries"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| {
                    let name = e["name"].as_str()?;
                    Some(json!({"label":name, "detail":e["kind"],"sortText":e["sortText"]}))
                })
                .collect(),
        ),
        "definition" => Value::Array(
            v.as_array()
                .into_iter()
                .flatten()
                .filter_map(|d| {
                    Some(
                        json!({"uri":path_to_uri(Path::new(d["file"].as_str()?)),"range":range(d)}),
                    )
                })
                .collect(),
        ),
        _ => Value::Null,
    }
}

pub(super) fn request(ed: &mut Editor, sid: ServerId, params: Value) {
    let Some(requests) = params.as_array() else {
        return;
    };
    for request in requests {
        let Some([id, cmd, args]) = request.as_array().map(Vec::as_slice) else {
            continue;
        };
        if let Some(bridge) = &mut ed.lsp.servers.get_mut(&sid).unwrap().vue
            && let Some(cmd) = cmd.as_str().filter(|c| c.starts_with("_vue:"))
        {
            bridge.send(cmd, args.clone(), Some(Reply::Vue(id.clone())));
        } else {
            // Vue waits for a response even when TypeScript is missing.
            notify(ed, sid, "tsserver/response", json!([[id, null]]));
        }
    }
}

pub(super) fn incoming(ed: &mut Editor, sid: ServerId, msg: Option<Value>) {
    let server = ed.lsp.servers.get_mut(&sid).unwrap();
    let Some(bridge) = &mut server.vue else {
        return;
    };
    if let Some(msg) = msg {
        if let Some(reply) = msg["request_seq"]
            .as_u64()
            .and_then(|seq| bridge.pending.remove(&seq))
        {
            finish(ed, sid, reply, &msg["body"]);
        }
    } else {
        let pending = std::mem::take(&mut bridge.pending);
        bridge.ts.pid = 0;
        server.vue = None;
        log_internal(ed, sid, "TypeScript server exited");
        for reply in pending.into_values() {
            finish(ed, sid, reply, &Value::Null);
        }
    }
}

fn diagnostic(d: &Value) -> Option<types::Diagnostic> {
    let severity = match d["category"].as_str() {
        Some("warning") => 2,
        Some("suggestion") => 4,
        _ => 1,
    };
    Some(types::Diagnostic {
        range: serde_json::from_value(range(d)).ok()?,
        severity: Some(severity),
        source: Some("ts".into()),
        code: d.get("code").cloned(),
        message: d["text"].as_str()?.to_owned(),
        ..Default::default()
    })
}

fn finish(ed: &mut Editor, sid: ServerId, reply: Reply, body: &Value) {
    match reply {
        Reply::Vue(id) => notify(ed, sid, "tsserver/response", json!([[id, body]])),
        Reply::Editor(id, cmd) => dispatch::response(ed, sid, Id::Num(id), Ok(answer(cmd, body))),
        Reply::Diagnostics(uri, version, index) => {
            let Some(doc) = ed
                .lsp
                .servers
                .get_mut(&sid)
                .and_then(|s| s.vue.as_mut())
                .and_then(|b| b.docs.get_mut(&uri))
            else {
                return;
            };
            if doc.version != version {
                return;
            }
            doc.ts[index] = body
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(diagnostic)
                .collect();
            let diagnostics = doc
                .vue
                .iter()
                .chain(doc.ts.iter().flatten())
                .cloned()
                .collect();
            flymake::published(
                ed,
                sid,
                types::PublishDiagnosticsParams {
                    uri,
                    version: Some(version),
                    diagnostics,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typescript_positions_and_locations() {
        let pos = json!({"line":3,"character":17});
        let path = Path::new("/app/my page.vue");
        let start = location(path, &pos);
        assert_eq!(start, json!({"file":path,"line":4,"offset":18}));
        let item = json!({"file":path,"start":start,"end":{"line":4,"offset":22}});
        let result = answer("definition", &json!([item]));
        assert_eq!(result[0]["uri"], "file:///app/my%20page.vue");
        assert_eq!(result[0]["range"]["start"], pos);
        assert_eq!(result[0]["range"]["end"]["character"], 21);
    }

    #[test]
    fn translate_tsserver_results() {
        assert_eq!(answer("quickinfo", &Value::Null), Value::Null);
        assert_eq!(
            answer(
                "completionInfo",
                &json!({"entries":[{"name":"size","kind":"property","sortText":"01"}]})
            ),
            json!([{"label":"size","detail":"property","sortText":"01"}])
        );
        assert_eq!(
            answer("quickinfo", &json!({"displayString":"const x: number"}))["contents"],
            "const x: number"
        );
    }
}
