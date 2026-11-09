//! The Language Server Protocol, as noel's client speaks it (design §27.2):
//! `Content-Length` framing, JSON-RPC 2.0 messages, the protocol types
//! noel reads, `file:` URIs, and server processes with their threads.
//!
//! The crate knows nothing of buffers or the editor. Values noel passes
//! through without reading (initialization options, workspace
//! configuration, command arguments, the `data` of code actions and
//! completion items) stay [`serde_json::Value`].

pub mod jsonrpc;
pub mod transport;
pub mod types;
pub mod uri;

pub use jsonrpc::{Id, Message, ResponseError, read_message, write_message};
pub use serde_json::{Value, json};
pub use transport::{Incoming, Transport};
pub use uri::{path_to_uri, uri_to_path};
