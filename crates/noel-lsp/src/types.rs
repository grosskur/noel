//! The LSP types noel reads, as lenient serde structs: unknown fields are
//! ignored and missing optional ones default, so a server that sends a
//! little more or less than the specification still works. What noel
//! sends is built with `json!` where it is written.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// A field as a server may send it: `null`, or a value of the wrong
/// type, is the field's default, as eglot reads `null` as nil, so one
/// odd field doesn't lose the message it is in.
fn lenient<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let v = Value::deserialize(d)?;
    Ok(serde_json::from_value(v).unwrap_or_default())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Position {
    #[serde(default, deserialize_with = "lenient")]
    pub line: u32,
    #[serde(default, deserialize_with = "lenient")]
    pub character: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Range {
    #[serde(default, deserialize_with = "lenient")]
    pub start: Position,
    #[serde(default, deserialize_with = "lenient")]
    pub end: Position,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub uri: String,
    #[serde(default, deserialize_with = "lenient")]
    pub range: Range,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocationLink {
    pub target_uri: String,
    #[serde(default, deserialize_with = "lenient")]
    pub target_range: Range,
    #[serde(default, deserialize_with = "lenient")]
    pub target_selection_range: Option<Range>,
}

/// The locations a definition, declaration, implementation, type
/// definition or references request answers with: a location, a list of
/// them, a list of links, or nothing. A link goes to its selection range.
pub fn locations(v: &Value) -> Vec<Location> {
    let one = |v: &Value| -> Option<Location> {
        if v.get("targetUri").is_some() {
            let l: LocationLink = serde_json::from_value(v.clone()).ok()?;
            Some(Location {
                uri: l.target_uri,
                range: l.target_selection_range.unwrap_or(l.target_range),
            })
        } else {
            serde_json::from_value(v.clone()).ok()
        }
    };
    match v {
        Value::Array(a) => a.iter().filter_map(one).collect(),
        Value::Null => Vec::new(),
        v => one(v).into_iter().collect(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextEdit {
    #[serde(default, deserialize_with = "lenient")]
    pub range: Range,
    #[serde(default, deserialize_with = "lenient")]
    pub new_text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionedTextDocumentIdentifier {
    pub uri: String,
    #[serde(default, deserialize_with = "lenient")]
    pub version: Option<i64>,
}

/// One entry of a workspace edit's `documentChanges`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentChange {
    Edit {
        uri: String,
        version: Option<i64>,
        edits: Vec<TextEdit>,
    },
    Create {
        uri: String,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Rename {
        old_uri: String,
        new_uri: String,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Delete {
        uri: String,
        recursive: bool,
        ignore_if_not_exists: bool,
    },
}

/// A workspace edit, its `changes` and `documentChanges` as one list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceEdit {
    pub changes: Vec<DocumentChange>,
}

impl<'de> Deserialize<'de> for WorkspaceEdit {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        Ok(WorkspaceEdit::from_json(&v))
    }
}

impl WorkspaceEdit {
    pub fn from_json(v: &Value) -> WorkspaceEdit {
        let mut changes = Vec::new();
        let flag = |o: &Value, k: &str| {
            o.get("options")
                .and_then(|x| x.get(k))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        };
        let s = |o: &Value, k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        if let Some(dc) = v.get("documentChanges").and_then(Value::as_array) {
            for c in dc {
                match c.get("kind").and_then(Value::as_str) {
                    Some("create") => changes.push(DocumentChange::Create {
                        uri: s(c, "uri"),
                        overwrite: flag(c, "overwrite"),
                        ignore_if_exists: flag(c, "ignoreIfExists"),
                    }),
                    Some("rename") => changes.push(DocumentChange::Rename {
                        old_uri: s(c, "oldUri"),
                        new_uri: s(c, "newUri"),
                        overwrite: flag(c, "overwrite"),
                        ignore_if_exists: flag(c, "ignoreIfExists"),
                    }),
                    Some("delete") => changes.push(DocumentChange::Delete {
                        uri: s(c, "uri"),
                        recursive: flag(c, "recursive"),
                        ignore_if_not_exists: flag(c, "ignoreIfNotExists"),
                    }),
                    _ => {
                        let doc: VersionedTextDocumentIdentifier =
                            match c.get("textDocument").cloned().map(serde_json::from_value) {
                                Some(Ok(d)) => d,
                                _ => continue,
                            };
                        let edits = c
                            .get("edits")
                            .cloned()
                            .and_then(|e| serde_json::from_value(e).ok())
                            .unwrap_or_default();
                        changes.push(DocumentChange::Edit {
                            uri: doc.uri,
                            version: doc.version,
                            edits,
                        });
                    }
                }
            }
        } else if let Some(m) = v.get("changes").and_then(Value::as_object) {
            for (uri, edits) in m {
                changes.push(DocumentChange::Edit {
                    uri: uri.clone(),
                    version: None,
                    edits: serde_json::from_value(edits.clone()).unwrap_or_default(),
                });
            }
        }
        WorkspaceEdit { changes }
    }
}

/// A diagnostic's severity, 1 to 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error = 1,
    Warning = 2,
    Information = 3,
    Hint = 4,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    #[serde(default, deserialize_with = "lenient")]
    pub range: Range,
    #[serde(default, deserialize_with = "lenient")]
    pub severity: Option<u8>,
    /// A number or a string.
    #[serde(default, deserialize_with = "lenient")]
    pub code: Option<Value>,
    #[serde(default, deserialize_with = "lenient")]
    pub source: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub message: String,
    #[serde(default, deserialize_with = "lenient")]
    pub tags: Vec<u8>,
}

impl Diagnostic {
    /// Its severity; a diagnostic without one is an error, as eglot's
    /// `eglot--flymake-diag-type` takes it.
    pub fn severity(&self) -> Severity {
        match self.severity {
            Some(2) => Severity::Warning,
            Some(3) => Severity::Information,
            Some(4) => Severity::Hint,
            _ => Severity::Error,
        }
    }

    /// The code as text.
    pub fn code_text(&self) -> Option<String> {
        match &self.code {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Number(n)) => Some(n.to_string()),
            _ => None,
        }
    }
}

/// Diagnostic tags.
pub const TAG_UNNECESSARY: u8 = 1;
pub const TAG_DEPRECATED: u8 = 2;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishDiagnosticsParams {
    pub uri: String,
    #[serde(default, deserialize_with = "lenient")]
    pub version: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub diagnostics: Vec<Diagnostic>,
}

/// Markup: `MarkupContent`, a `MarkedString` or a list of them, as hover
/// and documentation carry it. Returns the text and whether it is
/// Markdown.
pub fn markup_text(v: &Value) -> (String, bool) {
    match v {
        Value::String(s) => (s.clone(), true),
        Value::Array(a) => {
            let parts: Vec<String> = a
                .iter()
                .map(|x| markup_text(x).0)
                .filter(|s| !s.is_empty())
                .collect();
            (parts.join("\n"), true)
        }
        Value::Object(o) => {
            let value = o.get("value").and_then(Value::as_str).unwrap_or("");
            if let Some(lang) = o.get("language").and_then(Value::as_str) {
                // A deprecated MarkedString with a language, which eglot
                // shows as a fenced block.
                (format!("```{lang}\n{value}\n```"), true)
            } else {
                let md = o.get("kind").and_then(Value::as_str) != Some("plaintext");
                (value.to_string(), md)
            }
        }
        _ => (String::new(), false),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hover {
    #[serde(default, deserialize_with = "lenient")]
    pub contents: Value,
    #[serde(default, deserialize_with = "lenient")]
    pub range: Option<Range>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParameterInformation {
    /// A string, or `[start, end]` offsets in the signature's label.
    #[serde(default, deserialize_with = "lenient")]
    pub label: Value,
    #[serde(default, deserialize_with = "lenient")]
    pub documentation: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureInformation {
    #[serde(default, deserialize_with = "lenient")]
    pub label: String,
    #[serde(default, deserialize_with = "lenient")]
    pub documentation: Option<Value>,
    #[serde(default, deserialize_with = "lenient")]
    pub parameters: Vec<ParameterInformation>,
    #[serde(default, deserialize_with = "lenient")]
    pub active_parameter: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureHelp {
    #[serde(default, deserialize_with = "lenient")]
    pub signatures: Vec<SignatureInformation>,
    #[serde(default, deserialize_with = "lenient")]
    pub active_signature: Option<u32>,
    #[serde(default, deserialize_with = "lenient")]
    pub active_parameter: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentHighlight {
    #[serde(default, deserialize_with = "lenient")]
    pub range: Range,
    #[serde(default, deserialize_with = "lenient")]
    pub kind: Option<u8>,
}

/// A completion item's `textEdit`: a text edit, or an insert-replace one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionEdit {
    pub new_text: String,
    pub insert: Range,
    pub replace: Range,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionItem {
    #[serde(default, deserialize_with = "lenient")]
    pub label: String,
    #[serde(default, deserialize_with = "lenient")]
    pub kind: Option<u8>,
    #[serde(default, deserialize_with = "lenient")]
    pub detail: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub documentation: Option<Value>,
    #[serde(default, deserialize_with = "lenient")]
    pub sort_text: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub filter_text: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub insert_text: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub insert_text_format: Option<u8>,
    #[serde(default, deserialize_with = "lenient")]
    pub text_edit: Option<Value>,
    #[serde(default, deserialize_with = "lenient")]
    pub additional_text_edits: Option<Vec<TextEdit>>,
    #[serde(default, deserialize_with = "lenient")]
    pub label_details: Option<Value>,
    #[serde(default, deserialize_with = "lenient")]
    pub command: Option<Value>,
    #[serde(default, deserialize_with = "lenient")]
    pub data: Option<Value>,
}

impl CompletionItem {
    pub fn edit(&self) -> Option<CompletionEdit> {
        let te = self.text_edit.as_ref()?;
        let new_text = te.get("newText")?.as_str()?.to_string();
        let range = |k: &str| -> Option<Range> { serde_json::from_value(te.get(k)?.clone()).ok() };
        if let Some(r) = range("range") {
            return Some(CompletionEdit {
                new_text,
                insert: r,
                replace: r,
            });
        }
        Some(CompletionEdit {
            new_text,
            insert: range("insert")?,
            replace: range("replace")?,
        })
    }

    /// The text a completion item stands for in the buffer: its edit's
    /// text, its insert text, or its label.
    pub fn insert(&self) -> String {
        self.edit()
            .map(|e| e.new_text)
            .or_else(|| self.insert_text.clone())
            .unwrap_or_else(|| self.label.clone())
    }
}

/// A completion answer: a list of items or a `CompletionList`.
pub fn completion_items(v: &Value) -> Vec<CompletionItem> {
    let items = match v {
        Value::Array(_) => v.clone(),
        Value::Object(o) => o.get("items").cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    };
    match items {
        Value::Array(a) => a
            .into_iter()
            .filter_map(|x| serde_json::from_value(x).ok())
            .collect(),
        _ => Vec::new(),
    }
}

/// The names of completion item kinds, 1 to 25.
pub const COMPLETION_KINDS: [&str; 25] = [
    "text",
    "method",
    "function",
    "constructor",
    "field",
    "variable",
    "class",
    "interface",
    "module",
    "property",
    "unit",
    "value",
    "enum",
    "keyword",
    "snippet",
    "color",
    "file",
    "reference",
    "folder",
    "enum-member",
    "constant",
    "struct",
    "event",
    "operator",
    "type-parameter",
];

/// The names of symbol kinds, 1 to 26, as eglot's `eglot--symbol-kind-names`
/// spells them.
pub const SYMBOL_KINDS: [&str; 26] = [
    "File",
    "Module",
    "Namespace",
    "Package",
    "Class",
    "Method",
    "Property",
    "Field",
    "Constructor",
    "Enum",
    "Interface",
    "Function",
    "Variable",
    "Constant",
    "String",
    "Number",
    "Boolean",
    "Array",
    "Object",
    "Key",
    "Null",
    "EnumMember",
    "Struct",
    "Event",
    "Operator",
    "TypeParameter",
];

/// A kind's name from a 1-based table index.
pub fn kind_name(table: &[&'static str], kind: Option<u8>) -> Option<&'static str> {
    let k = kind? as usize;
    table.get(k.checked_sub(1)?).copied()
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentSymbol {
    #[serde(default, deserialize_with = "lenient")]
    pub name: String,
    #[serde(default, deserialize_with = "lenient")]
    pub detail: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub kind: Option<u8>,
    #[serde(default, deserialize_with = "lenient")]
    pub range: Range,
    #[serde(default, deserialize_with = "lenient")]
    pub selection_range: Option<Range>,
    #[serde(default, deserialize_with = "lenient")]
    pub children: Vec<DocumentSymbol>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolInformation {
    #[serde(default, deserialize_with = "lenient")]
    pub name: String,
    #[serde(default, deserialize_with = "lenient")]
    pub kind: Option<u8>,
    /// A location; a workspace symbol's may have no range.
    #[serde(default, deserialize_with = "lenient")]
    pub location: Value,
    #[serde(default, deserialize_with = "lenient")]
    pub container_name: Option<String>,
}

/// A document symbol answer: nested document symbols, or flat symbol
/// information, which this nests under nothing.
pub fn document_symbols(v: &Value) -> Vec<DocumentSymbol> {
    let Value::Array(a) = v else {
        return Vec::new();
    };
    a.iter()
        .filter_map(|x| {
            if x.get("location").is_some() {
                let si: SymbolInformation = serde_json::from_value(x.clone()).ok()?;
                let range: Range = si
                    .location
                    .get("range")
                    .cloned()
                    .and_then(|r| serde_json::from_value(r).ok())
                    .unwrap_or_default();
                Some(DocumentSymbol {
                    name: si.name,
                    detail: si.container_name,
                    kind: si.kind,
                    range,
                    selection_range: Some(range),
                    children: Vec::new(),
                })
            } else {
                serde_json::from_value(x.clone()).ok()
            }
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    #[serde(default, deserialize_with = "lenient")]
    pub title: String,
    #[serde(default, deserialize_with = "lenient")]
    pub command: String,
    #[serde(default, deserialize_with = "lenient")]
    pub arguments: Option<Vec<Value>>,
}

/// A code action, or a bare command, which counts as an action that
/// only runs it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeAction {
    pub title: String,
    pub kind: Option<String>,
    pub is_preferred: bool,
    pub edit: Option<WorkspaceEdit>,
    pub command: Option<Command>,
    /// Why the action can't run, if it can't.
    pub disabled: Option<String>,
    /// The action as the server sent it, for `codeAction/resolve`.
    pub raw: Value,
}

pub fn code_actions(v: &Value) -> Vec<CodeAction> {
    let Value::Array(a) = v else {
        return Vec::new();
    };
    a.iter()
        .filter_map(|x| {
            let title = x.get("title")?.as_str()?.to_string();
            if x.get("command").is_some_and(Value::is_string) {
                let c: Command = serde_json::from_value(x.clone()).ok()?;
                return Some(CodeAction {
                    title,
                    command: Some(c),
                    raw: x.clone(),
                    ..CodeAction::default()
                });
            }
            Some(CodeAction {
                title,
                kind: x.get("kind").and_then(Value::as_str).map(String::from),
                is_preferred: x.get("isPreferred").and_then(Value::as_bool) == Some(true),
                edit: x.get("edit").map(WorkspaceEdit::from_json),
                command: x
                    .get("command")
                    .cloned()
                    .and_then(|c| serde_json::from_value(c).ok()),
                disabled: x
                    .get("disabled")
                    .and_then(|d| d.get("reason"))
                    .and_then(Value::as_str)
                    .map(String::from),
                raw: x.clone(),
            })
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlayHint {
    #[serde(default, deserialize_with = "lenient")]
    pub position: Position,
    /// A string, or a list of label parts with `value`s.
    #[serde(default, deserialize_with = "lenient")]
    pub label: Value,
    #[serde(default, deserialize_with = "lenient")]
    pub kind: Option<u8>,
    #[serde(default, deserialize_with = "lenient")]
    pub padding_left: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub padding_right: bool,
}

impl InlayHint {
    /// The hint's text: its label, or its parts' values run together.
    pub fn text(&self) -> String {
        match &self.label {
            Value::String(s) => s.clone(),
            Value::Array(parts) => parts
                .iter()
                .filter_map(|p| p.get("value").and_then(Value::as_str))
                .collect(),
            _ => String::new(),
        }
    }
}

/// Inlay hint kinds.
pub const INLAY_TYPE: u8 = 1;
pub const INLAY_PARAMETER: u8 = 2;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowMessageParams {
    #[serde(rename = "type", default)]
    pub typ: u8,
    #[serde(default, deserialize_with = "lenient")]
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct MessageActionItem {
    #[serde(default, deserialize_with = "lenient")]
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowMessageRequestParams {
    #[serde(rename = "type", default)]
    pub typ: u8,
    #[serde(default, deserialize_with = "lenient")]
    pub message: String,
    #[serde(default, deserialize_with = "lenient")]
    pub actions: Vec<MessageActionItem>,
}

/// A `$/progress` notification's work-done value.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkDoneProgress {
    #[serde(default, deserialize_with = "lenient")]
    pub kind: String,
    #[serde(default, deserialize_with = "lenient")]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub message: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub percentage: Option<u32>,
}

/// Looks up a server capability by path, as eglot's `eglot-server-capable`
/// does: present and not false.
pub fn capable<'a>(caps: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut v = caps;
    for k in path {
        v = v.get(k)?;
    }
    match v {
        Value::Null | Value::Bool(false) => None,
        v => Some(v),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nulls_and_odd_values_are_defaults() {
        let p: PublishDiagnosticsParams = serde_json::from_value(serde_json::json!({
            "uri": "file:///a", "diagnostics": [
                {"range": {"start": {"line": 1, "character": 2}, "end": null},
                 "message": null, "tags": null, "severity": 0.0, "source": "s"},
                {"range": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 1}},
                 "message": "two", "severity": 1}]}))
        .unwrap();
        assert_eq!(p.diagnostics.len(), 2);
        assert_eq!(p.diagnostics[0].message, "");
        assert_eq!(p.diagnostics[0].severity, None);
        assert_eq!(p.diagnostics[0].source.as_deref(), Some("s"));
        assert_eq!(p.diagnostics[0].range.start.character, 2);
        assert_eq!(p.diagnostics[1].severity, Some(1));
        let syms = document_symbols(&serde_json::json!([
            {"name": "f", "kind": 12, "range": {"start": {"line": 0, "character": 0}, "end": {"line": 1, "character": 0}},
             "children": null}]));
        assert_eq!(syms.len(), 1);
    }
    use serde_json::json;

    #[test]
    fn reads_location_shapes() {
        let loc = json!({"uri": "file:///a", "range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 3}}});
        assert_eq!(locations(&loc).len(), 1);
        assert_eq!(locations(&json!([loc, loc])).len(), 2);
        assert_eq!(locations(&json!(null)), vec![]);
        let link = json!([{"targetUri": "file:///b", "targetRange": {"start": {"line": 0, "character": 0}, "end": {"line": 9, "character": 0}},
                           "targetSelectionRange": {"start": {"line": 3, "character": 4}, "end": {"line": 3, "character": 7}}}]);
        let l = locations(&link);
        assert_eq!(l[0].uri, "file:///b");
        assert_eq!(
            l[0].range.start,
            Position {
                line: 3,
                character: 4
            }
        );
    }

    #[test]
    fn reads_workspace_edits() {
        let we = WorkspaceEdit::from_json(
            &json!({"changes": {"file:///a": [{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}, "newText": "x"}]}}),
        );
        assert_eq!(we.changes.len(), 1);
        let we = WorkspaceEdit::from_json(&json!({"documentChanges": [
            {"textDocument": {"uri": "file:///a", "version": 3}, "edits": []},
            {"kind": "rename", "oldUri": "file:///a", "newUri": "file:///b", "options": {"overwrite": true}},
        ]}));
        assert!(matches!(
            we.changes[0],
            DocumentChange::Edit {
                version: Some(3),
                ..
            }
        ));
        assert!(matches!(
            we.changes[1],
            DocumentChange::Rename {
                overwrite: true,
                ..
            }
        ));
    }

    #[test]
    fn reads_markup_and_completions() {
        assert_eq!(
            markup_text(&json!({"kind": "plaintext", "value": "x"})),
            ("x".into(), false)
        );
        assert_eq!(
            markup_text(&json!([{"language": "go", "value": "f()"}, "doc"])).0,
            "```go\nf()\n```\ndoc"
        );
        let items = completion_items(
            &json!({"isIncomplete": false, "items": [{"label": "foo", "textEdit": {"insert": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}, "replace": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 3}}, "newText": "foo()"}}]}),
        );
        assert_eq!(items[0].insert(), "foo()");
        assert_eq!(items[0].edit().unwrap().replace.end.character, 3);
    }

    #[test]
    fn capabilities() {
        let caps = json!({"hoverProvider": true, "renameProvider": false, "textDocumentSync": {"change": 2}});
        assert!(capable(&caps, &["hoverProvider"]).is_some());
        assert!(capable(&caps, &["renameProvider"]).is_none());
        assert_eq!(
            capable(&caps, &["textDocumentSync", "change"]),
            Some(&json!(2))
        );
        assert!(capable(&caps, &["definitionProvider"]).is_none());
    }
}
