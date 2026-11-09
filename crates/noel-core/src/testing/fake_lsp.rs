//! `noel-fake-lsp SCRIPT.json`: a language server that plays a script, so
//! LSP sessions are deterministic in tests and in the oracle harnesses,
//! with no real server (design §27.12).
//!
//! The script is a JSON object:
//!
//! - `capabilities`: the server's capabilities, over defaults that sync
//!   documents incrementally (`textDocumentSync` `change` 2, open and
//!   close, save).
//! - `serverInfo`: what `initialize` answers with; `{"name": "fake-lsp"}`
//!   by default.
//! - `encoding`: the position encoding to use, if the client offers it
//!   (`utf-8`, `utf-16`, `utf-32`); otherwise `utf-16`, the protocol's
//!   default, which the server then doesn't name.
//! - `responses`: the answer to each request method. A value is the
//!   result. `{"$seq": [A, B]}` answers A, then B, and B from then on;
//!   `{"$error": {"code": N, "message": M}}` answers with an error;
//!   `{"$delay": MS, "result": V}` answers after a wait. A method with no
//!   answer gets `null`. `initialize` is always answered with the
//!   capabilities above, after the wait of a `{"$delay": MS}` for it.
//! - `after`: messages to send after receiving a method, as
//!   `{"method": .., "params": ..}`, with an `id` for a request.
//!
//! In strings of answers and messages, `${uri}` is the URI of the document
//! the message that triggered them is about, `${root}` the root URI, and
//! `${file:NAME}` the URI of NAME under the root. A string that is just
//! `${version}`, `${line}` or `${character}` becomes the number: the
//! document's version, or the request's position.
//!
//! The server keeps each open document, applying every `didChange`, and
//! answers requests that let a test look at it: `noel/barrier` (`null`,
//! once everything before it is handled), `noel/documents` (each open
//! document's version, language id and text), `noel/received` (every
//! message received, but these), `noel/send`, whose params are a
//! message to send the client, and `noel/crash`, which exits at once.

use std::collections::HashMap;
use std::io::{BufReader, Write};
use std::path::PathBuf;

use noel_lsp::{Id, Message, ResponseError, Value, json, read_message, uri_to_path, write_message};

struct Doc {
    version: i64,
    language: String,
    text: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Unit {
    Utf8,
    Utf16,
    Utf32,
}

struct Server {
    script: Value,
    docs: HashMap<String, Doc>,
    received: Vec<Value>,
    seq: HashMap<String, usize>,
    root: String,
    unit: Unit,
    next_id: i64,
    out: std::io::Stdout,
}

/// The byte offset of `line`, `col` in `s`, counting columns in `unit`.
fn offset(s: &str, line: usize, col: usize, unit: Unit) -> usize {
    let mut start = 0;
    for _ in 0..line {
        match s[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return s.len(),
        }
    }
    let end = s[start..].find('\n').map_or(s.len(), |i| start + i);
    let mut n = 0;
    for (i, c) in s[start..end].char_indices() {
        if n >= col {
            return start + i;
        }
        n += match unit {
            Unit::Utf8 => c.len_utf8(),
            Unit::Utf16 => c.len_utf16(),
            Unit::Utf32 => 1,
        };
    }
    end
}

fn num(v: &Value, path: &[&str]) -> usize {
    let mut v = v;
    for k in path {
        v = &v[*k];
    }
    v.as_u64().unwrap_or(0) as usize
}

impl Server {
    fn send(&mut self, msg: &Message) {
        let json = msg.to_json().to_string();
        let _ = write_message(&mut self.out, json.as_bytes());
        let _ = self.out.flush();
    }

    /// Fills in a template's placeholders for a message with `params`.
    fn fill(&self, v: &Value, params: &Value) -> Value {
        let uri = params["textDocument"]["uri"].as_str().unwrap_or("");
        match v {
            Value::String(s) => match s.as_str() {
                "${version}" => json!(self.docs.get(uri).map_or(0, |d| d.version)),
                "${line}" => json!(num(params, &["position", "line"])),
                "${character}" => json!(num(params, &["position", "character"])),
                _ => {
                    let mut s = s.replace("${uri}", uri).replace("${root}", &self.root);
                    while let Some(i) = s.find("${file:") {
                        let Some(j) = s[i..].find('}') else { break };
                        let name = &s[i + 7..i + j];
                        let file = format!("{}/{name}", self.root);
                        s.replace_range(i..i + j + 1, &file);
                    }
                    json!(s)
                }
            },
            Value::Array(a) => Value::Array(a.iter().map(|x| self.fill(x, params)).collect()),
            Value::Object(o) => Value::Object(
                o.iter()
                    .map(|(k, x)| {
                        let key = match self.fill(&json!(k), params) {
                            Value::String(s) => s,
                            _ => k.clone(),
                        };
                        (key, self.fill(x, params))
                    })
                    .collect(),
            ),
            v => v.clone(),
        }
    }

    fn capabilities(&self) -> Value {
        let mut caps = json!({
            "textDocumentSync": {"openClose": true, "change": 2, "save": {"includeText": false}},
        });
        if let Some(c) = self.script.get("capabilities").and_then(Value::as_object) {
            for (k, v) in c {
                caps[k] = v.clone();
            }
        }
        if self.unit != Unit::Utf16 || self.script.get("encoding").is_some() {
            caps["positionEncoding"] = json!(match self.unit {
                Unit::Utf8 => "utf-8",
                Unit::Utf16 => "utf-16",
                Unit::Utf32 => "utf-32",
            });
        }
        caps
    }

    fn initialize(&mut self, params: &Value) -> Value {
        self.root = params["rootUri"]
            .as_str()
            .unwrap_or("")
            .trim_end_matches('/')
            .to_string();
        let offered: Vec<&str> = params["capabilities"]["general"]["positionEncodings"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        self.unit = match self.script.get("encoding").and_then(Value::as_str) {
            Some(e) if offered.contains(&e) => match e {
                "utf-8" => Unit::Utf8,
                "utf-32" => Unit::Utf32,
                _ => Unit::Utf16,
            },
            _ => Unit::Utf16,
        };
        json!({
            "capabilities": self.capabilities(),
            "serverInfo": self.script.get("serverInfo").cloned().unwrap_or(json!({"name": "fake-lsp"})),
        })
    }

    fn did_change(&mut self, params: &Value) {
        let uri = params["textDocument"]["uri"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let unit = self.unit;
        let Some(doc) = self.docs.get_mut(&uri) else {
            return;
        };
        if let Some(v) = params["textDocument"]["version"].as_i64() {
            doc.version = v;
        }
        for c in params["contentChanges"].as_array().into_iter().flatten() {
            let text = c["text"].as_str().unwrap_or("");
            if c.get("range").is_none() {
                doc.text = text.to_string();
                continue;
            }
            let a = offset(
                &doc.text,
                num(c, &["range", "start", "line"]),
                num(c, &["range", "start", "character"]),
                unit,
            );
            let b = offset(
                &doc.text,
                num(c, &["range", "end", "line"]),
                num(c, &["range", "end", "character"]),
                unit,
            );
            doc.text.replace_range(a..b.max(a), text);
        }
    }

    /// The answer to request `method`, or `None` to say nothing.
    fn answer(&mut self, method: &str, params: &Value) -> Option<Result<Value, ResponseError>> {
        Some(Ok(match method {
            "initialize" => {
                if let Some(ms) = self.script["responses"]["initialize"]["$delay"].as_u64() {
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                }
                self.initialize(params)
            }
            "shutdown" | "noel/barrier" => Value::Null,
            "noel/documents" => Value::Object(
                self.docs
                    .iter()
                    .map(|(uri, d)| {
                        (
                            uri.clone(),
                            json!({"version": d.version, "languageId": d.language, "text": d.text}),
                        )
                    })
                    .collect(),
            ),
            "noel/received" => Value::Array(self.received.clone()),
            // Dies at once, as a crashing server does.
            "noel/crash" => std::process::exit(1),
            "noel/send" => {
                if let Ok(m) = Message::from_json(params.clone()) {
                    self.send(&m);
                }
                Value::Null
            }
            _ => {
                let Some(r) = self.script["responses"].get(method).cloned() else {
                    return Some(Ok(Value::Null));
                };
                let r = if let Some(seq) = r.get("$seq").and_then(Value::as_array) {
                    let i = self.seq.entry(method.to_string()).or_insert(0);
                    let v = seq.get(*i).or(seq.last()).cloned().unwrap_or(Value::Null);
                    *i += 1;
                    v
                } else {
                    r
                };
                if let Some(e) = r.get("$error") {
                    return Some(Err(ResponseError::new(
                        e["code"].as_i64().unwrap_or(-32603),
                        e["message"].as_str().unwrap_or("error"),
                    )));
                }
                if let Some(ms) = r.get("$delay").and_then(Value::as_u64) {
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                    return Some(Ok(self.fill(&r["result"], params)));
                }
                self.fill(&r, params)
            }
        }))
    }

    /// Sends the messages the script has for after `method`.
    fn after(&mut self, method: &str, params: &Value) {
        let msgs = self.script["after"][method]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for m in msgs {
            let m = self.fill(&m, params);
            let method = m["method"].as_str().unwrap_or("").to_string();
            let p = m["params"].clone();
            let msg = if m.get("id").is_some() {
                self.next_id += 1;
                Message::Request {
                    id: Id::Str(format!("fake-{}", self.next_id)),
                    method,
                    params: p,
                }
            } else {
                Message::Notification { method, params: p }
            };
            self.send(&msg);
        }
    }

    fn handle(&mut self, msg: Message) -> bool {
        match msg {
            Message::Request { id, method, params } => {
                if !method.starts_with("noel/") {
                    self.received
                        .push(json!({"method": method, "params": params}));
                }
                if let Some(result) = self.answer(&method, &params) {
                    self.send(&Message::Response { id, result });
                }
                self.after(&method, &params);
            }
            Message::Notification { method, params } => {
                self.received
                    .push(json!({"method": method, "params": params}));
                match method.as_str() {
                    "exit" => return false,
                    "textDocument/didOpen" => {
                        let d = &params["textDocument"];
                        self.docs.insert(
                            d["uri"].as_str().unwrap_or("").to_string(),
                            Doc {
                                version: d["version"].as_i64().unwrap_or(0),
                                language: d["languageId"].as_str().unwrap_or("").to_string(),
                                text: d["text"].as_str().unwrap_or("").to_string(),
                            },
                        );
                    }
                    "textDocument/didChange" => self.did_change(&params),
                    "textDocument/didClose" => {
                        if let Some(u) = params["textDocument"]["uri"].as_str() {
                            self.docs.remove(u);
                        }
                    }
                    _ => {}
                }
                self.after(&method, &params);
            }
            Message::Response { id, result } => {
                let result = match result {
                    Ok(v) => json!({"result": v}),
                    Err(e) => json!({"error": {"code": e.code, "message": e.message}}),
                };
                self.received
                    .push(json!({"response": id.to_string(), "answer": result}));
            }
        }
        true
    }
}

/// Runs the server on stdin and stdout until `exit` or the end of input.
pub fn main() -> i32 {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: noel-fake-lsp SCRIPT.json");
        return 2;
    };
    let script: Value = match std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
    {
        Ok(v) => v,
        Err(e) => {
            eprintln!("noel-fake-lsp: {path}: {e}");
            return 2;
        }
    };
    let mut s = Server {
        script,
        docs: HashMap::new(),
        received: Vec::new(),
        seq: HashMap::new(),
        root: String::new(),
        unit: Unit::Utf16,
        next_id: 0,
        out: std::io::stdout(),
    };
    eprintln!("noel-fake-lsp: started");
    let mut r = BufReader::new(std::io::stdin());
    while let Ok(Some(body)) = read_message(&mut r) {
        let Ok(v) = serde_json::from_slice::<Value>(&body) else {
            continue;
        };
        let Ok(m) = Message::from_json(v) else {
            continue;
        };
        if !s.handle(m) {
            break;
        }
    }
    0
}

/// The path of the file a `file:` URI under the fake server's root names,
/// for tests.
pub fn path_of(uri: &str) -> Option<PathBuf> {
    uri_to_path(uri)
}
