//! Language servers (design §27), against the scripted fake server
//! `noel-fake-lsp` (§27.12). The batch oracle's `lsp-*` cases check
//! noel against eglot itself. These headless tests check what those
//! can't see: what the server was sent, what the screen shows, what
//! depends on time, files changed outside noel, and noel's own config.

use std::time::Duration;

use noel_core::testing::Harness;
use noel_lsp::{Value, json};

const FAKE: &str = env!("CARGO_BIN_EXE_noel-fake-lsp");

/// A harness whose languages all use the fake server with `script`,
/// visiting `name` with `text`.
fn harness(script: Value, name: &str, text: &str) -> Harness {
    let h = Harness::new();
    let path = h.dir.path().join("script.json");
    std::fs::write(&path, script.to_string()).unwrap();
    let program = format!("(\"{FAKE}\" \"{}\")", path.display());
    h.set("eglot-server-program", &program).file(name, text)
}

/// Starts the server for the visited file and waits for it.
fn connect(h: &mut Harness) {
    h.type_keys("M-x eglot RET");
    sync(h);
}

fn sync(h: &mut Harness) {
    noel_core::lsp::sync_all(&mut h.ed, Duration::from_secs(10));
    h.ed.redisplay();
}

fn server(h: &Harness) -> noel_core::lsp::ServerId {
    *h.ed.lsp.servers.keys().next().expect("a server")
}

/// What the fake server holds for each document.
fn documents(h: &mut Harness) -> Value {
    let sid = server(h);
    noel_core::lsp::request(&mut h.ed, sid, "noel/documents", Value::Null).unwrap()
}

/// Everything the fake server has received.
fn received(h: &mut Harness) -> Vec<Value> {
    let sid = server(h);
    match noel_core::lsp::request(&mut h.ed, sid, "noel/received", Value::Null).unwrap() {
        Value::Array(a) => a,
        _ => vec![],
    }
}

fn methods(h: &mut Harness) -> Vec<String> {
    received(h)
        .iter()
        .filter_map(|m| m["method"].as_str().map(String::from))
        .collect()
}

fn uri(h: &Harness, name: &str) -> String {
    noel_lsp::path_to_uri(&h.dir.path().join(name))
}

const GO: &str = "package main\n\nfunc main() {\n\tfoo(\"é🦀\")\n}\n";

#[test]
fn connects_and_opens_the_buffer() {
    let mut h = harness(json!({}), "main.go", GO);
    connect(&mut h);
    let msg = h.message().unwrap_or_default();
    let nick = h
        .dir
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        msg,
        format!(
            "[eglot] Connected! Server ‘fake-lsp’ now managing ‘(go-ts-mode)’ buffers in project ‘{nick}’."
        )
    );
    let docs = documents(&mut h);
    let d = &docs[uri(&h, "main.go")];
    assert_eq!(d["languageId"], "go");
    assert_eq!(d["version"], 0);
    assert_eq!(d["text"], GO);
    let m = methods(&mut h);
    assert_eq!(
        &m[..4],
        [
            "initialize",
            "initialized",
            "workspace/didChangeConfiguration",
            "textDocument/didOpen"
        ]
    );
    // The mode line has eglot's part and flymake's, waiting.
    let screen = h.screen();
    assert!(
        screen.contains("(Go Flymake:Wait[0 0] ElDoc)  [eglot:noel"),
        "{screen}"
    );
    // Flymake's margin takes the first column.
    assert!(screen.starts_with(" package main\n"), "{screen}");
}

#[test]
fn script_and_template_documents() {
    let page = "<?php echo 1; ?>\n<section><style>p { color: red }</style>\n<script>let n = <?= $count ?>;</script></section>\n";
    for (name, text, id) in [
        ("default.nix", "{ x = 1; }", "nix"),
        ("main.dart", "void main() {}", "dart"),
        ("Main.scala", "object Main {}", "scala"),
        ("Gemfile", "gem 'rake'\n", "ruby"),
        ("page.php", page, "php"),
        ("mix.exs", "defmodule App do\nend\n", "elixir"),
        ("page.html.heex", "<p>{@message}</p>\n", "heex"),
        ("index.html.erb", "<p><%= name %></p>", "erb"),
        ("App.vue", "<template>{{ name }}</template>", "vue"),
        ("App.svelte", "<p>{name}</p>", "svelte"),
    ] {
        let mut h = harness(json!({}), name, text);
        connect(&mut h);
        let docs = documents(&mut h);
        let d = &docs[uri(&h, name)];
        assert_eq!(d["languageId"], id, "{name}");
        assert_eq!(d["text"], text, "{name}");
        if id == "php" {
            // The mode line switches with point, but the server gets
            // a single document, including the PHP inside the script.
            for (token, mode) in [
                ("echo", "PHP"),
                ("section", "PHP+HTML"),
                ("color", "PHP+HTML+CSS"),
                ("let", "PHP+HTML+JS"),
                ("$count", "PHP"),
            ] {
                assert_eq!(h.ed.cur().mode_name_at(text.find(token).unwrap()), mode);
            }
        }
    }
}

#[test]
fn edits_reach_the_server_in_each_encoding() {
    for enc in [None, Some("utf-8"), Some("utf-32")] {
        let script = match enc {
            Some(e) => json!({"encoding": e}),
            None => json!({}),
        };
        let mut h = harness(script, "main.go", GO);
        connect(&mut h);
        // Edits after multibyte text, and edits an earlier one inserted.
        h.type_keys("C-n C-n C-n C-e C-b C-b x y z C-b C-d M-< a b RET");
        h.type_keys("C-x h C-w q");
        h.type_keys("C-/ C-/");
        sync(&mut h);
        let docs = documents(&mut h);
        assert_eq!(docs[uri(&h, "main.go")]["text"], h.text(), "{enc:?}");
        let v = docs[uri(&h, "main.go")]["version"].as_i64().unwrap();
        assert!(v > 0);
    }
}

#[test]
fn changes_wait_for_idleness() {
    let mut h = harness(json!({}), "main.go", GO);
    connect(&mut h);
    h.type_keys("a");
    // Nothing goes out until eglot-send-changes-idle-time passes...
    let sid = server(&h);
    let before = methods(&mut h)
        .iter()
        .filter(|m| *m == "textDocument/didChange")
        .count();
    // ...or a request goes (the documents request above flushed them).
    let _ = sid;
    assert_eq!(before, 1);
    assert_eq!(documents(&mut h)[uri(&h, "main.go")]["text"], h.text());
}

fn range(l0: u32, c0: u32, l1: u32, c1: u32) -> Value {
    json!({"start": {"line": l0, "character": c0}, "end": {"line": l1, "character": c1}})
}

/// The current buffer's line and column, 1-based line and 0-based
/// column, as the mode line shows them.
fn line_col(h: &Harness) -> (usize, usize) {
    let t = &h.ed.cur().text;
    let pt = h.point();
    (t.line_of(pt) + 1, pt - t.bol(pt))
}

#[test]
fn finds_a_definition_and_goes_back() {
    let script = json!({
        "capabilities": {"definitionProvider": true},
        "responses": {"textDocument/definition": {"uri": "${uri}", "range": range(2, 5, 2, 9)}},
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    h.type_keys("C-n C-n C-n C-f C-f M-.");
    assert_eq!(line_col(&h), (3, 5));
    // The definition is highlighted until the next command.
    assert!(h.ed.next_error_highlight.is_some());
    h.type_keys("M-,");
    assert_eq!(line_col(&h), (4, 2));
    h.type_keys("C-M-,");
    assert_eq!(line_col(&h), (3, 5));
    h.type_keys("C-M-,");
    assert_eq!(h.message().as_deref(), Some("At end of xref history"));
    h.type_keys("M-, M-,");
    assert_eq!(h.message().as_deref(), Some("At start of xref history"));
}

// The oracle manages only the first file. Exercise a Markdown buffer
// sharing its project with a managed Go file and inspect the temporary
// document, which neither oracle records.
#[test]
fn fenced_definition_uses_the_language_server_and_returns_to_markdown() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "lsp_fenced_definition");
    let script = json!({
        "capabilities": {"definitionProvider": true},
        "responses": {"textDocument/definition": {"uri": "${uri}", "range": range(1, 5, 1, 8)}},
    });
    let block = "package main\nfunc foo() {}\nfunc bar() { /*🦀*/ foo() }\n";
    let md = format!("# Example\n\n```go\n{block}```\n");
    let mut h = harness(script, "main.go", GO).file("example.md", &md);
    connect(&mut h);
    h.type_keys("C-x C-f example.md RET");
    let from = md.rfind("foo").unwrap();
    h.ed.set_point(from);
    h.type_keys("M-.");
    assert_eq!(h.ed.cur().name, "example.md");
    assert_eq!(h.point(), md.find("foo").unwrap(), "{:?}", h.message());
    h.type_keys("M-,");
    assert_eq!(h.point(), from);
    let log = received(&mut h);
    let i = log
        .iter()
        .position(|m| m["method"] == "textDocument/definition")
        .unwrap();
    let doc = &log[i - 1]["params"]["textDocument"];
    assert_eq!(doc["languageId"], "go");
    assert_eq!(doc["text"], block);
    assert_eq!(
        log[i]["params"]["position"],
        json!({"line":2,"character":20})
    );
    assert_eq!(log[i + 1]["method"], "textDocument/didClose");
    assert_eq!(log[i + 1]["params"]["textDocument"]["uri"], doc["uri"]);
    assert_eq!(documents(&mut h).as_object().unwrap().len(), 1);
}

// The batch oracle manages only one file. This lookup needs a managed
// Go file and a separate Markdown host with two fences in the same project.
#[test]
fn fenced_definitions_mix_markdown_and_project_locations() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "lsp_fenced_project_locations");
    let script = json!({
        "capabilities": {"definitionProvider": true},
        "responses": {"textDocument/definition": [
            {"uri": "${uri}", "range": range(1, 5, 1, 10)},
            {"uri": "${file:main.go}", "range": range(2, 5, 2, 10)}
        ]},
    });
    let block = "package main\nfunc greet() {}\nfunc run() { /*🦀*/ greet() }\n";
    let md = format!("# Calls\n\n```go\ngreet()\n```\n\n```go\n{block}```\n");
    let source = "package main\n\nfunc greet() { println(\"Hi\") }\n";
    let mut h = harness(script, "main.go", source).file("guide.md", &md);
    connect(&mut h);
    h.type_keys("C-x C-f guide.md RET M-> C-r greet RET");
    let call = md.rfind("greet").unwrap();
    assert_eq!(h.point(), call);
    h.type_keys("M-.");
    assert_eq!(h.ed.cur().name, "*xref*", "{:?}", h.message());
    // The temporary document's line 2 is line 9 in the host.
    assert!(
        h.text().contains("guide.md\n9:func greet() {}"),
        "{}",
        h.text()
    );
    assert!(h.text().contains("main.go\n3:func greet()"));
    assert!(!h.text().contains("noel-block-"));
    h.type_keys("N RET");
    assert_eq!(h.ed.cur().name, "main.go");
    assert_eq!(h.point(), source.find("greet").unwrap());
    h.type_keys("M-,");
    assert_eq!(h.ed.cur().name, "guide.md");
    assert_eq!(h.point(), call);
    let log = received(&mut h);
    let definition = log
        .iter()
        .find(|m| m["method"] == "textDocument/definition")
        .unwrap();
    let document = &definition["params"]["textDocument"]["uri"];
    let open = log
        .iter()
        .find(|m| {
            m["method"] == "textDocument/didOpen" && m["params"]["textDocument"]["uri"] == *document
        })
        .unwrap();
    assert_eq!(open["params"]["textDocument"]["text"], block);
    assert_eq!(
        definition["params"]["position"],
        json!({"line":2, "character":20})
    );
    assert_eq!(documents(&mut h).as_object().unwrap().len(), 1);
}

#[test]
fn says_when_nothing_is_found() {
    let script = json!({"capabilities": {"definitionProvider": true, "referencesProvider": true}});
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    h.type_keys("C-n C-n C-n C-f M-.");
    assert_eq!(
        h.message().as_deref(),
        Some("No definitions found for: foo")
    );
    h.type_keys("M-?");
    assert_eq!(h.message().as_deref(), Some("No references found for: foo"));
    // Without a server, there is no backend at all.
    h.type_keys("M-x eglot-shutdown RET");
    sync(&mut h);
    h.type_keys("M-.");
    assert_eq!(
        h.message().as_deref(),
        Some("No xref backend here (start one with M-x eglot)")
    );
}

#[test]
fn lists_references_in_xref() {
    let script = json!({
        "capabilities": {"referencesProvider": true},
        "responses": {"textDocument/references": [
            {"uri": "${uri}", "range": range(3, 1, 3, 4)},
            {"uri": "${file:other.go}", "range": range(0, 0, 0, 7)},
            {"uri": "${uri}", "range": range(2, 5, 2, 9)},
        ]},
    });
    let h = harness(script, "main.go", GO).file("other.go", "package main\n");
    // A Git repository, so xref names files relative to its root.
    std::fs::create_dir(h.dir.path().join(".git")).unwrap();
    let mut h = h;
    connect(&mut h);
    h.type_keys("C-n C-n C-n C-f M-?");
    assert_eq!(h.ed.cur().name, "*xref*");
    assert_eq!(
        h.text(),
        "main.go\n4:\tfoo(\"é🦀\")\n3:func main() {\nother.go\n1:package main\n"
    );
    assert!(h.screen().contains("(Xref [3])"), "{}", h.screen());
    // Point starts at the top: n shows the first; RET goes there.
    h.type_keys("n RET");
    assert_eq!(h.ed.cur().name, "main.go");
    assert_eq!(line_col(&h), (4, 1));
    // next-error walks the list from the item point is on there.
    h.type_keys("M-g n");
    assert_eq!(line_col(&h), (3, 5));
    assert_eq!(h.message().as_deref(), Some("Next locus from *xref*"));
    h.type_keys("M-g n");
    assert_eq!(h.ed.cur().name, "other.go");
}

/// A script that reports one error and one warning after each open and
/// change.
fn diagnostics_script() -> Value {
    let publish = json!({"method": "textDocument/publishDiagnostics", "params": {
    "uri": "${uri}", "version": "${version}", "diagnostics": [
        {"range": range(3, 1, 3, 4), "severity": 1, "source": "fake", "code": "E1",
         "message": "undefined: foo\nsecond line"},
        {"range": range(2, 5, 2, 9), "severity": 2, "message": "shadows"},
    ]}});
    json!({
        "after": {"textDocument/didOpen": [publish], "textDocument/didChange": [publish]},
    })
}

#[test]
fn shows_and_walks_diagnostics() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "lsp_wrap_diagnostics");
    let mut h = harness(diagnostics_script(), "main.go", GO);
    connect(&mut h);
    let screen = h.screen();
    assert!(screen.contains("(Go Flymake[1 1] ElDoc)"), "{screen}");
    let lines: Vec<&str> = screen.lines().collect();
    assert_eq!(lines[2], "!func main() {");
    assert_eq!(lines[3], "‼        foo(\"é🦀\")");
    h.type_keys("M-x flymake-goto-next-error RET");
    assert_eq!(line_col(&h), (3, 5));
    assert_eq!(h.message().as_deref(), Some("  shadows"));
    h.type_keys("M-x flymake-goto-next-error RET");
    assert_eq!(line_col(&h), (4, 1));
    assert_eq!(h.message().as_deref(), Some("fake [E1]: undefined: foo"));
    // It wraps around.
    h.type_keys("M-x flymake-goto-next-error RET");
    assert_eq!(line_col(&h), (3, 5));
    // A prefix argument skips notes, and there are none to skip here.
    h.type_keys("C-u M-x flymake-goto-prev-error RET");
    assert_eq!(line_col(&h), (4, 1));
}

#[test]
fn diagnostics_move_with_edits_and_drop_old_versions() {
    let mut h = harness(diagnostics_script(), "main.go", GO);
    connect(&mut h);
    // A line inserted above moves them down before the server answers.
    h.type_keys("M-< RET");
    let cur = h.ed.current;
    let d = noel_core::lsp::flymake::diagnostics(&mut h.ed, cur);
    let t = &h.ed.cur().text;
    assert_eq!(t.line_of(d[0].range.start), 3);
    sync(&mut h);
    let cur = h.ed.current;
    let d = noel_core::lsp::flymake::diagnostics(&mut h.ed, cur);
    // The server's new report, for the version it was told of, takes
    // their place: it doesn't know of the new line, so they move up.
    let t = &h.ed.cur().text;
    assert_eq!(t.line_of(d[0].range.start), 2);
}

#[test]
fn lists_diagnostics_and_reaches_them_with_next_error() {
    let mut h = harness(diagnostics_script(), "main.go", GO);
    connect(&mut h);
    h.type_keys("M-x flymake-show-buffer-diagnostics RET");
    let lb =
        h.ed.find_buffer("*Flymake diagnostics for `main.go'*")
            .expect("a listing");
    // flymake's columns; the batch oracle can't see the header line.
    assert_eq!(
        h.ed.buf(lb).contents(),
        "   3   5 warning -      -    shadows\n   4   1 error   fake   E1   undefined: foo\n"
    );
    assert_eq!(
        h.ed.buf(lb).header_line.as_deref(),
        Some("Line Col Type    Origin Code Message")
    );
    h.type_keys("M-g n");
    assert_eq!(h.ed.cur().name, "main.go");
    assert_eq!(line_col(&h), (3, 5));
    h.type_keys("M-g n");
    assert_eq!(line_col(&h), (4, 1));
}

#[test]
fn eldoc_retries_an_invalidated_hover_once_and_finishes_on_signature_error() {
    let script = json!({
        "capabilities": {"hoverProvider": true, "signatureHelpProvider": {}},
        "responses": {
            "textDocument/hover": {"$seq": [
                {"$error": {"code": -32801, "message": "Content modified"}},
                {"contents": "func foo(s string)"}
            ]},
            "textDocument/signatureHelp": {"$error": {"code": -32801, "message": "Content modified"}}
        },
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    h.type_keys("C-n C-n C-n C-f M-x eldoc RET");
    sync(&mut h);
    sync(&mut h);
    let sent = methods(&mut h);
    for method in ["textDocument/hover", "textDocument/signatureHelp"] {
        assert_eq!(sent.iter().filter(|s| *s == method).count(), 2);
    }
    let b = h.ed.find_buffer("*eldoc*").expect("hover documentation");
    assert_eq!(h.ed.buf(b).contents(), "func foo(s string)");
}

#[test]
fn eldoc_shows_hover_and_signature() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "lsp_eldoc_hover_and_signature");
    let script = json!({
        "capabilities": {"hoverProvider": true, "signatureHelpProvider": {"triggerCharacters": ["("]},
                         "documentHighlightProvider": true},
        "responses": {
            "textDocument/hover": {"contents": {"kind": "markdown", "value": "func foo(s string)\n\nfoo does it."}},
            "textDocument/signatureHelp": {"signatures": [{"label": "foo(s string)", "parameters": [{"label": "s string"}]}]},
            "textDocument/documentHighlight": [{"range": range(3, 1, 3, 4)}],
        },
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    h.type_keys("C-n C-n C-n C-f");
    noel_core::lsp::eldoc::idle(&mut h.ed);
    sync(&mut h);
    assert_eq!(
        h.message().as_deref(),
        Some("foo(s string)\nfunc foo(s string)")
    );
    // The symbol's occurrences are highlighted.
    assert_eq!(
        noel_core::lsp::eldoc::highlights(&h.ed, h.ed.current).len(),
        1
    );
    // Both commands display the full text without selecting the help window.
    let main = h.ed.current;
    h.type_keys("M-x eldoc-doc-buffer RET");
    assert_eq!(h.ed.current, main);
    let b = h.ed.find_buffer("*eldoc*").expect("*eldoc*");
    assert_eq!(
        h.ed.buf(b).contents(),
        "foo(s string)\n\n\nfunc foo(s string)\n\nfoo does it."
    );
    assert!(h.ed.buf(b).text.is_read_only());
    h.type_keys("C-x 1 C-h .");
    assert_eq!(h.ed.current, main);
    assert_eq!(h.ed.tree.leaves().len(), 2);
    assert!(h.ed.tree.leaves().iter().any(|&w| h.ed.win(w).buffer == b));
}

#[test]
fn completes_at_point() {
    let script = json!({
        "capabilities": {"completionProvider": {}},
        "responses": {"textDocument/completion": {"isIncomplete": false, "items": [
            {"label": "fooBar", "kind": 3, "detail": "func()"},
            {"label": "fooBaz", "kind": 6},
            {"label": "other"},
        ]}},
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    // `fb` matches two by eglot's flex style: they are listed.
    h.type_keys("C-n C-n C-n C-e RET f B C-M-i");
    let cb = h.ed.find_buffer("*Completions*").expect("*Completions*");
    let text = h.ed.buf(cb).contents();
    assert!(text.contains("fooBar func()"), "{text}");
    assert!(text.contains("fooBaz Variable"), "{text}");
    assert!(!text.contains("other"), "{text}");
    // M-<down> selects one, RET takes it.
    h.type_keys("M-<down> M-<down> RET");
    assert!(h.text().contains("\n\tfooBaz\n}"), "{}", h.text());
    // A unique one is inserted at once.
    h.type_keys("RET o t C-M-i");
    assert!(h.text().contains("\n\tfooBaz\n\tother\n}"), "{}", h.text());
    sync(&mut h);
    assert_eq!(documents(&mut h)[uri(&h, "main.go")]["text"], h.text());
}

#[test]
fn completion_applies_text_edits() {
    let script = json!({
        "capabilities": {"completionProvider": {}},
        "responses": {"textDocument/completion": [
            {"label": "Println", "filterText": "foo", "textEdit": {"range": range(3, 1, 3, 4), "newText": "fmt.Println"},
             "additionalTextEdits": [{"range": range(1, 0, 1, 0), "newText": "import \"fmt\"\n"}]},
        ]},
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    h.type_keys("C-n C-n C-n C-f C-f C-f C-f C-M-i");
    assert_eq!(
        h.text(),
        "package main\nimport \"fmt\"\n\nfunc main() {\n\tfmt.Println(\"é🦀\")\n}\n"
    );
}

#[test]
fn renames_across_files() {
    let script = json!({
        "capabilities": {"renameProvider": true},
        "responses": {"textDocument/rename": {"changes": {
            "${uri}": [{"range": range(3, 1, 3, 4), "newText": "bar"}],
        }}},
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    h.type_keys("C-n C-n C-n C-f M-x refactor-rename RET bar RET");
    assert_eq!(h.message().as_deref(), Some("Refactoring applied"));
    assert_eq!(h.text(), GO.replace("foo", "bar"));
    // One undo takes it back.
    h.type_keys("C-/");
    assert_eq!(h.text(), GO);
}

// A batch snapshot sees only the final selected buffer and one managed
// document. Check both documents and each file between undo and save.
#[test]
fn session_dev_retry_workspace_fix() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "session_dev_retry_workspace_fix");
    let caller = "package main\n\nfunc main() {\n\tprintln(seconds(2))\n}\n";
    let helper = "package main\n\nfunc seconds(minutes int) int {\n\treturn minutes * 60\n}\n";
    let script = json!({
        "capabilities": {"codeActionProvider": true, "definitionProvider": true},
        "after": {"textDocument/didOpen": [
            {"method": "textDocument/publishDiagnostics", "params": {
                "uri": "${file:main.go}", "diagnostics": [
                    {"range": range(3, 9, 3, 16), "severity": 2, "message": "Ambiguous units"}
                ]
            }}
        ]},
        "responses": {
            "textDocument/definition": {"uri": "${file:units.go}", "range": range(2, 5, 2, 12)},
            "textDocument/codeAction": [{
                "title": "Make conversion explicit", "kind": "quickfix",
                "edit": {"documentChanges": [
                    {"textDocument": {"uri": "${uri}", "version": null},
                     "edits": [{"range": range(3, 9, 3, 16), "newText": "minutesToSeconds"}]},
                    {"textDocument": {"uri": "${file:units.go}", "version": null},
                     "edits": [{"range": range(2, 5, 2, 12), "newText": "minutesToSeconds"}]}
                ]}
            }]
        }
    });
    let mut h = harness(script, "main.go", caller)
        .file("units.go", helper)
        .set("eglot-ensure", "t");
    let main = h.ed.current;
    let main_path = h.dir.path().join("main.go");
    let units_path = h.dir.path().join("units.go");
    connect(&mut h);

    // Preview the diagnostic, change the example argument and inspect
    // its definition with the helper protected against accidental edits.
    h.type_keys("M-x flymake-show-buffer-diagnostics RET C-x o SPC");
    assert!(h.text().contains("Ambiguous units"));
    h.type_keys("C-x o C-x 1");
    let call = caller.find("seconds").unwrap();
    assert_eq!(h.ed.current, main);
    assert_eq!(h.point(), call);
    h.type_keys("C-e C-b C-b DEL 5 C-a C-s seconds RET M-b M-.");
    let units = h.ed.current;
    assert_eq!(h.ed.cur().name, "units.go");
    assert_eq!(h.point(), helper.find("seconds").unwrap());
    h.type_keys("C-x C-q M-,");
    assert_eq!(h.ed.current, main);
    assert_eq!(h.point(), call);
    let revised = caller.replace("(2)", "(5)");
    assert_eq!(h.text(), revised);

    // Rejecting the second document must leave the first edit unapplied.
    h.type_keys("M-x refactor-quickfix RET");
    assert!(h.message().unwrap().contains("read-only"));
    assert_eq!(h.text(), revised);
    assert_eq!(h.point(), call);
    assert_eq!(h.ed.buf(units).contents(), helper);
    assert!(!h.ed.buf(units).is_modified());
    sync(&mut h);
    let docs = documents(&mut h);
    assert_eq!(docs[uri(&h, "main.go")]["text"], revised);
    assert_eq!(docs[uri(&h, "units.go")]["text"], helper);

    h.type_keys("C-M-, C-x C-q M-, M-x refactor-quickfix RET");
    let fixed = revised.replace("seconds", "minutesToSeconds");
    let renamed = helper.replace("seconds", "minutesToSeconds");
    assert_eq!(h.text(), fixed);
    assert_eq!(h.ed.buf(units).contents(), renamed);
    assert!(h.ed.cur().is_modified());
    assert!(h.ed.buf(units).is_modified());
    sync(&mut h);
    let docs = documents(&mut h);
    assert_eq!(docs[uri(&h, "main.go")]["text"], fixed);
    assert_eq!(docs[uri(&h, "units.go")]["text"], renamed);

    // Each buffer has independent undo and save boundaries.
    h.type_keys("C-/");
    assert_eq!(h.text(), revised);
    assert_eq!(h.ed.buf(units).contents(), renamed);
    assert_eq!(std::fs::read_to_string(&main_path).unwrap(), caller);
    h.type_keys("C-? C-x C-s C-x b units.go RET C-/");
    assert_eq!(h.text(), helper);
    assert!(!h.ed.cur().is_modified());
    assert_eq!(std::fs::read_to_string(&main_path).unwrap(), fixed);
    assert_eq!(std::fs::read_to_string(&units_path).unwrap(), helper);
    h.type_keys("C-? M-< C-s minutesToSeconds RET C-a C-o // SPC Convert SPC minutes . C-x C-s");
    let documented = renamed.replace("func ", "// Convert minutes.\nfunc ");
    assert_eq!(std::fs::read_to_string(&units_path).unwrap(), documented);
    h.type_keys("C-x b main.go RET");
    assert_eq!(h.text(), fixed);
    assert!(!h.ed.cur().is_modified());
    sync(&mut h);
    let docs = documents(&mut h);
    assert_eq!(docs[uri(&h, "main.go")]["text"], fixed);
    assert_eq!(docs[uri(&h, "units.go")]["text"], documented);
}

#[test]
fn renaming_unvisited_files_asks_first() {
    let script = json!({
        "capabilities": {"renameProvider": true},
        "responses": {"textDocument/rename": {"documentChanges": [
            {"textDocument": {"uri": "${uri}", "version": 0}, "edits": [{"range": range(3, 1, 3, 4), "newText": "bar"}]},
            {"textDocument": {"uri": "${file:other.go}", "version": null}, "edits": [{"range": range(0, 0, 0, 0), "newText": "// bar\n"}]},
        ]}},
    });
    let mut h = harness(script, "main.go", GO);
    std::fs::write(h.dir.path().join("other.go"), "package main\n").unwrap();
    connect(&mut h);
    h.type_keys("C-n C-n C-n C-f M-x refactor-rename RET bar RET n");
    assert_eq!(h.text(), GO);
    h.type_keys("M-x refactor-rename RET bar RET y");
    assert_eq!(h.message().as_deref(), Some("Refactoring applied"));
    let ob = h.ed.find_buffer("other.go").expect("other.go visited");
    assert_eq!(h.ed.buf(ob).contents(), "// bar\npackage main\n");
    assert!(h.ed.buf(ob).is_modified());
}

#[test]
fn workspace_edits_use_the_sending_servers_encoding_in_unmanaged_files() {
    // The batch oracle doesn't record the contents of other modified buffers.
    for (encoding, start) in [("utf-8", 6), ("utf-32", 2), ("utf-16", 3)] {
        let script = json!({
            "encoding": encoding,
            "capabilities": {"renameProvider": true},
            "responses": {"textDocument/rename": {"changes": {
                "${file:notes.txt}": [{"range": range(0, start, 0, start + 3), "newText": "bar"}]
            }}},
        });
        let mut h = harness(script, "main.go", GO).file("notes.txt", "é🦀foo!\n");
        connect(&mut h);
        h.type_keys("C-n C-n C-n C-f M-x refactor-rename RET bar RET y");
        let other = h.ed.buf(h.ed.find_buffer("notes.txt").unwrap());
        assert!(other.lsp.is_none());
        assert_eq!(other.contents(), "é🦀bar!\n", "{encoding}");
    }
}

#[test]
fn declining_a_code_action_also_declines_its_command() {
    // Only the fake server's request log shows whether the command ran.
    let script = json!({
        "capabilities": {"codeActionProvider": true, "executeCommandProvider": {"commands": ["finish"]}},
        "responses": {"textDocument/codeAction": [{
            "title": "Edit and finish",
            "edit": {"changes": {"${file:other.go}": [
                {"range": range(0, 0, 0, 0), "newText": "// edited\n"}
            ]}},
            "command": {"title": "Finish", "command": "finish"}
        }]},
    });
    let mut h = harness(script, "main.go", GO).file("other.go", "package main\n");
    connect(&mut h);
    h.type_keys("M-x refactor RET n");
    assert!(h.ed.find_buffer("other.go").is_none());
    assert!(
        !methods(&mut h)
            .iter()
            .any(|m| m == "workspace/executeCommand")
    );
    h.type_keys("M-x refactor RET y");
    assert!(
        methods(&mut h)
            .iter()
            .any(|m| m == "workspace/executeCommand")
    );
}

#[test]
fn deleting_a_file_through_a_refactoring_protects_unsaved_edits() {
    // The oracle can't inspect another buffer's unsaved edits or recovery copy.
    let script = json!({
        "capabilities": {"codeActionProvider": true},
        "responses": {"textDocument/codeAction": [{
            "title": "Delete file",
            "edit": {"documentChanges": [
                {"textDocument": {"uri": "${uri}", "version": null},
                 "edits": [{"range": range(0, 0, 0, 0), "newText": "// changed\n"}]},
                {"kind": "delete", "uri": "${file:other.go}"}
            ]}
        }]},
    });
    let mut h = harness(script, "main.go", GO).file("other.go", "package main\n");
    connect(&mut h);
    h.type_keys("C-x C-f other.go RET x C-x b main.go RET M-x refactor RET y");
    assert_eq!(h.text(), GO);
    assert_eq!(
        h.message().as_deref(),
        Some("Buffer other.go has unsaved changes")
    );
    assert!(h.dir.path().join("other.go").exists());
    let other = h.ed.buf(h.ed.find_buffer("other.go").unwrap());
    assert_eq!(other.contents(), "xpackage main\n");
    assert!(other.is_modified());
    h.type_keys("C-x b other.go RET C-x C-s C-x b main.go RET M-x refactor RET y");
    assert!(!h.dir.path().join("other.go").exists());
    assert!(h.ed.find_buffer("other.go").is_none());
    assert_eq!(h.text(), format!("// changed\n{GO}"));
}

#[test]
fn runs_code_actions() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "lsp_code_actions");
    let fix = json!({"title": "Add import", "kind": "quickfix", "isPreferred": true,
                     "edit": {"changes": {"${uri}": [{"range": range(1, 0, 1, 0), "newText": "import \"x\"\n"}]}}});
    let inline = json!({"title": "Inline", "kind": "refactor.inline",
                       "edit": {"changes": {"${uri}": [{"range": range(4, 1, 4, 11), "newText": "bar()"}]}}});
    let other = json!({"title": "Extract", "kind": "refactor.extract",
                       "command": {"title": "Extract", "command": "extract", "arguments": [1]}});
    let script = json!({
        "capabilities": {"codeActionProvider": true, "executeCommandProvider": {"commands": ["extract"]}},
        "responses": {"textDocument/codeAction": [fix, other, inline]},
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    // A choice of actions, the preferred one the default.
    h.type_keys("C-n C-n C-n C-f M-x refactor RET RET");
    assert!(
        h.text().starts_with("package main\nimport \"x\"\n"),
        "{}",
        h.text()
    );
    // The kind command picks only its kind: the command runs.
    h.type_keys("M-x refactor-extract RET");
    let r = received(&mut h);
    let ex = r
        .iter()
        .find(|m| m["method"] == "workspace/executeCommand")
        .expect("executeCommand");
    assert_eq!(
        ex["params"],
        json!({"command": "extract", "arguments": [1]})
    );
    h.type_keys("M-x refactor-inline RET");
    assert!(h.text().contains("\tbar()\n"), "{}", h.text());
}

// Batch snapshots cannot inspect the UTF-16 ranges sent to the server
// or the documents it holds between two refactorings.
#[test]
fn extract_then_inline_tracks_server_positions() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "lsp_extract_then_inline");
    let source = "package main\nfunc run() { println(\"🦀\", 2+3) }\n";
    let extracted = "package main\nfunc run() { sum := 2+3; println(\"🦀\", sum) }\n";
    let script = json!({
        "capabilities": {"codeActionProvider": true},
        "responses": {"textDocument/codeAction": {"$seq": [
            [{"title": "Extract sum", "kind": "refactor.extract.variable",
              "edit": {"changes": {"${uri}": [
                {"range": range(1, 13, 1, 13), "newText": "sum := 2+3; "},
                {"range": range(1, 27, 1, 30), "newText": "sum"}
              ]}}}],
            [{"title": "Inline sum", "kind": "refactor.inline.variable",
              "edit": {"changes": {"${uri}": [
                {"range": range(1, 13, 1, 25), "newText": ""},
                {"range": range(1, 39, 1, 42), "newText": "2+3"}
              ]}}}]
        ]}},
    });
    let mut h = harness(script, "main.go", source);
    connect(&mut h);
    let file = uri(&h, "main.go");
    h.type_keys("C-s 2+3 RET M-3 C-b C-SPC M-3 C-f M-x refactor-extract RET");
    assert_eq!(h.text(), extracted);
    assert_eq!(h.point(), extracted.rfind("sum").unwrap() + 3);
    sync(&mut h);
    assert_eq!(documents(&mut h)[&file]["text"], extracted);
    h.type_keys("C-b M-x refactor-inline RET");
    assert_eq!(h.text(), source);
    let requests: Vec<_> = received(&mut h)
        .into_iter()
        .filter(|m| m["method"] == "textDocument/codeAction")
        .map(|m| m["params"].clone())
        .collect();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0]["context"]["only"], json!(["refactor.extract"]));
    assert_eq!(requests[0]["range"], range(1, 27, 1, 30));
    assert_eq!(requests[1]["context"]["only"], json!(["refactor.inline"]));
    assert_eq!(requests[1]["range"], range(1, 39, 1, 42));
    h.type_keys("C-/");
    assert_eq!(h.text(), extracted);
    h.type_keys("C-/");
    assert_eq!(h.text(), source);
    assert!(!h.ed.cur().is_modified());
    sync(&mut h);
    assert_eq!(documents(&mut h)[&file]["text"], source);
}

#[test]
fn formats_the_buffer() {
    let script = json!({
        "capabilities": {"documentFormattingProvider": true},
        "responses": {"textDocument/formatting": [{"range": range(3, 0, 3, 1), "newText": "    "}]},
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    h.type_keys("M-x eglot-format-buffer RET");
    assert_eq!(h.text(), GO.replace("\tfoo", "    foo"));
    assert_eq!(
        h.message().as_deref(),
        Some("Applying 1 edits to `main.go'...done")
    );
    let r = received(&mut h);
    let f = r
        .iter()
        .find(|m| m["method"] == "textDocument/formatting")
        .unwrap();
    assert_eq!(
        f["params"]["options"],
        json!({"tabSize": 8, "insertSpaces": false,
        "insertFinalNewline": true, "trimFinalNewlines": false})
    );
}

#[test]
fn shuts_down_and_reconnects() {
    let mut h = harness(json!({}), "main.go", GO);
    connect(&mut h);
    h.type_keys("M-x eglot-shutdown RET");
    assert!(h.ed.lsp.servers.is_empty());
    assert!(h.ed.cur().lsp.is_none());
    // eglot asks, then jsonrpc's sentinel reports the exit; the events
    // buffer goes.
    assert_eq!(
        h.message().as_deref(),
        Some("[jsonrpc] Server exited with status 0")
    );
    let logged = h.ed.buf(h.ed.messages).contents();
    assert!(
        logged.contains("[eglot] Asking EGLOT (noel-test-")
            && logged.contains("/(go-ts-mode)) politely to terminate"),
        "{logged}"
    );
    assert!(
        !h.ed
            .buffer_list
            .iter()
            .any(|&b| h.ed.buf(b).name.starts_with("*EGLOT"))
    );
    connect(&mut h);
    h.type_keys("M-x eglot-reconnect RET");
    sync(&mut h);
    assert_eq!(h.message().as_deref(), Some("[eglot] Reconnected!"));
    assert!(h.ed.cur().lsp.is_some());
}

#[test]
fn autoshutdown_doesnt_shut_down_twice() {
    // Shutting down unmanages the last buffer, which with
    // eglot-autoshutdown would shut the server down again.
    let mut h = harness(json!({}), "main.go", GO).set("eglot-autoshutdown", "t");
    connect(&mut h);
    h.type_keys("M-x eglot-shutdown RET");
    assert!(h.ed.lsp.servers.is_empty());
    connect(&mut h);
    h.type_keys("C-x k RET");
    sync(&mut h);
    assert!(h.ed.lsp.servers.is_empty());
}

#[test]
fn reconnecting_makes_a_killed_events_buffer_again() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "lsp_reconnect_after_kill");
    let mut h = harness(json!({}), "main.go", GO);
    connect(&mut h);
    h.type_keys("M-x eglot-events-buffer RET C-x o C-x k RET");
    h.type_keys("M-x eglot-reconnect RET");
    sync(&mut h);
    assert_eq!(h.message().as_deref(), Some("[eglot] Reconnected!"));
    assert!(h.ed.cur().lsp.is_some());
    assert!(
        h.ed.buffer_list
            .iter()
            .any(|&b| h.ed.buf(b).name.starts_with("*EGLOT"))
    );
}

#[test]
fn connecting_times_out() {
    let script = json!({"responses": {"initialize": {"$delay": 5000}}});
    let mut h = harness(script, "main.go", GO)
        .set("eglot-sync-connect", "0")
        .set("eglot-connect-timeout", "0.2");
    h.type_keys("M-x eglot RET");
    assert!(
        h.message()
            .unwrap_or_default()
            .starts_with("[eglot] Waiting in background for server ‘EGLOT ("),
        "{:?}",
        h.message()
    );
    std::thread::sleep(Duration::from_millis(300));
    noel_core::lsp::run_timers(&mut h.ed);
    assert!(h.ed.lsp.servers.is_empty());
    assert_eq!(
        h.message().as_deref(),
        Some("[eglot] Timed out after 0.2 seconds")
    );
}

#[test]
fn a_crash_is_reported() {
    let mut h = harness(json!({}), "main.go", GO);
    connect(&mut h);
    let sid = server(&h);
    let _ = noel_core::lsp::request(&mut h.ed, sid, "noel/crash", Value::Null);
    sync(&mut h);
    assert!(h.ed.lsp.servers.is_empty());
    assert_eq!(
        h.message().as_deref(),
        Some("[eglot] (warning) Not auto-reconnecting, last one didn’t last long.")
    );
    assert!(h.ed.cur().lsp.is_none());
}

#[test]
fn eglot_ensure_starts_a_server_on_visiting() {
    let h = Harness::new();
    let path = h.dir.path().join("script.json");
    std::fs::write(&path, "{}").unwrap();
    let program = format!("(\"{FAKE}\" \"{}\")", path.display());
    let mut h = h
        .set("eglot-server-program", &program)
        .set("eglot-ensure", "t");
    std::fs::write(h.dir.path().join("a.go"), GO).unwrap();
    h.type_keys("C-x C-f a.go RET");
    sync(&mut h);
    assert!(h.ed.cur().lsp.is_some());
    // A second file joins the same server.
    std::fs::write(h.dir.path().join("b.go"), "package main\n").unwrap();
    h.type_keys("C-x C-f b.go RET");
    sync(&mut h);
    assert_eq!(h.ed.lsp.servers.len(), 1);
    assert_eq!(documents(&mut h).as_object().unwrap().len(), 2);
    // Killing a buffer closes its document.
    h.type_keys("C-x k RET");
    assert_eq!(documents(&mut h).as_object().unwrap().len(), 1);
}

#[test]
fn saving_tells_the_server() {
    let script = json!({"capabilities": {"textDocumentSync": {"openClose": true, "change": 2, "willSave": true, "save": {}}}});
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    h.type_keys("a C-x C-s");
    let m = methods(&mut h);
    let i = m
        .iter()
        .position(|x| x == "textDocument/willSave")
        .expect("willSave");
    let j = m
        .iter()
        .position(|x| x == "textDocument/didSave")
        .expect("didSave");
    assert!(i < j);
}

/// Sends the client a message from the server.
fn server_sends(h: &mut Harness, msg: Value) {
    let sid = server(h);
    noel_core::lsp::request(&mut h.ed, sid, "noel/send", msg).unwrap();
    sync(h);
}

#[test]
fn paints_semantic_tokens() {
    let script = json!({
        "capabilities": {"semanticTokensProvider": {
            "legend": {"tokenTypes": ["function", "variable"], "tokenModifiers": ["declaration", "readonly"]},
            "full": true}},
        // `main` a function with the declaration modifier; `foo` a
        // readonly variable.
        "responses": {"textDocument/semanticTokens/full": {"data": [2, 5, 4, 0, 1, 1, 1, 3, 1, 2]}},
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    let b = h.ed.current;
    let toks = noel_core::lsp::decorations::token_faces(&h.ed, b, 0..h.ed.buf(b).len());
    let t = &h.ed.buf(b).text;
    let text = |r: &std::ops::Range<usize>| t.slice_string(r.clone());
    assert_eq!(text(&toks[0].0), "main");
    assert_eq!(
        toks[0].1,
        vec!["eglot-semantic-declaration", "eglot-semantic-function"]
    );
    assert_eq!(text(&toks[1].0), "foo");
    assert_eq!(
        toks[1].1,
        vec!["eglot-semantic-readonly", "eglot-semantic-variable"]
    );
    // Typing makes them stale until the server is told and answers.
    h.type_keys("M-< a");
    let b = h.ed.current;
    assert!(noel_core::lsp::decorations::token_faces(&h.ed, b, 0..10).is_empty());
}

/// noel announces multiline and overlapping tokens, as eglot does, and
/// paints them as eglot does: a token ends at the end of its line, and a
/// later token's faces go over an earlier one's.
#[test]
fn paints_multiline_and_overlapping_tokens() {
    let script = json!({
        "capabilities": {"semanticTokensProvider": {
            "legend": {"tokenTypes": ["function", "variable"], "tokenModifiers": []},
            "full": true}},
        // A function from `main` past the end of its line, then a
        // variable over `main`.
        "responses": {"textDocument/semanticTokens/full": {"data": [2, 5, 30, 0, 0, 0, 0, 4, 1, 0]}},
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    let b = h.ed.current;
    let toks = noel_core::lsp::decorations::token_faces(&h.ed, b, 0..h.ed.buf(b).len());
    let t = &h.ed.buf(b).text;
    let ranges: Vec<String> = toks
        .iter()
        .map(|(r, _)| t.slice_string(r.clone()))
        .collect();
    assert_eq!(ranges, ["main() {", "main"]);
    let _ = h.screen();
    let grid = h.frontend.state.borrow().last_grid.clone().unwrap();
    let row = (0..grid.height)
        .find(|&y| {
            (0..grid.width)
                .map(|x| grid.cell(x, y).text.as_str())
                .collect::<String>()
                .contains("func main")
        })
        .unwrap();
    let col = |s: &str| {
        let line: String = (0..grid.width)
            .map(|x| grid.cell(x, row).text.as_str())
            .collect();
        line.find(s).unwrap() as u16
    };
    let (m, paren) = (col("main"), col("() {"));
    assert_ne!(grid.cell(m, row).style, grid.cell(paren, row).style);
    assert_eq!(grid.cell(m, row).style, grid.cell(m + 3, row).style);
}

#[test]
fn shows_inlay_hints() {
    let script = json!({
        "capabilities": {"inlayHintProvider": true},
        "responses": {"textDocument/inlayHint": [
            {"position": {"line": 3, "character": 5}, "label": "s:", "kind": 2, "paddingRight": true},
            {"position": {"line": 2, "character": 9}, "label": [{"value": "→ "}, {"value": "()"}], "kind": 1, "paddingLeft": true},
        ]},
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    let screen = h.screen();
    let lines: Vec<&str> = screen.lines().collect();
    assert_eq!(lines[2], " func main → ()() {");
    assert_eq!(lines[3], "         foo(s: \"é🦀\")");
    // The hints are text of their own: the buffer is as it was.
    assert_eq!(h.text(), GO);
}

#[test]
fn imenu_uses_document_symbols() {
    let script = json!({
        "capabilities": {"documentSymbolProvider": true},
        "responses": {"textDocument/documentSymbol": [
            {"name": "main", "kind": 12, "range": range(2, 0, 4, 1), "selectionRange": range(2, 5, 2, 9),
             "children": [{"name": "inner", "kind": 13, "range": range(3, 1, 3, 4), "selectionRange": range(3, 1, 3, 4)}]},
        ]},
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    h.type_keys("M-g i main RET inner RET");
    assert_eq!(line_col(&h), (4, 1));
}

#[test]
fn answers_configuration_and_shows_messages() {
    let mut h = harness(json!({}), "main.go", GO);
    let toml = "[eglot-workspace-configuration.gopls]\nstaticcheck = true\n\n[eglot-initialization-options.noel-fake-lsp]\nhints = 1\n";
    noel_core::config::apply_config(&mut h.ed, toml, std::path::Path::new("config.toml"));
    connect(&mut h);
    // The initialization options went with `initialize`...
    let r = received(&mut h);
    let init = r.iter().find(|m| m["method"] == "initialize").unwrap();
    assert_eq!(init["params"]["initializationOptions"], json!({"hints": 1}));
    // ...and the configuration on connecting...
    let cfg = r
        .iter()
        .find(|m| m["method"] == "workspace/didChangeConfiguration")
        .unwrap();
    assert_eq!(
        cfg["params"]["settings"],
        json!({"gopls": {"staticcheck": true}})
    );
    // ...and answers the server's request for a section.
    server_sends(
        &mut h,
        json!({"jsonrpc": "2.0", "id": "c1", "method": "workspace/configuration",
                                "params": {"items": [{"section": "gopls"}, {"section": "gopls.staticcheck"}, {"section": "x"}]}}),
    );
    let r = received(&mut h);
    let ans = r.iter().find(|m| m["response"] == "c1").unwrap();
    assert_eq!(
        ans["answer"]["result"],
        json!([{"staticcheck": true}, true, null])
    );
    server_sends(
        &mut h,
        json!({"jsonrpc": "2.0", "method": "window/showMessage", "params": {"type": 3, "message": "hello"}}),
    );
    assert_eq!(h.message().as_deref(), Some("[eglot] hello"));
    // An unsupported registration is warned about.
    server_sends(
        &mut h,
        json!({"jsonrpc": "2.0", "id": "r1", "method": "client/registerCapability",
        "params": {"registrations": [{"id": "1", "method": "textDocument/codeLens"}]}}),
    );
    assert_eq!(
        h.message().as_deref(),
        Some(
            "[eglot] (warning) Server tried to register unsupported capability ‘textDocument/codeLens’"
        )
    );
}

#[test]
fn applies_the_servers_edits() {
    let mut h = harness(json!({}), "main.go", GO);
    connect(&mut h);
    let u = uri(&h, "main.go");
    server_sends(
        &mut h,
        json!({"jsonrpc": "2.0", "id": "a1", "method": "workspace/applyEdit",
        "params": {"edit": {"changes": {u: [{"range": range(0, 8, 0, 12), "newText": "other"}]}}}}),
    );
    assert_eq!(h.text(), GO.replace("package main", "package other"));
    let r = received(&mut h);
    let ans = r.iter().find(|m| m["response"] == "a1").unwrap();
    assert_eq!(ans["answer"]["result"], json!({"applied": true}));
    // The server's copy was told of it.
    assert_eq!(documents(&mut h)[uri(&h, "main.go")]["text"], h.text());
}

/// Every capability under `v`, by its dotted path: each value that isn't
/// an object with keys.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn capability_leaves(v: &Value, path: &str, out: &mut std::collections::BTreeMap<String, Value>) {
    match v {
        Value::Object(o) if !o.is_empty() => {
            for (k, x) in o {
                let p = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                capability_leaves(x, &p, out);
            }
        }
        _ => {
            out.insert(path.to_string(), v.clone());
        }
    }
}

/// noel announces the client capabilities eglot does, as the oracle
/// Emacs recorded them (`just lsp-oracle`), but for those
/// `tests/lsp/known-divergences.txt` lists. Watched files require Linux
/// or macOS (design §27.11).
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn client_capabilities_are_eglots() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/lsp");
    let text = std::fs::read_to_string(dir.join("capabilities.expected.json")).unwrap();
    let mut eglot = std::collections::BTreeMap::new();
    capability_leaves(&serde_json::from_str(&text).unwrap(), "", &mut eglot);
    let mut noel = std::collections::BTreeMap::new();
    capability_leaves(&noel_core::lsp::client_capabilities(), "", &mut noel);
    let known: Vec<String> = std::fs::read_to_string(dir.join("known-divergences.txt"))
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_whitespace().next().map(String::from))
        .collect();
    let listed = |p: &str| {
        known
            .iter()
            .find(|k| p == k.as_str() || p.starts_with(&format!("{k}.")))
    };
    let mut wrong = Vec::new();
    let mut differ = std::collections::BTreeSet::new();
    let paths: std::collections::BTreeSet<&String> = eglot.keys().chain(noel.keys()).collect();
    for p in paths {
        let (e, n) = (eglot.get(p), noel.get(p));
        if e == n {
            continue;
        }
        match listed(p) {
            Some(k) => {
                differ.insert(k.clone());
            }
            None => wrong.push(format!("{p}: eglot {e:?}, noel {n:?}")),
        }
    }
    assert!(wrong.is_empty(), "unlike eglot's:\n{}", wrong.join("\n"));
    let same: Vec<&String> = known.iter().filter(|k| !differ.contains(*k)).collect();
    assert!(same.is_empty(), "listed, but as eglot's: {same:?}");
}

/// The question itself is the oracle case `lsp-show-message-request`;
/// what goes back to the server, which the oracle can't see, is here.
#[test]
fn answers_a_message_request_with_the_whole_action() {
    let script = json!({"after": {"textDocument/didSave": [{"id": 1, "method": "window/showMessageRequest",
        "params": {"type": 3, "message": "Reload the workspace?",
                   "actions": [{"title": "Reload", "id": 7}, {"title": "Later"}]}}]}});
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    h.type_keys("x C-x C-s <wait> R TAB RET <wait>");
    let r = received(&mut h);
    // The fake server numbers the requests it sends.
    let ans = r.iter().find(|m| m["response"] == "fake-1").unwrap();
    assert_eq!(ans["answer"]["result"], json!({"title": "Reload", "id": 7}));
}

#[test]
fn reports_progress_in_the_mode_line() {
    let mut h = harness(json!({}), "main.go", GO);
    connect(&mut h);
    let begin = json!({"jsonrpc": "2.0", "method": "$/progress", "params": {"token": "t", "value": {"kind": "begin", "title": "Indexing", "percentage": 42}}});
    server_sends(&mut h, begin);
    assert!(h.screen().contains("[eglot:noel"), "{}", h.screen());
    let b = h.ed.current;
    let (ml, _) = noel_core::lsp::mode_line(&h.ed, b).unwrap();
    assert!(ml.ends_with("/42%] "), "{ml}");
    let end = json!({"jsonrpc": "2.0", "method": "$/progress", "params": {"token": "t", "value": {"kind": "end"}}});
    server_sends(&mut h, end);
    let (ml, _) = noel_core::lsp::mode_line(&h.ed, b).unwrap();
    assert!(ml.ends_with("/100%] "), "{ml}");
}

#[test]
fn asks_for_a_program_when_none_is_found() {
    // No eglot-server-program: the table's gopls, which isn't installed
    // where the tests run, unless it is.
    if noel_core::lsp::programs::executable_find("gopls").is_some() {
        return;
    }
    let mut h = Harness::new().file("main.go", GO);
    let script = h.dir.path().join("s.json");
    std::fs::write(&script, "{}").unwrap();
    h.type_keys(&format!(
        "M-x eglot RET C-a C-k {FAKE} SPC {} RET",
        script.display()
    ));
    sync(&mut h);
    assert!(h.ed.cur().lsp.is_some());
    // Without a terminal, eglot-ensure only warns.
    let mut h = Harness::new().set("eglot-ensure", "t");
    std::fs::write(h.dir.path().join("a.go"), GO).unwrap();
    h.type_keys("C-x C-f a.go RET");
    assert_eq!(
        h.message().as_deref(),
        Some("[eglot] (warning) Searching for program: No such file or directory, gopls")
    );
}

#[test]
fn a_slow_on_type_edit_is_visible_before_the_reply_and_undoes_with_it() {
    // Batch snapshots only show the command's final text. Stop before
    // the next read so the last draw is the one during the RPC.
    let script = json!({
        "capabilities": {"documentOnTypeFormattingProvider": {"firstTriggerCharacter": ";"}},
        "responses": {"textDocument/onTypeFormatting": {"$delay": 50, "result": [
            {"range": range(0, 0, 0, 0), "newText": "formatted "}
        ]}}
    });
    let mut h = harness(script, "main.go", "x");
    connect(&mut h);
    h.type_keys("C-e");
    let draws = h.frontend.state.borrow().draws;
    h.frontend
        .state
        .borrow_mut()
        .queue
        .push_back(noel_core::Event::Key(noel_core::Key::char(';')));
    h.ed.command_loop_iteration().unwrap();
    assert_eq!(h.frontend.state.borrow().draws, draws + 1);
    assert_eq!(h.screen().lines().next().unwrap().trim(), "x;");
    assert_eq!(h.text(), "formatted x;");
    assert_eq!(h.point(), h.text().len());
    h.ed.redisplay();
    assert!(h.screen().contains("formatted x;"));
    h.type_keys("C-/");
    assert_eq!(h.text(), "x");

    // Macro replay must complete the edit without drawing inside it.
    let draws = h.frontend.state.borrow().draws;
    h.ed.kmacro.last = Some(vec![noel_core::editor::Input::Key(noel_core::Key::char(
        ';',
    ))]);
    noel_core::commands::control::execute_kbd_macro(&mut h.ed, 1).unwrap();
    assert_eq!(h.frontend.state.borrow().draws, draws);
    assert_eq!(h.text(), "formatted x;");
}

#[test]
fn timing_out_on_type_forgets_the_edit_and_keeps_the_typed_key() {
    // The wire cancellation and late response are invisible to the oracle.
    use noel_core::settings::{SettingId, Value as Setting};
    let script = json!({
        "capabilities": {"documentOnTypeFormattingProvider": {"firstTriggerCharacter": ";"}},
        "responses": {"textDocument/onTypeFormatting": {"$delay": 100, "result": [
            {"range": range(0, 0, 0, 0), "newText": "late "}
        ]}}
    });
    let mut h = harness(script, "main.go", "x");
    connect(&mut h);
    let timeout = SettingId::JsonrpcDefaultRequestTimeout;
    h.ed.settings.user.insert(timeout, Setting::Int(10));
    h.type_keys("C-e ;");
    let error = h.message().unwrap();
    assert!(error.contains("Timed out"), "{error}");
    h.ed.settings.user.remove(&timeout);
    h.type_keys("y");
    sync(&mut h);
    assert_eq!(h.text(), "x;y");
    let calls = received(&mut h);
    let cancel = calls
        .iter()
        .find(|m| m["method"] == "$/cancelRequest")
        .unwrap();
    assert!(error.contains(&format!("request id={} failed", cancel["params"]["id"])));
    assert_eq!(documents(&mut h)[uri(&h, "main.go")]["text"], h.text());
}

#[test]
fn on_type_formatting_precedes_background_requests_even_on_error() {
    // A final batch snapshot cannot show the order on the wire. Both
    // the failed and the successful trigger must still refresh the file.
    let script = json!({
        "capabilities": {
            "documentOnTypeFormattingProvider": {
                "firstTriggerCharacter": "\n", "moreTriggerCharacter": [";"]
            },
            "diagnosticProvider": {},
            "semanticTokensProvider": {
                "legend": {"tokenTypes": ["function"], "tokenModifiers": []}, "full": true
            },
            "inlayHintProvider": true
        },
        "responses": {
            "textDocument/onTypeFormatting": {"$seq": [
                {"$error": {"code": -32603, "message": "Format failed"}}, []
            ]},
            "textDocument/diagnostic": {"kind": "full", "items": []},
            "textDocument/semanticTokens/full": {"data": [0, 4, 4, 0, 0]},
            "textDocument/inlayHint": []
        }
    });
    let mut h = harness(script, "main.c", "int main(void) {}");
    connect(&mut h);
    h.type_keys("M-> RET");
    assert!(h.message().unwrap().contains("Format failed"));
    sync(&mut h);
    h.type_keys("i n t SPC i ;");
    sync(&mut h);
    assert_eq!(h.text(), "int main(void) {}\nint i;");
    assert_eq!(documents(&mut h)[uri(&h, "main.c")]["text"], h.text());

    let sent = methods(&mut h);
    let calls: Vec<_> = sent
        .iter()
        .map(String::as_str)
        .skip_while(|m| *m != "textDocument/didChange")
        .filter(|m| m.starts_with("textDocument/"))
        .collect();
    assert_eq!(
        calls,
        [
            "textDocument/didChange",
            "textDocument/onTypeFormatting",
            "textDocument/diagnostic",
            "textDocument/semanticTokens/full",
            "textDocument/inlayHint",
        ]
        .repeat(2)
    );
}

#[test]
fn formats_as_you_type_and_on_save() {
    let script = json!({
        "capabilities": {"documentOnTypeFormattingProvider": {"firstTriggerCharacter": "}"},
                         "documentFormattingProvider": true},
        "responses": {
            "textDocument/onTypeFormatting": [{"range": range(5, 0, 5, 0), "newText": "// typed\n"}],
            "textDocument/formatting": [{"range": range(0, 0, 0, 0), "newText": "// saved\n"}],
        },
    });
    let mut h = harness(script, "main.go", GO);
    let toml = "[language.go.format-on-save]\neglot = true\n";
    noel_core::config::apply_config(&mut h.ed, toml, std::path::Path::new("config.toml"));
    connect(&mut h);
    h.type_keys("M-> }");
    assert!(h.text().ends_with("}\n// typed\n}"), "{}", h.text());
    h.type_keys("C-x C-s");
    let saved = std::fs::read_to_string(h.dir.path().join("main.go")).unwrap();
    assert!(saved.starts_with("// saved\npackage main"), "{saved}");
}

#[test]
fn finds_by_kind_and_apropos() {
    let script = json!({
        "capabilities": {"implementationProvider": true, "workspaceSymbolProvider": true},
        "responses": {
            "textDocument/implementation": {"uri": "${uri}", "range": range(0, 8, 0, 12)},
            "workspace/symbol": [{"name": "main", "kind": 12, "location": {"uri": "${file:main.go}", "range": range(2, 5, 2, 9)}}],
        },
    });
    let mut h = harness(script, "main.go", GO);
    std::fs::create_dir(h.dir.path().join(".git")).unwrap();
    connect(&mut h);
    h.type_keys("C-n C-n C-n C-f M-g . i");
    assert_eq!(line_col(&h), (1, 8));
    h.type_keys("C-M-. main RET");
    assert_eq!(h.ed.cur().name, "*xref*", "{:?}", h.message());
    assert_eq!(h.text(), "main.go\n3:func main() {\n");
}

#[test]
fn lists_a_projects_diagnostics() {
    let publish_other = json!({"method": "textDocument/publishDiagnostics", "params": {
        "uri": "${file:other.go}", "diagnostics": [{"range": range(0, 0, 0, 7), "severity": 2, "message": "elsewhere"}]}});
    let script = json!({"after": {"textDocument/didOpen": [publish_other]}});
    let mut h = harness(script, "main.go", GO);
    std::fs::write(h.dir.path().join("other.go"), "package main\n").unwrap();
    connect(&mut h);
    h.type_keys("M-x flymake-show-project-diagnostics RET");
    // The root is abbreviated, the test's home being its directory.
    let lb =
        h.ed.find_buffer("*Flymake diagnostics for `~/'*")
            .expect("project listing");
    // A file nobody visits has its column counted from 1, as eglot
    // keeps it; columns with no values are left out.
    assert_eq!(
        h.ed.buf(lb).contents(),
        "other.go           1   1 warning elsewhere\n"
    );
    assert_eq!(
        h.ed.buf(lb).header_line.as_deref(),
        Some("File            Line Col Type    Message")
    );
    // Going to it visits the file.
    h.type_keys("C-x o RET");
    assert_eq!(h.ed.cur().name, "other.go");
}

/// Headless: in the batch oracle, the case's mode isn't the one
/// `set-auto-mode` chose, so `C-x C-w` runs it again and eglot opens the
/// new name before its own hook can close the old one. In a session the
/// mode stays, and eglot closes the old document and opens the new.
#[test]
fn writing_to_another_file_reopens_the_document() {
    let mut h = harness(json!({}), "main.go", GO);
    connect(&mut h);
    h.type_keys("C-x C-w new.go RET");
    let docs = documents(&mut h);
    assert!(docs.get(uri(&h, "main.go")).is_none());
    assert_eq!(docs[uri(&h, "new.go")]["text"], GO);
}

/// Both native watchers deliver asynchronously. A sentinel event lets
/// negative assertions wait for the preceding changes too.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn wait_for_change(h: &mut Harness, name: &str, typ: u8) -> Vec<Value> {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let wanted = uri(h, name);
    loop {
        noel_core::lsp::poll(&mut h.ed);
        let changes: Vec<Value> = received(h)
            .into_iter()
            .filter(|m| m["method"] == "workspace/didChangeWatchedFiles")
            .map(|m| m["params"]["changes"][0].clone())
            .collect();
        if changes
            .iter()
            .any(|c| c["uri"] == wanted && c["type"] == typ)
        {
            return changes;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "missing {wanted} ({typ}) in {changes:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn reports_watched_files() {
    let mut h = harness(json!({}), "main.go", GO);
    std::fs::create_dir(h.dir.path().join("sub")).unwrap();
    std::fs::write(h.dir.path().join("sub/x.go"), "package sub\n").unwrap();
    connect(&mut h);
    server_sends(
        &mut h,
        json!({"jsonrpc": "2.0", "id": "w1", "method": "client/registerCapability",
        "params": {"registrations": [{"id": "watch", "method": "workspace/didChangeWatchedFiles",
            "registerOptions": {"watchers": [{"globPattern": "**/*.go"}, {"globPattern": "**/go.mod", "kind": 1}]}}]}}),
    );
    assert_eq!(noel_core::lsp::watch::watched_dirs(&h.ed), 2);
    // Changes made outside noel: a Go file written, a go.mod created,
    // a text file the globs don't match.
    std::fs::write(h.dir.path().join("sub/x.go"), "package sub // changed\n").unwrap();
    std::fs::write(h.dir.path().join("go.mod"), "module x\n").unwrap();
    std::fs::write(h.dir.path().join("notes.txt"), "x\n").unwrap();
    wait_for_change(&mut h, "sub/x.go", 2);
    let changes = wait_for_change(&mut h, "go.mod", 1);
    assert!(
        !changes.iter().any(|c| c["uri"] == uri(&h, "notes.txt")),
        "{changes:?}"
    );
    // The visited file is the buffer's business, not the watcher's.
    std::fs::write(h.dir.path().join("main.go"), GO).unwrap();
    std::fs::remove_file(h.dir.path().join("sub/x.go")).unwrap();
    let changes = wait_for_change(&mut h, "sub/x.go", 3);
    assert!(
        !changes.iter().any(|c| c["uri"] == uri(&h, "main.go")),
        "{changes:?}"
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn watched_files_follow_new_directories_and_unregister() {
    let mut h = harness(json!({}), "main.go", GO);
    connect(&mut h);
    let root = noel_lsp::path_to_uri(h.dir.path());
    let method = "workspace/didChangeWatchedFiles";
    server_sends(
        &mut h,
        json!({
            "jsonrpc": "2.0", "id": "register", "method": "client/registerCapability",
            "params": {"registrations": [{"id": "relative", "method": method,
                "registerOptions": {"watchers": [{"globPattern": {
                    "baseUri": root, "pattern": "sub/*.go"
                }, "kind": 5}]}}]}
        }),
    );
    let dir = h.dir.path().join("sub");
    std::fs::create_dir(&dir).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while noel_core::lsp::watch::watched_dirs(&h.ed) < 2 {
        assert!(std::time::Instant::now() < deadline, "sub not watched");
        std::thread::sleep(Duration::from_millis(20));
        noel_core::lsp::poll(&mut h.ed);
    }
    std::fs::write(dir.join("a.go"), GO).unwrap();
    wait_for_change(&mut h, "sub/a.go", 1);
    std::fs::rename(dir.join("a.go"), dir.join("b.go")).unwrap();
    wait_for_change(&mut h, "sub/a.go", 3);
    let changes = wait_for_change(&mut h, "sub/b.go", 1);
    assert!(!changes.iter().any(|c| c["type"] == 2), "{changes:?}");
    server_sends(
        &mut h,
        json!({
            "jsonrpc": "2.0", "id": "unregister", "method": "client/unregisterCapability",
            "params": {"unregisterations": [{"id": "relative", "method": method}]}
        }),
    );
    assert_eq!(noel_core::lsp::watch::watched_dirs(&h.ed), 0);
}

// The batch oracle can't exercise FSEvents or observe the notifications
// the server gets as files change outside the editor.
#[cfg(target_os = "macos")]
mod macos_watches {
    use super::*;
    use std::fs;

    fn watch(h: &mut Harness, watchers: Value) {
        connect(h);
        server_sends(
            h,
            json!({
                "jsonrpc": "2.0", "id": "register", "method": "client/registerCapability",
                "params": {"registrations": [{"id": "watch", "method": "workspace/didChangeWatchedFiles",
                    "registerOptions": {"watchers": watchers}}]}
            }),
        );
    }

    #[test]
    fn follows_descendants_of_a_renamed_directory() {
        let mut h = harness(json!({}), "main.go", GO)
            .file("old/top.go", GO)
            .file("old/deep/leaf.go", GO);
        let root = h.dir.path().to_owned();
        watch(&mut h, json!([{"globPattern": "**/*"}]));
        fs::rename(root.join("old"), root.join("new")).unwrap();
        // The creation can be in the same batch as the move.
        fs::write(root.join("new/deep/added.go"), GO).unwrap();
        wait_for_change(&mut h, "old", 3);
        wait_for_change(&mut h, "new", 1);
        wait_for_change(&mut h, "new/deep/added.go", 1);
        fs::write(root.join("new/deep/leaf.go"), "package changed\n").unwrap();
        wait_for_change(&mut h, "new/deep/leaf.go", 2);
        assert_eq!(noel_core::lsp::watch::watched_dirs(&h.ed), 3);
    }

    #[test]
    fn replacing_an_existing_file_counts_as_a_change() {
        let mut h = harness(json!({}), "main.go", GO).file("other.go", GO);
        let root = h.dir.path().to_owned();
        watch(&mut h, json!([{"globPattern": "**/*.go"}]));
        fs::write(root.join("temp"), "package changed\n").unwrap();
        fs::rename(root.join("temp"), root.join("other.go")).unwrap();
        let changes = wait_for_change(&mut h, "other.go", 2);
        assert!(!changes.iter().any(|c| c["type"] == 1), "{changes:?}");
    }

    #[test]
    fn reports_both_ends_of_a_case_only_rename() {
        let mut h = harness(json!({}), "main.go", GO).file("util.go", GO);
        let root = h.dir.path().to_owned();
        watch(&mut h, json!([{"globPattern": "**/*.go"}]));
        fs::rename(root.join("util.go"), root.join("Util.go")).unwrap();
        wait_for_change(&mut h, "util.go", 3);
        let changes = wait_for_change(&mut h, "Util.go", 1);
        assert!(
            !changes
                .iter()
                .any(|c| c["uri"] == uri(&h, "util.go") && c["type"] == 1)
        );
    }

    #[test]
    fn reports_creation_only_once_across_writes() {
        let mut h = harness(json!({}), "main.go", GO).file("existing.go", GO);
        let root = h.dir.path().to_owned();
        watch(&mut h, json!([{"globPattern": "**/*.go", "kind": 1}]));
        fs::write(root.join("new.go"), GO).unwrap();
        wait_for_change(&mut h, "new.go", 1);
        for name in ["new.go", "existing.go"] {
            fs::write(root.join(name), "package changed\n").unwrap();
        }
        fs::write(root.join("sentinel.go"), GO).unwrap();
        let changes = wait_for_change(&mut h, "sentinel.go", 1);
        assert_eq!(changes.len(), 2, "{changes:?}");
    }

    #[test]
    fn skips_new_ignored_directories() {
        let mut h = harness(json!({}), "main.go", GO).file(".gitignore", "build/\n");
        let root = h.dir.path().to_owned();
        assert!(
            std::process::Command::new("git")
                .args(["init", "-q"])
                .env_remove("GIT_DIR")
                .current_dir(&root)
                .status()
                .unwrap()
                .success()
        );
        watch(&mut h, json!([{"globPattern": "**/*.go"}]));
        for dir in ["build", "src"] {
            fs::create_dir(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("x.go"), GO).unwrap();
        }
        let changes = wait_for_change(&mut h, "src/x.go", 1);
        assert!(!changes.iter().any(|c| c["uri"] == uri(&h, "build/x.go")));
        assert_eq!(noel_core::lsp::watch::watched_dirs(&h.ed), 2);
    }
}

/// The commands the other tests leave out. Headless: the batch oracle
/// can't show windows, and the terminal oracle has no fake server.
#[test]
fn the_other_commands() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "lsp_logs_and_previews");
    let refs = json!([
        {"uri": "${uri}", "range": range(3, 1, 3, 4)},
        {"uri": "${file:other.go}", "range": range(0, 0, 0, 7)},
    ]);
    let script = json!({
        "capabilities": {"definitionProvider": true, "referencesProvider": true,
                         "codeActionProvider": true, "documentRangeFormattingProvider": true,
                         "hoverProvider": true},
        "responses": {
            "textDocument/definition": {"uri": "${uri}", "range": range(2, 5, 2, 9)},
            "textDocument/references": refs,
            "textDocument/codeAction": [{"title": "Organize", "kind": "source.organizeImports",
                "edit": {"changes": {"${uri}": [{"range": range(0, 0, 0, 0), "newText": "// o\n"}]}}}],
            // After the organize-imports edit adds a line.
            "textDocument/rangeFormatting": [{"range": range(4, 0, 4, 1), "newText": "  "}],
            "textDocument/hover": {"$error": {"code": -32603, "message": "boom"}},
        },
        "after": {"textDocument/didOpen": [{"method": "textDocument/publishDiagnostics", "params": {
            "uri": "${uri}", "diagnostics": [{"range": range(3, 1, 3, 4), "message": "x"}]}}]},
    });
    let h = harness(script, "main.go", GO).file("other.go", "package main\n");
    let mut h = h;
    connect(&mut h);
    // The events buffer logs what went each way; the stderr buffer, what
    // the server wrote there.
    h.type_keys("M-x eglot-events-buffer RET");
    let ev = h.ed.find_buffer(&format!(
        "*EGLOT ({}/fake-lsp) events*",
        h.dir.path().file_name().unwrap().to_string_lossy()
    ));
    let ev = ev.expect("events buffer");
    let text = h.ed.buf(ev).contents();
    assert!(text.contains("[jsonrpc] e["), "{text}");
    assert!(text.contains(" --> initialize[1] {"), "{text}");
    assert!(text.contains(" <-- initialize[1] {"), "{text}");
    h.type_keys("M-x eglot-stderr-buffer RET");
    sync(&mut h);
    let st =
        h.ed.buffer_list
            .iter()
            .copied()
            .find(|&b| h.ed.buf(b).name.ends_with("stderr*"))
            .unwrap();
    assert!(h.ed.buf(st).contents().contains("noel-fake-lsp: started"));
    h.type_keys("C-x 1");
    // An error answer shows in the mode line until cleared.
    let sid = server(&h);
    let b = h.ed.current;
    let params = noel_core::lsp::position_params(&h.ed, b, 0);
    assert!(noel_core::lsp::request(&mut h.ed, sid, "textDocument/hover", params).is_err());
    assert!(
        noel_core::lsp::mode_line(&h.ed, b)
            .unwrap()
            .0
            .contains("/error")
    );
    h.type_keys("M-x eglot-clear-status RET M-x eglot-forget-pending-continuations RET");
    assert!(
        !noel_core::lsp::mode_line(&h.ed, b)
            .unwrap()
            .0
            .contains("/error")
    );
    // C-x 4 . goes to the definition in another window.
    h.type_keys("C-n C-n C-n C-f C-x 4 .");
    assert_eq!(h.ed.tree.leaves().len(), 2);
    assert_eq!(line_col(&h), (3, 5));
    h.type_keys("C-x 1 M-<");
    // In *xref*: next group, previous group, previous line, the location
    // shown, then quit and go.
    h.type_keys("C-n C-n C-n C-f M-? N");
    assert_eq!(h.ed.buf(h.ed.current).text.line_of(h.point()), 3);
    h.type_keys("P");
    assert_eq!(h.ed.buf(h.ed.current).text.line_of(h.point()), 1);
    h.type_keys("N p C-o");
    assert_eq!(h.ed.cur().name, "*xref*");
    h.type_keys("TAB");
    assert_eq!(h.ed.cur().name, "main.go");
    assert_eq!(line_col(&h), (4, 1));
    // M-, in *xref* quits it and goes back.
    h.type_keys("M-< M-? M-,");
    assert_eq!(h.ed.cur().name, "main.go");
    assert_eq!(h.ed.tree.leaves().len(), 1);
    // SPC in a listing shows the diagnostic, keeping the listing.
    h.type_keys("M-x flymake-show-buffer-diagnostics RET C-x o SPC");
    assert!(h.ed.cur().name.starts_with("*Flymake diagnostics"));
    h.type_keys("C-x 1");
    h.ed.current = h.ed.win(h.ed.selected).buffer;
    // The kind commands run their kind of action, and say so when there
    // is none.
    h.type_keys("C-x b main.go RET M-x refactor-inline RET");
    assert_eq!(
        h.message().as_deref(),
        Some("No \"inline\" refactorings here")
    );
    for k in ["rewrite", "quickfix", "fix-all", "extract"] {
        h.type_keys(&format!("M-x refactor-{k} RET"));
        assert_eq!(h.message(), Some(format!("No \"{k}\" refactorings here")));
    }
    h.type_keys("M-x refactor-organize-imports RET");
    assert!(h.text().starts_with("// o\npackage main"), "{}", h.text());
    // eglot-format formats the region.
    h.type_keys("M-< C-n C-n C-n C-n C-SPC C-e M-x eglot-format RET");
    assert!(h.text().contains("\n  foo("), "{}", h.text());
    h.type_keys("M-x eglot-shutdown-all RET");
    assert!(h.ed.lsp.servers.is_empty());
}

/// Against a real rust-analyzer, if installed: `just lsp-smoke`. It
/// indexes the project first, which takes a while, so this asks until it
/// answers.
#[test]
#[ignore]
fn smoke_rust_analyzer() {
    // rustup's proxy is on PATH even without the component.
    let runs = std::process::Command::new("rust-analyzer")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !runs {
        eprintln!("rust-analyzer can't run here; skipped");
        return;
    }
    let h = Harness::new()
        .file("Cargo.toml", "[package]\nname = \"smoke\"\nversion = \"0.1.0\"\nedition = \"2021\"\n")
        .file("src/main.rs", "fn helper() -> u32 {\n    1\n}\n\nfn main() {\n    let x = helper();\n    println!(\"{x}\");\n    undefined_thing();\n}\n");
    let mut h = h;
    std::fs::create_dir(h.dir.path().join(".git")).unwrap();
    h.type_keys("C-x C-f src/main.rs RET");
    h.type_keys("M-x eglot RET");
    sync(&mut h);
    assert!(h.ed.cur().lsp.is_some(), "{:?}", h.message());
    // M-. on `helper` in main, once the server can answer.
    let mut found = false;
    for _ in 0..60 {
        h.type_keys("M-< C-n C-n C-n C-n C-n C-e C-b C-b C-b C-b C-b M-.");
        if line_col(&h).0 == 1 {
            found = true;
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
        sync(&mut h);
    }
    assert!(found, "M-. never went to the definition: {:?}", h.message());
    // The undefined call is diagnosed.
    let mut diagnosed = false;
    for _ in 0..60 {
        sync(&mut h);
        let cur = h.ed.current;
        let d = noel_core::lsp::flymake::diagnostics(&mut h.ed, cur);
        if d.iter()
            .any(|x| x.message.contains("undefined_thing") || x.message.contains("cannot find"))
        {
            diagnosed = true;
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    assert!(diagnosed, "no diagnostic for the undefined call");
    // Back at the call, the documentation is plain text, as eglot asks
    // for it with no Markdown renderer: no code fences.
    h.type_keys("M-, M-x eldoc RET");
    let mut doc = String::new();
    for _ in 0..50 {
        sync(&mut h);
        doc =
            h.ed.buffers
                .iter()
                .find(|(_, b)| b.name == "*eldoc*")
                .map(|(_, b)| b.contents())
                .unwrap_or_default();
        if doc.contains("fn helper() -> u32") {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        doc.contains("fn helper() -> u32") && !doc.contains("```"),
        "hover at {:?} returned {doc:?}, last Eldoc round {:#?}",
        line_col(&h),
        h.ed.lsp.eldoc.round
    );
    // Completion offers `helper`. rust-analyzer offers more that `hel`
    // matches as eglot's style matches (`eglot--dumb-flex`), keywords and
    // functions to import among them, which eglot lists, as noel does:
    // `helper` is chosen from the list.
    h.type_keys("M-> C-p C-p C-e RET h e l C-M-i");
    sync(&mut h);
    if let Some(s) = &h.ed.lsp.capf {
        let i = s
            .shown
            .iter()
            .position(|&k| s.proxies[k] == "helper")
            .unwrap_or_else(|| panic!("helper isn't offered: {:?}", s.proxies));
        h.type_keys(&format!("{}M-RET", "M-<down> ".repeat(i + 1)));
    }
    assert!(h.text().contains("\n    helper\n"), "{}", h.text());
    h.type_keys("M-x eglot-shutdown RET");
}

#[test]
fn pulls_diagnostics_via_text_document_diagnostic() {
    let script = json!({
        "capabilities": {"diagnosticProvider": {"interFileDependencies": false, "workspaceDiagnostics": false}},
        "responses": {
            "textDocument/diagnostic": {
                "kind": "full",
                "resultId": "rev-1",
                "items": [
                    {
                        "range": range(3, 1, 3, 4),
                        "severity": 1,
                        "source": "pull-linter",
                        "code": "P1",
                        "message": "pulled error"
                    }
                ]
            }
        }
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    let cur = h.ed.current;
    let diags = noel_core::lsp::flymake::diagnostics(&mut h.ed, cur);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].message, "pulled error");
    assert_eq!(diags[0].origin.as_deref(), Some("pull-linter"));
    assert_eq!(
        h.ed.buf(cur)
            .lsp
            .as_ref()
            .unwrap()
            .diagnostics
            .result_id
            .as_deref(),
        Some("rev-1")
    );
}

#[test]
fn lists_connections_and_replaces_in_xref_results() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "lsp_connections_and_xref");
    let script = json!({
        "capabilities": {"referencesProvider": true},
        "responses": {
            "textDocument/references": [
                {"uri": "${uri}", "range": range(3, 1, 3, 4)},
            ]
        }
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);

    // M-x eglot-list-connections shows the active server.
    h.type_keys("M-x eglot-list-connections RET");
    let conn_buf =
        h.ed.buffers
            .iter()
            .find(|(_, b)| b.name == "*EGLOT connections*")
            .map(|(_, b)| b.contents())
            .expect("*EGLOT connections* buffer");
    assert!(conn_buf.contains("fake-lsp"), "{conn_buf}");
    assert!(conn_buf.contains("running"), "{conn_buf}");

    // M-? lists references, then `r` runs query-replace across the matched files.
    h.type_keys("M-< C-n C-n C-n C-f M-?");
    sync(&mut h);
    assert_eq!(h.ed.cur().name, "*xref*");
    h.type_keys("r f o o RET b a r RET !");
    let main_text =
        h.ed.buffers
            .iter()
            .find(|(_, b)| b.name == "main.go")
            .map(|(_, b)| b.contents())
            .unwrap();
    assert!(main_text.contains("bar(\"é🦀\")"), "{main_text}");
    // Exhausting the list signals "All files processed". Stopping
    // explicitly after one replacement returns normally.
    assert_eq!(h.message().as_deref(), Some("All files processed"));
    h.type_keys("C-x b *xref* RET r b a r RET b a z RET .");
    assert_eq!(h.ed.cur().name, "main.go");
    assert!(h.text().contains("baz(\"é🦀\")"), "{}", h.text());
}

/// Against a real `gopls`, if installed: `just lsp-smoke`.
#[test]
#[ignore]
fn smoke_gopls() {
    let runs = std::process::Command::new("gopls")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !runs {
        eprintln!("gopls can't run here; skipped");
        return;
    }
    let mut h = Harness::new()
        .file("go.mod", "module smoke\n\ngo 1.22\n")
        .file(
            "main.go",
            "package main\n\nfunc helper() int {\n\treturn 1\n}\n\nfunc main() {\n\t_ = helper()\n\tundefinedThing()\n}\n",
        );
    std::fs::create_dir(h.dir.path().join(".git")).unwrap();
    h.type_keys("C-x C-f main.go RET");
    h.type_keys("M-x eglot RET");
    sync(&mut h);
    assert!(h.ed.cur().lsp.is_some(), "{:?}", h.message());
    // M-. on `helper` in main.
    let mut found = false;
    for _ in 0..40 {
        h.type_keys("M-< C-n C-n C-n C-n C-n C-n C-n C-e C-b C-b C-b M-.");
        if line_col(&h).0 == 3 {
            found = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        sync(&mut h);
    }
    assert!(
        found,
        "gopls: M-. never went to helper: {:?} at {:?}",
        h.message(),
        line_col(&h)
    );
    // Diagnostics report `undefinedThing`.
    let mut diagnosed = false;
    for _ in 0..40 {
        sync(&mut h);
        let cur = h.ed.current;
        let d = noel_core::lsp::flymake::diagnostics(&mut h.ed, cur);
        if d.iter()
            .any(|x| x.message.contains("undefinedThing") || x.message.contains("undefined"))
        {
            diagnosed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    assert!(diagnosed, "gopls: no diagnostic for undefinedThing");
    // Completion offers `helper`.
    h.type_keys("M-> C-p C-e RET h e l C-M-i");
    sync(&mut h);
    if let Some(s) = &h.ed.lsp.capf
        && let Some(i) = s.shown.iter().position(|&k| s.proxies[k] == "helper")
    {
        h.type_keys(&format!("{}M-RET", "M-<down> ".repeat(i + 1)));
    }
    assert!(
        h.text().contains("helper"),
        "gopls completion: {}",
        h.text()
    );
    h.type_keys("M-x eglot-shutdown RET");
}

/// Against a real `zls`, if installed: `just lsp-smoke`.
#[test]
#[ignore]
fn smoke_zls() {
    let runs = std::process::Command::new("zls")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !runs {
        eprintln!("zls can't run here; skipped");
        return;
    }
    let mut h = Harness::new().file(
        "main.zig",
        "fn helper() u32 {\n    return 1;\n}\n\npub fn main() void {\n    _ = helper();\n}\n",
    );
    std::fs::create_dir(h.dir.path().join(".git")).unwrap();
    h.type_keys("C-x C-f main.zig RET");
    h.type_keys("M-x eglot RET");
    sync(&mut h);
    assert!(h.ed.cur().lsp.is_some(), "{:?}", h.message());
    let mut found = false;
    for _ in 0..40 {
        h.type_keys("M-< C-n C-n C-n C-n C-n C-e C-b C-b C-b C-b M-.");
        if line_col(&h).0 == 1 {
            found = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        sync(&mut h);
    }
    assert!(
        found,
        "zls: M-. never went to helper: {:?} at {:?}",
        h.message(),
        line_col(&h)
    );
    h.type_keys("M-x eglot-shutdown RET");
}

/// Against a real `sourcekit-lsp`, if installed: `just lsp-smoke`.
#[test]
#[ignore]
fn smoke_sourcekit_lsp() {
    // The sourcekit-lsp shipped with Apple's Command Line Tools has
    // --help but rejects --version.
    let runs = std::process::Command::new("sourcekit-lsp")
        .arg("--help")
        .output()
        .is_ok_and(|o| o.status.success());
    if !runs {
        eprintln!("sourcekit-lsp can't run here; skipped");
        return;
    }
    let mut h = Harness::new().file(
        "main.swift",
        "func helper() -> Int {\n    return 1\n}\n\nlet value = helper()\n",
    );
    std::fs::create_dir(h.dir.path().join(".git")).unwrap();
    h.type_keys("C-x C-f main.swift RET");
    h.type_keys("M-x eglot RET");
    sync(&mut h);
    assert!(h.ed.cur().lsp.is_some(), "{:?}", h.message());
    let mut found = false;
    for _ in 0..40 {
        h.type_keys("M-< C-n C-n C-n C-n C-e C-b C-b C-b M-.");
        if line_col(&h).0 == 1 {
            found = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        sync(&mut h);
    }
    assert!(
        found,
        "sourcekit-lsp: M-. never went to helper: {:?} at {:?}",
        h.message(),
        line_col(&h)
    );
    h.type_keys("M-x eglot-shutdown RET");
}

/// Against a real `typescript-language-server`, if installed: `just lsp-smoke`.
#[test]
#[ignore]
fn smoke_typescript_language_server() {
    let runs = std::process::Command::new("typescript-language-server")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !runs {
        eprintln!("typescript-language-server can't run here; skipped");
        return;
    }
    let mut h = Harness::new().file("tsconfig.json", "{}\n").file(
        "main.ts",
        "function helper(): number {\n  return 1;\n}\nconst x = helper();\nundefinedThing();\n",
    );
    std::fs::create_dir(h.dir.path().join(".git")).unwrap();
    h.type_keys("C-x C-f main.ts RET");
    h.type_keys("M-x eglot RET");
    sync(&mut h);
    assert!(h.ed.cur().lsp.is_some(), "{:?}", h.message());
    let mut found = false;
    for _ in 0..40 {
        h.type_keys("M-< C-n C-n C-n C-e C-b C-b C-b C-b M-.");
        if line_col(&h).0 == 1 {
            found = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        sync(&mut h);
    }
    assert!(found, "tsserver: M-. never went to helper");
    h.type_keys("M-x eglot-shutdown RET");
}

/// Check the server's interpretation of the opened source with a real
/// document symbol request. The response may be flat or hierarchical.
fn smoke_symbols(mut h: Harness, program: &[&str], file: &str) {
    if !std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .any(|dir| dir.join(program[0]).is_file())
    {
        eprintln!("{} unavailable, skipping", program[0]);
        return;
    }
    std::fs::create_dir(h.dir.path().join(".git")).unwrap();
    let cmd = program
        .iter()
        .map(|arg| format!("{arg:?}"))
        .collect::<Vec<_>>()
        .join(" ");
    h = h.set("eglot-server-program", &format!("({cmd})"));
    h.type_keys(&format!("C-x C-f {file} RET"));
    connect(&mut h);
    assert!(h.ed.cur().lsp.is_some(), "{:?}", h.message());
    let sid = server(&h);
    let params = json!({"textDocument":{"uri":uri(&h,file)}});
    let mut last = String::new();
    for _ in 0..12 {
        let reply = noel_core::lsp::request(
            &mut h.ed,
            sid,
            "textDocument/documentSymbol",
            params.clone(),
        );
        last = format!("{reply:?}");
        if reply.is_ok_and(|v| v.to_string().contains("greet")) {
            h.type_keys("M-x eglot-shutdown-all RET");
            return;
        }
        std::thread::sleep(Duration::from_millis(400));
        sync(&mut h);
    }
    panic!("{file} missing greet in document symbols: {last}");
}

#[test]
#[ignore]
fn smoke_ruby_lsp() {
    let h = Harness::new().file(
        "greeting.rb",
        "class Greeting\n  def greet(name)\n    name.upcase\n  end\nend\n",
    );
    smoke_symbols(h, &["ruby-lsp"], "greeting.rb");
}

#[test]
#[ignore]
fn smoke_phpactor() {
    let h = Harness::new().file("composer.json", "{\"name\":\"noel/smoke\"}\n")
        .file("Greeting.php", "<?php\nclass Greeting {\n    public function greet(string $name): string { return $name; }\n}\n");
    smoke_symbols(h, &["phpactor", "language-server"], "Greeting.php");
}

#[test]
#[ignore]
fn smoke_elixir_ls() {
    let h = Harness::new().file("mix.exs", "defmodule Demo.MixProject do\n  use Mix.Project\n  def project, do: [app: :demo, version: \"0.1.0\"]\nend\n")
        .file("lib/demo.ex", "defmodule Demo do\n  def greet(name), do: String.upcase(name)\nend\n");
    smoke_symbols(h, &["language_server.sh"], "lib/demo.ex");
}

// Real servers see entire component files, including unsaved changes.
// Neither the fake server nor the oracle can verify plugin responses.
fn template_request(h: &mut Harness, method: &str, pos: usize) -> Value {
    let sid = server(h);
    let params = noel_core::lsp::position_params(&h.ed, h.ed.current, pos);
    noel_core::lsp::request(&mut h.ed, sid, &format!("textDocument/{method}"), params).unwrap()
}

fn template_project(server: &str, file: &str, src: &str) -> Option<Harness> {
    if noel_core::lsp::programs::executable_find(server).is_none() {
        eprintln!("{server} unavailable, skipping");
        return None;
    }
    let mut h=Harness::new().file(file,src)
        .file("tsconfig.json",r#"{"compilerOptions":{"strict":true,"target":"es2020","moduleResolution":"bundler","module":"esnext"},"include":["**/*"]}"#)
        .file(".herb.yml","framework: actionview\n")
        .file("app/views/posts/_card.html.erb","<p>Details</p>\n");
    std::fs::create_dir(h.dir.path().join(".git")).unwrap();
    connect(&mut h);
    assert!(h.ed.cur().lsp.is_some(), "{server}: {:?}", h.message());
    Some(h)
}

fn expect_diagnostic(h: &mut Harness, text: &str, expected: bool) {
    let cur = h.ed.current;
    for _ in 0..50 {
        noel_core::lsp::poll(&mut h.ed);
        let list = noel_core::lsp::flymake::diagnostics(&mut h.ed, cur);
        if list.iter().any(|d| d.message.contains(text)) == expected {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!(
        "missing diagnostic change for {text:?}: {:?}",
        noel_core::lsp::flymake::diagnostics(&mut h.ed, cur)
    );
}

fn smoke_component(program: &str, file: &str, tag: &str, template: &str) {
    let src = format!(
        "{tag}\nconst user = {{ name: \"Noel\" }};\nconst count: number = \"bad\";\nconsole.log(user.name);\n</script>\n{template}\n"
    );
    let Some(mut h) = template_project(program, file, &src) else {
        return;
    };
    let pos = src.find("user.name").unwrap();
    let hover = template_request(&mut h, "hover", pos + 1);
    assert!(hover.to_string().contains("user"), "{file}: {hover}");
    let definition = template_request(&mut h, "definition", pos + 1);
    assert!(
        definition.to_string().contains(file),
        "{file}: {definition}"
    );
    let completion = template_request(&mut h, "completion", pos + 5);
    assert!(
        completion.to_string().contains("\"name\""),
        "{file}: {completion}"
    );
    expect_diagnostic(&mut h, "not assignable", true);
    let bad = src.find("\"bad\"").unwrap();
    h.ed.replace(bad..bad + 5, "42").unwrap();
    let cur = h.ed.current;
    noel_core::lsp::flush_changes(&mut h.ed, cur);
    expect_diagnostic(&mut h, "not assignable", false);
    h.type_keys("M-x eglot-shutdown-all RET");
}

#[test]
#[ignore]
fn smoke_template_vue() {
    smoke_component(
        "vue-language-server",
        "App.vue",
        "<script setup lang=\"ts\">",
        "<template><p>{{ user.name }}</p></template>",
    );
}

#[test]
#[ignore]
fn smoke_template_svelte() {
    smoke_component(
        "svelteserver",
        "App.svelte",
        "<script lang=\"ts\">",
        "<p>{user.name}</p>",
    );
}

#[test]
#[ignore]
fn smoke_template_erb() {
    let src = "<div><%= render \"posts/card\" %></div>\n<foo>\n";
    let Some(mut h) = template_project(
        "herb-language-server",
        "app/views/posts/index.html.erb",
        src,
    ) else {
        return;
    };
    let at = src.find("card").unwrap();
    let completion = template_request(&mut h, "completion", 1);
    assert!(completion.to_string().contains("\"div\""), "{completion}");
    expect_diagnostic(&mut h, "foo", true);
    let hover = template_request(&mut h, "hover", at);
    assert!(hover.to_string().contains("_card.html.erb"), "{hover}");
    let def = template_request(&mut h, "definition", at);
    assert!(def.to_string().contains("_card.html.erb"), "{def}");
    h.type_keys("M-x eglot-shutdown-all RET");
}

#[test]
fn nix_dart_and_scala_open_sync_and_navigate() {
    for (file, lang_id, src, needle) in [
        (
            "flake.nix",
            "nix",
            "let\n  greet = who: \"Hi ${who}\";\nin\ngreet \"world\"\n",
            "greet \"world\"",
        ),
        (
            "main.dart",
            "dart",
            "String greet(String who) => 'Hi $who';\nvoid main() {\n  greet('world');\n}\n",
            "greet('world')",
        ),
        (
            "Main.scala",
            "scala",
            "object Main:\n  def greet(who: String) = s\"Hi $who\"\n  val msg = greet(\"world\")\n",
            "greet(\"world\")",
        ),
    ] {
        let def_pos = src.find("greet").unwrap();
        let def_line = src[..def_pos].matches('\n').count();
        let def_col = def_pos - src[..def_pos].rfind('\n').map_or(0, |i| i + 1);
        let mut h = harness(
            json!({
                "capabilities": { "definitionProvider": true },
                "responses": {
                    "textDocument/definition": {
                        "uri": "${uri}",
                        "range": range(def_line as u32, def_col as u32, def_line as u32, (def_col + 5) as u32)
                    }
                }
            }),
            file,
            src,
        );
        connect(&mut h);
        let docs = documents(&mut h);
        let d = &docs[uri(&h, file)];
        assert_eq!(d["languageId"], lang_id, "{file}");
        assert_eq!(d["text"], src, "{file}");

        // Navigate `M-.` from call site to definition.
        let call_pos = src.find(needle).unwrap();
        h.ed.set_point(call_pos);
        h.type_keys("M-.");
        assert_eq!(h.point(), def_pos, "{file} M-. target");

        // Synchronize an edit with the server.
        h.type_keys("M-> RET");
        let cur = h.ed.current;
        noel_core::lsp::flush_changes(&mut h.ed, cur);
        sync(&mut h);
        let docs = documents(&mut h);
        assert_eq!(docs[uri(&h, file)]["text"], h.text(), "{file} sync");
        h.type_keys("M-x eglot-shutdown-all RET");
    }
}

#[test]
#[ignore]
fn smoke_nil_nix() {
    let h = Harness::new().file(
        "default.nix",
        "let\n  greet = name: \"Hi ${name}\";\nin\n{\n  inherit greet;\n}\n",
    );
    smoke_symbols(h, &["nil"], "default.nix");
}

#[test]
#[ignore]
fn smoke_dart_language_server() {
    let h = Harness::new()
        .file(
            "pubspec.yaml",
            "name: smoke\nenvironment:\n  sdk: '>=3.0.0 <4.0.0'\n",
        )
        .file(
            "lib/greeting.dart",
            "class Greeting {\n  String greet(String name) => name.toUpperCase();\n}\n",
        );
    smoke_symbols(
        h,
        &["dart", "language-server", "--client-id", "emacs.eglot-dart"],
        "lib/greeting.dart",
    );
}

#[test]
#[ignore]
fn smoke_metals_scala() {
    let h = Harness::new()
        .file("build.sbt", "scalaVersion := \"3.3.1\"\n")
        .file(
            "src/main/scala/Greeting.scala",
            "object Greeting:\n  def greet(name: String): String = name.toUpperCase\n",
        );
    smoke_symbols(h, &["metals"], "src/main/scala/Greeting.scala");
}

#[test]
fn web_data_docs_open_sync_and_navigate() {
    for (file, lang_id, src, def_needle, call_needle) in [
        (
            "pom.xml",
            "xml",
            "<project>\n  <name>demo</name>\n  <ref>demo</ref>\n</project>\n",
            "demo",
            "demo</ref>",
        ),
        (
            "schema.graphql",
            "graphql",
            "type User {\n  id: ID!\n}\ntype Query {\n  user: User\n}\n",
            "User",
            "User\n}",
        ),
        (
            "theme.scss",
            "scss",
            "@mixin pill {\n  color: red;\n}\n.btn {\n  @include pill;\n}\n",
            "pill",
            "pill;",
        ),
        (
            "Card.astro",
            "astro",
            "---\nconst greet = \"Hi\";\n---\n<h1>{greet}</h1>\n",
            "greet",
            "greet}",
        ),
        (
            "schema.prisma",
            "prisma",
            "model User {\n  id Int @id\n}\nmodel Post {\n  author User\n}\n",
            "User",
            "User\n}",
        ),
        (
            "paper.tex",
            "latex",
            "\\section{Intro}\\label{sec:intro}\nSee \\ref{sec:intro}.\n",
            "sec:intro",
            "sec:intro}.",
        ),
        (
            "report.typ",
            "typst",
            "#let greet(x) = [Hi #x]\n#greet(\"world\")\n",
            "greet",
            "greet(\"",
        ),
    ] {
        let def_pos = src.find(def_needle).unwrap();
        let def_line = src[..def_pos].matches('\n').count();
        let def_col = def_pos - src[..def_pos].rfind('\n').map_or(0, |i| i + 1);
        let mut h = harness(
            json!({
                "capabilities": { "definitionProvider": true },
                "responses": {
                    "textDocument/definition": {
                        "uri": "${uri}",
                        "range": range(def_line as u32, def_col as u32, def_line as u32, (def_col + def_needle.len()) as u32)
                    }
                }
            }),
            file,
            src,
        );
        connect(&mut h);
        let docs = documents(&mut h);
        let d = &docs[uri(&h, file)];
        assert_eq!(d["languageId"], lang_id, "{file}");
        assert_eq!(d["text"], src, "{file}");

        let call_pos = src.find(call_needle).unwrap();
        h.ed.set_point(call_pos);
        h.type_keys("M-.");
        assert_eq!(h.point(), def_pos, "{file} M-. target");

        h.type_keys("M-> RET");
        let cur = h.ed.current;
        noel_core::lsp::flush_changes(&mut h.ed, cur);
        sync(&mut h);
        let docs = documents(&mut h);
        assert_eq!(docs[uri(&h, file)]["text"], h.text(), "{file} sync");
        h.type_keys("M-x eglot-shutdown-all RET");
    }
}

#[test]
#[ignore]
fn smoke_tinymist_typst() {
    let h = Harness::new().file(
        "main.typ",
        "= Overview\n#let greet(name) = [Hello, #name!]\n#greet(\"world\")\n",
    );
    smoke_symbols(h, &["tinymist"], "main.typ");
}

#[test]
#[ignore]
fn smoke_texlab_latex() {
    let h = Harness::new().file(
        "main.tex",
        "\\documentclass{article}\n\\begin{document}\n\\section{Intro}\\label{sec:intro}\n\\end{document}\n",
    );
    smoke_symbols(h, &["texlab"], "main.tex");
}

#[test]
fn functional_beam_open_sync_and_navigate() {
    for (file, lang_id, src, def_needle, call_needle) in [
        (
            "Main.hs",
            "haskell",
            "greet x = x\nmain = greet \"hi\"\n",
            "greet",
            "greet \"hi\"",
        ),
        (
            "parser.ml",
            "ocaml",
            "let greet x = x\nlet main = greet \"hi\"\n",
            "greet",
            "greet \"hi\"",
        ),
        (
            "parser.mli",
            "ocaml.interface",
            "type item\nval show : item -> string\n",
            "item",
            "item ->",
        ),
        (
            "core.clj",
            "clojure",
            "(defn greet [x] x)\n(greet \"hi\")\n",
            "greet",
            "greet \"hi\"",
        ),
        (
            "server.erl",
            "erlang",
            "greet(X) -> X.\nmain() -> greet(1).\n",
            "greet",
            "greet(1)",
        ),
        (
            "main.gleam",
            "gleam",
            "pub fn greet(x) { x }\npub fn main() { greet(1) }\n",
            "greet",
            "greet(1)",
        ),
    ] {
        let def_pos = src.find(def_needle).unwrap();
        let def_line = src[..def_pos].matches('\n').count();
        let def_col = def_pos - src[..def_pos].rfind('\n').map_or(0, |i| i + 1);
        let mut h = harness(
            json!({
                "capabilities": { "definitionProvider": true },
                "responses": {
                    "textDocument/definition": {
                        "uri": "${uri}",
                        "range": range(def_line as u32, def_col as u32, def_line as u32, (def_col + def_needle.len()) as u32)
                    }
                }
            }),
            file,
            src,
        );
        connect(&mut h);
        let docs = documents(&mut h);
        let d = &docs[uri(&h, file)];
        assert_eq!(d["languageId"], lang_id, "{file}");
        assert_eq!(d["text"], src, "{file}");

        let call_pos = src.find(call_needle).unwrap();
        h.ed.set_point(call_pos);
        h.type_keys("M-.");
        assert_eq!(h.point(), def_pos, "{file} M-. target");

        h.type_keys("M-> RET");
        let cur = h.ed.current;
        noel_core::lsp::flush_changes(&mut h.ed, cur);
        sync(&mut h);
        let docs = documents(&mut h);
        assert_eq!(docs[uri(&h, file)]["text"], h.text(), "{file} sync");
        h.type_keys("M-x eglot-shutdown-all RET");
    }
}

#[test]
#[ignore]
fn smoke_hls_haskell() {
    let h = Harness::new().file("Main.hs", "greet x = x\nmain = putStrLn (greet \"hi\")\n");
    smoke_symbols(h, &["haskell-language-server-wrapper"], "Main.hs");
}

#[test]
#[ignore]
fn smoke_ocamllsp() {
    let h = Harness::new().file(
        "parser.ml",
        "let greet x = x\nlet () = print_endline (greet \"hi\")\n",
    );
    smoke_symbols(h, &["ocamllsp"], "parser.ml");
}

#[test]
#[ignore]
fn smoke_clojure_lsp() {
    let h = Harness::new().file(
        "core.clj",
        "(ns core)\n(defn greet [x] x)\n(greet \"hi\")\n",
    );
    smoke_symbols(h, &["clojure-lsp"], "core.clj");
}

#[test]
#[ignore]
fn smoke_gleam_lsp() {
    let h = Harness::new().file(
        "main.gleam",
        "pub fn greet(x) { x }\npub fn main() { greet(1) }\n",
    );
    smoke_symbols(h, &["gleam"], "main.gleam");
}

#[test]
fn shell_systems_config_open_sync_and_navigate() {
    for (file, lang_id, src, def_needle, call_needle) in [
        (
            "config.fish",
            "fish",
            "function greet\n    echo hi\nend\ngreet\n",
            "greet",
            "greet\n",
        ),
        (
            "env.nu",
            "nu",
            "def greet [] { echo hi }\ngreet\n",
            "greet",
            "greet\n",
        ),
        (
            "main.odin",
            "odin",
            "package main\ngreet :: proc() {}\nmain :: proc() { greet() }\n",
            "greet",
            "greet()",
        ),
        (
            "shader.frag",
            "glsl",
            "float shade(float x) { return x; }\nvoid main() { shade(1.0); }\n",
            "shade",
            "shade(1.0)",
        ),
        (
            "shader.wgsl",
            "wgsl",
            "fn shade(x: f32) -> f32 { return x; }\nfn main() { _ = shade(1.0); }\n",
            "shade",
            "shade(1.0)",
        ),
        (
            "schema.cue",
            "cue",
            "#Server: { port: int }\nprod: #Server & { port: 80 }\n",
            "#Server",
            "Server &",
        ),
        (
            "policy.rego",
            "rego",
            "package authz\nis_admin if { input.admin }\nallow if { is_admin }\n",
            "is_admin",
            "is_admin }",
        ),
    ] {
        let def_pos = src.find(def_needle).unwrap();
        let def_line = src[..def_pos].matches('\n').count();
        let def_col = def_pos - src[..def_pos].rfind('\n').map_or(0, |i| i + 1);
        let mut h = harness(
            json!({
                "capabilities": { "definitionProvider": true },
                "responses": {
                    "textDocument/definition": {
                        "uri": "${uri}",
                        "range": range(def_line as u32, def_col as u32, def_line as u32, (def_col + def_needle.len()) as u32)
                    }
                }
            }),
            file,
            src,
        );
        connect(&mut h);
        let docs = documents(&mut h);
        let d = &docs[uri(&h, file)];
        assert_eq!(d["languageId"], lang_id, "{file}");
        assert_eq!(d["text"], src, "{file}");

        let call_pos = src.find(call_needle).unwrap();
        h.ed.set_point(call_pos);
        h.type_keys("M-.");
        assert_eq!(h.point(), def_pos, "{file} M-. target");

        h.type_keys("M-> RET");
        let cur = h.ed.current;
        noel_core::lsp::flush_changes(&mut h.ed, cur);
        sync(&mut h);
        let docs = documents(&mut h);
        assert_eq!(docs[uri(&h, file)]["text"], h.text(), "{file} sync");
        h.type_keys("M-x eglot-shutdown-all RET");
    }
}

#[test]
#[ignore]
fn smoke_ols_odin() {
    let h = Harness::new().file(
        "main.odin",
        "package main\ngreet :: proc() {}\nmain :: proc() { greet() }\n",
    );
    smoke_symbols(h, &["ols"], "main.odin");
}

#[test]
#[ignore]
fn smoke_nu_lsp() {
    let h = Harness::new().file("env.nu", "def greet [] { echo hi }\ngreet\n");
    smoke_symbols(h, &["nu"], "env.nu");
}

#[test]
#[ignore]
fn smoke_cue_lsp() {
    let h = Harness::new().file(
        "schema.cue",
        "#Server: { port: int }\nprod: #Server & { port: 80 }\n",
    );
    smoke_symbols(h, &["cue"], "schema.cue");
}

#[test]
#[ignore]
fn smoke_regal_rego() {
    let h = Harness::new().file("policy.rego", "package authz\nallow if { input.admin }\n");
    smoke_symbols(h, &["regal"], "policy.rego");
}

// A single oracle snapshot cannot inspect all modified buffers or their
// individual undo histories after workspace/applyEdit.
#[test]
fn a_bad_second_document_leaves_the_first_untouched() {
    use noel_core::lsp::refactor::apply_workspace_edit;
    use noel_lsp::{path_to_uri, types::WorkspaceEdit};
    let mut h = Harness::new()
        .file("a.txt", "one\n")
        .file("b.txt", "é🦀two\n");
    let a = h.ed.current;
    h.type_keys("C-x C-r b.txt RET");
    let b = h.ed.current;
    let change = |file: &str, edits: Value| {
        json!({
            "textDocument": {"uri": path_to_uri(&h.dir.path().join(file)), "version": null},
            "edits": edits,
        })
    };
    let swap = |start, end| json!({"range":range(0,start,0,end),"newText":"X"});
    let plan = |edits| {
        WorkspaceEdit::from_json(&json!({"documentChanges": [
            change("a.txt",json!([swap(0,3)])), change("b.txt",edits)
        ]}))
    };
    for bad in [
        json!([swap(3, 4)]),
        json!([swap(3, 5), swap(4, 6)]),
        json!([swap(2, 3)]),
        json!([swap(4, 3)]),
    ] {
        assert!(apply_workspace_edit(&mut h.ed, &plan(bad), "test").is_err());
        assert_eq!(h.ed.buf(a).contents(), "one\n");
        assert!(!h.ed.buf(a).is_modified());
        assert_eq!(h.ed.buf(b).contents(), "é🦀two\n");
        h.ed.buf_mut(b).text.set_read_only(false);
    }
    let edits = json!([swap(5,6), swap(3,4), {"range":range(0,3,0,3),"newText":"A"}, {"range":range(0,3,0,3),"newText":"B"}]);
    apply_workspace_edit(&mut h.ed, &plan(edits), "test").unwrap();
    assert_eq!(h.text(), "é🦀ABXwX\n");
    h.type_keys("C-/");
    assert_eq!(h.text(), "é🦀two\n");
    assert_eq!(h.ed.buf(a).contents(), "X\n");
    h.type_keys("C-x b a.txt RET C-/");
    assert_eq!(h.text(), "one\n");
}

// A batch snapshot cannot observe which earlier filesystem operation
// succeeded when a later operation in the same workspace edit fails.
#[test]
fn partial_resource_failure_names_the_failed_step_and_completed_count() {
    use noel_core::lsp::refactor::apply_workspace_edit;
    use noel_lsp::types::WorkspaceEdit;
    let mut h = Harness::new()
        .set("refactor-confirmation", "nil")
        .file("keep.txt", "keep\n");
    let edit = WorkspaceEdit::from_json(&json!({"documentChanges":[
        {"kind":"create", "uri":uri(&h,"first.txt")},
        {"kind":"create", "uri":uri(&h,"keep.txt")},
        {"kind":"delete", "uri":uri(&h,"first.txt")}
    ]}));
    let err = apply_workspace_edit(&mut h.ed, &edit, "test")
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("after 1 of 3") && err.contains("keep.txt"),
        "{err}"
    );
    assert!(h.dir.path().join("first.txt").exists());
    assert_eq!(
        std::fs::read_to_string(h.dir.path().join("keep.txt")).unwrap(),
        "keep\n"
    );
}

// rust-analyzer pushes cargo check failures independently of its pull
// diagnostics. The batch oracle cannot control interleaved notifications.
#[test]
fn pushed_and_pulled_diagnostics_have_separate_lifetimes() {
    use noel_core::lsp::flymake::{diagnostics, published, pulled};
    let mut h = harness(json!({}), "main.go", GO);
    connect(&mut h);
    let b = h.ed.current;
    let sid = server(&h);
    let path = uri(&h, "main.go");
    let push = |h: &mut Harness, list: Value| {
        published(
            &mut h.ed,
            sid,
            serde_json::from_value(json!({
                "uri":path,"version":0,"diagnostics":list
            }))
            .unwrap(),
        );
    };
    let pull = |h: &mut Harness, list: Value| {
        pulled(&mut h.ed, sid, b, 0, json!({"kind":"full","items":list}));
    };
    let d = json!({"message":"undefined","range":range(0,0,0,3)});
    push(&mut h, json!([d]));
    pull(&mut h, json!([]));
    assert_eq!(diagnostics(&mut h.ed, b).len(), 1);
    pull(&mut h, json!([d]));
    assert_eq!(diagnostics(&mut h.ed, b).len(), 1);
    push(&mut h, json!([]));
    assert_eq!(diagnostics(&mut h.ed, b).len(), 1);
    push(&mut h, json!([{"message":"other","range":range(0,0,0,3)}]));
    assert_eq!(diagnostics(&mut h.ed, b).len(), 2);
    pull(&mut h, json!([]));
    assert_eq!(diagnostics(&mut h.ed, b)[0].message, "other");
    push(&mut h, json!([]));
    assert!(diagnostics(&mut h.ed, b).is_empty());
}

// The batch oracle manages a single file. Verify the connections list
// and shutdown across servers for two languages, preserving both logs.
#[test]
fn shutdown_preserves_logs_for_both_languages() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "lsp_shutdown_keep_logs");
    let mut h = harness(json!({}), "main.go", GO).file("util.py", "pass\n");
    connect(&mut h);
    h.type_keys("C-x C-f util.py RET");
    connect(&mut h);
    assert_eq!(h.ed.lsp.servers.len(), 2);
    let logs: Vec<_> = h.ed.lsp.servers.values().map(|s| s.events).collect();
    h.type_keys("M-x eglot-list-connections RET");
    let list = h.ed.find_buffer("*EGLOT connections*").unwrap();
    let text = h.ed.buf(list).contents();
    assert_eq!(text.matches("running").count(), 2, "{text}");
    assert!(
        text.contains("python-ts-mode") && text.contains("go-ts-mode"),
        "{text}"
    );
    h.type_keys("C-u M-x eglot-shutdown-all RET");
    assert!(h.ed.lsp.servers.is_empty());
    for log in logs {
        assert!(h.ed.buf(log).contents().contains("shutdown"));
    }
    h.type_keys("M-x eglot-list-connections RET");
    assert_eq!(
        h.message().as_deref(),
        Some("[eglot] No active EGLOT connections")
    );
}

// A final snapshot cannot distinguish an abandoned hover from a
// second response, or check the pending-request mode-line count.
#[test]
fn forget_hover_then_request_documentation_again() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "lsp_forget_hover");
    let script = json!({
        "capabilities": {"hoverProvider": true},
        "responses": {"textDocument/hover": {"$seq": [
            {"$delay": 750, "result": {"contents": "stale docs"}},
            {"contents": "fresh docs"}
        ]}},
    });
    let mut h = harness(script, "main.go", GO);
    connect(&mut h);
    let main = h.ed.current;
    noel_core::lsp::eldoc::idle(&mut h.ed);
    assert!(
        noel_core::lsp::mode_line(&h.ed, main)
            .unwrap()
            .0
            .contains("/1]")
    );
    h.type_keys("M-x eglot-forget-pending-continuations RET");
    assert!(
        !noel_core::lsp::mode_line(&h.ed, main)
            .unwrap()
            .0
            .contains("/1]")
    );
    sync(&mut h);
    h.type_keys("M-x eldoc-doc-buffer RET");
    assert!(h.ed.find_buffer("*eldoc*").is_none());
    noel_core::lsp::eldoc::idle(&mut h.ed);
    sync(&mut h);
    h.type_keys("M-x eldoc-doc-buffer RET");
    assert_eq!(h.ed.current, main);
    let doc = h.ed.find_buffer("*eldoc*").unwrap();
    assert_eq!(h.ed.buf(doc).contents(), "fresh docs");
    assert!(h.ed.buf(doc).is_read_only());
}

// Both source buffers must remain untouched when the second prompt is
// cancelled. Batch snapshots show only the selected listing.
#[test]
fn cancel_replace_in_reference_listing() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "lsp_cancel_xref_replace");
    let script = json!({
        "capabilities": {"referencesProvider": true},
        "responses": {"textDocument/references": [
            {"uri": "${uri}", "range": range(3, 1, 3, 4)},
            {"uri": "${file:other.go}", "range": range(0, 5, 0, 8)}
        ]},
    });
    let mut h = harness(script, "main.go", GO).file("other.go", "func foo() {}\n");
    let main = h.ed.current;
    connect(&mut h);
    h.type_keys("C-n C-n C-n C-f M-? r foo RET bar C-g");
    assert_eq!(h.ed.cur().name, "*xref*");
    assert_eq!(h.message().as_deref(), Some("Quit"));
    assert_eq!(h.ed.buf(main).contents(), GO);
    assert!(!h.ed.buf(main).is_modified());
    assert!(h.ed.find_buffer("other.go").is_none());
    // Retrying from the same listing can finish after one replacement.
    h.type_keys("r foo RET bar RET .");
    assert_eq!(h.ed.current, main);
    assert_eq!(h.text(), GO.replace("foo", "bar"));
    assert!(h.ed.find_buffer("other.go").is_none());
    h.type_keys("C-/");
    assert_eq!(h.text(), GO);
    assert!(!h.ed.cur().is_modified());
}

// With a replacement that extends the old word, the pinned Eglot can
// clear the modified flag on redo even though the file still needs saving.
#[test]
fn refactor_redo_still_needs_saving() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "refactor_redo_still_needs_saving");
    let before = "package main\n\nfunc main() {\n\tfoo()\n}\n";
    let edit = json!({"range": range(3, 1, 3, 4), "newText": "fooX"});
    let script = json!({
        "capabilities": {"codeActionProvider": true},
        "responses": {"textDocument/codeAction": [{
            "title": "Extend name", "kind": "source.fixAll",
            "edit": {"changes": {"${uri}": [edit]}}
        }]}
    });
    let mut h = harness(script, "main.go", before);
    connect(&mut h);
    h.type_keys("C-n C-n C-n C-f M-x refactor-fix-all RET C-/");
    assert_eq!(h.text(), before);
    assert!(!h.ed.cur().is_modified());
    h.type_keys("C-?");
    assert_eq!(h.text(), before.replace("foo", "fooX"));
    assert!(h.ed.cur().is_modified());
    let path = h.dir.path().join("main.go");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    h.type_keys("C-x C-s");
    assert_eq!(std::fs::read_to_string(path).unwrap(), h.text());
    assert!(!h.ed.cur().is_modified());
}
