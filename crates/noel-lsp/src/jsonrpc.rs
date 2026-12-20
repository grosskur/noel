//! JSON-RPC 2.0 over LSP's base protocol: each message is a header with its
//! `Content-Length`, a blank line, and that many bytes of JSON.

use std::fmt;
use std::io::{self, BufRead, Read, Write};

use serde_json::{Map, Value, json};

/// A request id. noel's own are numbers; a server's may be strings.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Id {
    Num(i64),
    Str(String),
}

impl Id {
    fn from_json(v: &Value) -> Option<Id> {
        match v {
            Value::Number(n) => n.as_i64().map(Id::Num),
            Value::String(s) => Some(Id::Str(s.clone())),
            _ => None,
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Id::Num(n) => json!(n),
            Id::Str(s) => json!(s),
        }
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Id::Num(n) => write!(f, "{n}"),
            Id::Str(s) => f.write_str(s),
        }
    }
}

/// A JSON-RPC error.
#[derive(Clone, Debug, PartialEq)]
pub struct ResponseError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl ResponseError {
    /// `MethodNotFound`, for requests noel doesn't handle.
    pub const METHOD_NOT_FOUND: i64 = -32601;
    /// `InvalidParams`.
    pub const INVALID_PARAMS: i64 = -32602;
    /// `InternalError`.
    pub const INTERNAL_ERROR: i64 = -32603;
    /// LSP's `RequestCancelled`.
    pub const REQUEST_CANCELLED: i64 = -32800;
    /// LSP’s `ContentModified`.
    pub const CONTENT_MODIFIED: i64 = -32801;

    pub fn new(code: i64, message: impl Into<String>) -> ResponseError {
        ResponseError {
            code,
            message: message.into(),
            data: None,
        }
    }
}

/// A message either way.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Request {
        id: Id,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
    Response {
        id: Id,
        result: Result<Value, ResponseError>,
    },
}

impl Message {
    pub fn request(id: i64, method: &str, params: Value) -> Message {
        Message::Request {
            id: Id::Num(id),
            method: method.to_string(),
            params,
        }
    }

    pub fn notification(method: &str, params: Value) -> Message {
        Message::Notification {
            method: method.to_string(),
            params,
        }
    }

    /// The message's method, if it has one.
    pub fn method(&self) -> Option<&str> {
        match self {
            Message::Request { method, .. } | Message::Notification { method, .. } => Some(method),
            Message::Response { .. } => None,
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("jsonrpc".into(), json!("2.0"));
        match self {
            Message::Request { id, method, params } => {
                m.insert("id".into(), id.to_json());
                m.insert("method".into(), json!(method));
                if !params.is_null() {
                    m.insert("params".into(), params.clone());
                }
            }
            Message::Notification { method, params } => {
                m.insert("method".into(), json!(method));
                if !params.is_null() {
                    m.insert("params".into(), params.clone());
                }
            }
            Message::Response { id, result } => {
                m.insert("id".into(), id.to_json());
                match result {
                    Ok(v) => {
                        m.insert("result".into(), v.clone());
                    }
                    Err(e) => {
                        let mut err = Map::new();
                        err.insert("code".into(), json!(e.code));
                        err.insert("message".into(), json!(e.message));
                        if let Some(d) = &e.data {
                            err.insert("data".into(), d.clone());
                        }
                        m.insert("error".into(), Value::Object(err));
                    }
                }
            }
        }
        Value::Object(m)
    }

    /// Reads a message from its JSON.
    pub fn from_json(v: Value) -> Result<Message, String> {
        let Value::Object(mut m) = v else {
            return Err("message is not an object".into());
        };
        let params = m.remove("params").unwrap_or(Value::Null);
        let id = m.get("id").and_then(Id::from_json);
        if let Some(method) = m.get("method").and_then(Value::as_str) {
            let method = method.to_string();
            return Ok(match id {
                Some(id) => Message::Request { id, method, params },
                None => Message::Notification { method, params },
            });
        }
        let Some(id) = id else {
            return Err("message has neither a method nor an id".into());
        };
        let result = match m.remove("error") {
            Some(Value::Object(e)) => Err(ResponseError {
                code: e.get("code").and_then(Value::as_i64).unwrap_or(0),
                message: e
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                data: e.get("data").cloned(),
            }),
            _ => Ok(m.remove("result").unwrap_or(Value::Null)),
        };
        Ok(Message::Response { id, result })
    }
}

/// Writes `json` as one framed message.
pub fn write_message(w: &mut impl Write, json: &[u8]) -> io::Result<()> {
    write!(w, "Content-Length: {}\r\n\r\n", json.len())?;
    w.write_all(json)?;
    w.flush()
}

/// Frames a message's JSON.
pub fn frame(json: &[u8]) -> Vec<u8> {
    let mut out = format!("Content-Length: {}\r\n\r\n", json.len()).into_bytes();
    out.extend_from_slice(json);
    out
}

/// The longest header line read, and the largest body: a server
/// claiming more is broken, and mustn't make noel allocate it.
const MAX_HEADER_LINE: u64 = 64 << 10;
const MAX_BODY: usize = 1 << 30;

/// Reads one framed message's body, or `None` at the end of the input.
/// Header fields other than `Content-Length` are ignored; a header
/// without one is an error.
pub fn read_message(r: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut len = None;
    let mut line = String::new();
    let mut any = false;
    loop {
        line.clear();
        let n = r.by_ref().take(MAX_HEADER_LINE).read_line(&mut line)?;
        if n as u64 == MAX_HEADER_LINE && !line.ends_with('\n') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "message header line too long",
            ));
        }
        if n == 0 {
            return if any {
                Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "end of input in a message header",
                ))
            } else {
                Ok(None)
            };
        }
        any = true;
        let l = line.trim_end_matches(['\r', '\n']);
        if l.is_empty() {
            if len.is_none() {
                // Blank lines between messages are tolerated.
                any = false;
                continue;
            }
            break;
        }
        if let Some((k, v)) = l.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            len = Some(v.trim().parse::<usize>().map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("bad Content-Length: {}", v.trim()),
                )
            })?);
        }
    }
    let n = len.unwrap();
    if n > MAX_BODY {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Content-Length {n} is too large"),
        ));
    }
    // Grown as the bytes come, not allocated up front from the header.
    let mut body = Vec::new();
    r.by_ref().take(n as u64).read_to_end(&mut body)?;
    if body.len() < n {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "end of input in a message body",
        ));
    }
    Ok(Some(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let mut out = Vec::new();
        write_message(&mut out, br#"{"a":1}"#).unwrap();
        write_message(&mut out, "{\"é\":2}".as_bytes()).unwrap();
        assert!(out.starts_with(b"Content-Length: 7\r\n\r\n{\"a\":1}"));
        let mut r = std::io::BufReader::new(&out[..]);
        assert_eq!(read_message(&mut r).unwrap().unwrap(), br#"{"a":1}"#);
        assert_eq!(
            read_message(&mut r).unwrap().unwrap(),
            "{\"é\":2}".as_bytes()
        );
        assert_eq!(read_message(&mut r).unwrap(), None);
    }

    #[test]
    fn refuses_what_it_shouldnt_allocate() {
        let mut r = std::io::BufReader::new(&b"Content-Length: 100000000000000\r\n\r\n{}"[..]);
        assert_eq!(
            read_message(&mut r).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        let mut r = std::io::BufReader::new(&b"Content-Length: 99\r\n\r\n{}"[..]);
        assert_eq!(
            read_message(&mut r).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        let long = vec![b'x'; 100_000];
        let mut r = std::io::BufReader::new(&long[..]);
        assert_eq!(
            read_message(&mut r).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn frames_in_pieces_and_extra_headers() {
        let data = b"Content-Type: application/vscode-jsonrpc; charset=utf-8\r\ncontent-length:  2\r\n\r\n{}";
        // A reader that hands out one byte at a time.
        struct Slow<'a>(&'a [u8]);
        impl std::io::Read for Slow<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.0.is_empty() || buf.is_empty() {
                    return Ok(0);
                }
                buf[0] = self.0[0];
                self.0 = &self.0[1..];
                Ok(1)
            }
        }
        let mut r = std::io::BufReader::with_capacity(1, Slow(data));
        assert_eq!(read_message(&mut r).unwrap().unwrap(), b"{}");
    }

    #[test]
    fn bad_headers_are_errors() {
        let mut r = std::io::BufReader::new(&b"Content-Length: x\r\n\r\n"[..]);
        assert!(read_message(&mut r).is_err());
        let mut r = std::io::BufReader::new(&b"Content-Length: 9\r\n\r\n{}"[..]);
        assert!(read_message(&mut r).is_err());
        let mut r = std::io::BufReader::new(&b"Content-Len"[..]);
        assert!(read_message(&mut r).is_err());
    }

    #[test]
    fn messages_round_trip() {
        let msgs = [
            Message::request(1, "initialize", json!({"processId": 7})),
            Message::notification("initialized", json!({})),
            Message::Response {
                id: Id::Str("x".into()),
                result: Ok(json!(null)),
            },
            Message::Response {
                id: Id::Num(3),
                result: Err(ResponseError::new(-32601, "nope")),
            },
        ];
        for m in msgs {
            assert_eq!(Message::from_json(m.to_json()).unwrap(), m);
        }
        assert!(Message::from_json(json!({"jsonrpc": "2.0"})).is_err());
    }
}
