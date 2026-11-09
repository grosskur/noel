# noel design

Status: draft. Last updated 2026-11-08. Companion document: [roadmap.md](roadmap.md).

## 1. Summary

noel is a terminal-only text editor written in Rust that behaves like GNU
Emacs run as `emacs -nw`: out of the box like `emacs -Q`, with the
tree-sitter modes, and configured as an init file would configure it. It
reproduces
Emacs's editing model (buffers, windows, point and mark, the kill ring, undo,
the minibuffer, keymaps, prefix arguments) and adds tree-sitter based
highlighting, indentation and structural motion for the languages the author
works in, plus a development workflow built around format-on-save and
`M-x compile`.

noel has no Emacs Lisp, and is named for it: "noel" stands for "NO Emacs
Lisp". Commands are Rust functions, configuration is a TOML file, and the
behavior of real Emacs is the specification: where this document is silent,
noel does what the oracle Emacs does: GNU Emacs master at a pinned commit
(§4).

## 2. Goals and non-goals

### 2.1 Goals

1. **Muscle-memory compatibility** with Emacs `-nw` for every command in
   the roadmap's command inventory: same keys, same results, including the
   subtle parts (kill appending, undo chaining, isearch exit rules, scrolling).
2. **Code awareness** via tree-sitter for the languages in §15.1:
   highlighting, indentation, comments, paren matching, sexp and defun motion.
3. **Development workflow**: format-on-save, `M-x compile` with error
   navigation, shell commands.
4. **Fast and robust**: no perceptible keystroke latency on files up to 10 MB;
   no lost work on a crash or a killed terminal.
5. **One static binary** with grammars and queries compiled in.

### 2.2 Non-goals

- Emacs Lisp, Emacs packages, or anything that requires an interpreter.
- GUI support, multiple frames, menus, tool bars, images.
- Mouse support.
- Bidirectional text, input methods (LEIM), coding systems other than UTF-8.
- TRAMP, package management, Customize, Info, Org, Gnus.
- Emacs features the author doesn't use: Dired, `M-x shell`, VC, `M-x man`,
  `M-x grep`, `occur`, registers, rectangles, bookmarks, persistent
  minibuffer history.
- File locking (`.#file` symlinks) and backup files (`file~`).
- Byte-for-byte reproduction of Emacs's display engine. The goal is that
  screens look the same to a person, not that escape sequences match.

### 2.3 Compatibility target: `emacs -Q`, with tree-sitter modes

noel's built-in defaults are `emacs -Q`'s: the oracle Emacs's own defaults,
on a terminal. Preferences go in the config (§20), as they would go in an
init file, and `just config-diff` checks a config against the Emacs config
it was written from. The recorders run `emacs -Q` too, made deterministic
(no backup files, a fixed `compile-command`, every buffer in text mode
unless a case names a mode) but otherwise as it comes. noel differs from
`emacs -Q` where it doesn't have what Emacs has, and in its modes:

| `emacs -Q` | noel |
|---|---|
| Menu bar, splash screen, `*scratch*` in `lisp-interaction-mode` | None: noel starts in `*scratch*`, in text mode, as it has no Lisp, or the named files. |
| Classic modes for Python, JavaScript, JSON, TOML, shell scripts and C, and fundamental-mode for protobuf, Terraform, Bazel and justfiles | Emacs's tree-sitter modes, as `treesit-auto` picks them; where Emacs has none, the modes of the packages the author uses (`protobuf-ts-mode`, `terraform-mode`, `bazel-mode`) and noel's own for justfiles (§15). The recorders open files in the same modes (`tests/author.el`). |
| Backup and lock files | None (§2.2). |
| Recursive minibuffers, with `enable-recursive-minibuffers` | None: a command can't use the minibuffer while it is active. |
| `go-ts-mode` leaves a block's statements after its first where they are, as its rules predate the Go grammar's `statement_list` | Indents them a level in, as gofmt does (§15.5). |

So, as in `emacs -Q`: tabs are 8 columns wide and indentation uses them
(`indent-tabs-mode`), except where a mode says otherwise (Python, Rust and
YAML use spaces); long lines continue on the next screen line; questions
that Emacs asks with `yes-or-no-p` want `yes` or `no` typed out;
`upcase-region` and `downcase-region` ask before they run, being disabled
commands (§9.2); two `main.go`s are `main.go<a>` and `main.go<b>`;
saving a text or code buffer adds a final newline
(`mode-require-final-newline`); and nothing is formatted on saving until
the config says how (§19).

## 3. Design principles

1. **Emacs is the spec.** When unsure, do what the oracle Emacs does, and add a test
   that checks it against real Emacs (§24.4).
2. **The core is independent of the terminal.** Everything except the
   `noel-tty` crate runs and is tested without a terminal. Redisplay produces
   a grid of cells; the terminal layer only draws grids.
3. **Byte offsets everywhere.** Positions are byte offsets into UTF-8 text.
   Character counts and display columns are computed when displayed, never
   stored.
4. **One mutation path.** All buffer changes go through `Text::replace`, which
   updates the rope, markers, undo list, syntax tree and change log together.
5. **The main thread never waits on I/O.** Subprocesses, formatters and slow
   work run on other threads. When a command must wait (formatting before a
   save), `C-g` still interrupts it.
6. **Own the parts that define the feel.** Display, keymaps, commands and the
   minibuffer are written from scratch. Libraries are used for the rope,
   parsing, regex, and terminal I/O.
7. **Use Emacs's names.** Commands and settings keep their Emacs names
   (`kill-line`, `fill-column`), so the Emacs manual and source can be
   searched directly.

## 4. Reference material

| Source | Use |
|---|---|
| `third_party/emacs/` | Emacs source snapshot, version 32.0.50 (development), commit `2f9a4fde` on master (`third_party/emacs-version.txt`). Read-only. Read it to understand behavior: `lisp/simple.el` (editing commands, kill ring, undo), `lisp/isearch.el`, `lisp/replace.el`, `lisp/window.el`, `lisp/minibuffer.el`, `lisp/files.el`, `lisp/progmodes/compile.el`, `lisp/bindings.el` (default keys), `lisp/faces.el` and `lisp/font-lock.el` (colors), `lisp/progmodes/*-ts-mode.el` (how Emacs's tree-sitter modes behave; never translated, see Licensing), `src/cmds.c`, `src/keyboard.c`, `src/xdisp.c`, `src/window.c`. |
| `/opt/bin/emacs` | The oracle Emacs (§24.4): the snapshot's commit, built with tree-sitter by `just install-emacs` into `/opt/emacs-REV`. Every recording comes from it, and the recipes fail if it isn't the pinned commit. To move to a newer commit, change `third_party/emacs-version.txt`, run `just install-emacs` and re-record. |
| Helix (`helix-editor/helix`) | Prior art for a Rust terminal editor built on ropey, tree-sitter and termina. Its `runtime/queries` are a source of highlight queries (MPL-2.0). |

**Licensing.** noel is MIT-licensed (`LICENSE`), and no Emacs code is copied into it (D12).
Emacs is GPL-3.0-or-later, so its source is read only to understand behavior.
Nothing in it is copied or translated into noel, including the
`treesit-simple-indent-rules` tables and font-lock queries in the
`*-ts-mode.el` files. noel's indentation and highlighting rules are written
from scratch against each grammar's node types, and checked against
observable behavior: the formatter round trips (§24.6) and Emacs itself.
What noel does reproduce is Emacs's interface: key bindings, command and
setting names, default values, face colors and message texts. Helix queries
are MPL-2.0, a file-level copyleft, so any copied query file keeps its
license header. The vendored tree-sitter grammars (§15.1) are MIT and keep
their own `LICENSE` files.

**Agent instructions.** `third_party/emacs/` contains `CLAUDE.md` and
`AGENTS.md` written for Emacs contributors. They do not apply to noel. The
top-level `AGENTS.md` must say that `third_party/` is read-only reference
material.

## 5. Key decisions

| # | Decision | Rationale | Revisit if |
|---|---|---|---|
| D1 | No Emacs Lisp. Commands are Rust; config is TOML. | Elisp compatibility is most of Emacs's size and the reason Remacs stalled. | A real need for user scripting appears; then embed an existing language (e.g. Steel), not elisp. |
| D2 | Terminal only, one frame. | Matches how the author uses Emacs. | Never. |
| D3 | `ropey` 2.x from the `2.x` git branch, pinned in `Cargo.lock`. | Byte-based indexing matches tree-sitter and regex; line-break type is chosen per call. The branch has fixes not yet on crates.io. | 2.x stalls or has a blocking bug. Fallback: ropey 1.6 with `default-features = false`. |
| D4 | Official `tree-sitter` crate plus our own highlighter. Not `tree-house`, not `tree-sitter-highlight`. | `tree-house` requires ropey 1.6. `tree-sitter-highlight` needs the whole source as one slice. Our highlighter only needs captures over the visible range. | We need language injections for many languages. |
| D5 | Grammars linked statically from crates.io grammar crates, or, where no crate works with tree-sitter 0.27 or noel changes the grammar, vendored in `crates/noel-syntax/grammars/` and regenerated with a pinned tree-sitter CLI (§15.1). Queries vendored in `runtime/queries/` and compiled in, with a runtime override directory. | One binary; queries can be tuned without rebuilding. | — |
| D6 | `termina` for terminal I/O, behind the `noel-tty` crate. Our own cell grid and diff. No ratatui. | We need precise control of escapes (scroll regions, underline styles, OSC 52, synchronized output). Ratatui's widgets do not fit Emacs's display. | termina is abandoned; switch to crossterm behind the same interface. |
| D7 | Editor state owned by one thread; workers communicate over one `std::sync::mpsc` channel. No async runtime. | Simple, deterministic, easy to test. | An LSP client gets awkward (unlikely; threads work fine there too). |
| D8 | Commands are named Rust functions with doc strings, registered in a table. Keymaps refer to command names. | Gives `M-x`, `C-h k`, aliases, and config-file bindings for free. | — |
| D9 | Prompts run a nested command loop, as Emacs's `read-from-minibuffer` does. | Lets commands be written top to bottom (`let f = ed.read_file_name(..)?`). | — |
| D10 | Formatter output is applied as a minimal diff. | Keeps point, mark, window positions and undo history intact, as `gofmt-before-save` does. | — |
| D11 | Subprocesses use pipes, not PTYs, in v1. | Simpler; tools produce plain output. | Tools that buffer when not on a tty cause problems. |
| D12 | MIT license. No Emacs code is copied or translated, including indentation rules. | The author's choice. Emacs is GPL-3.0-or-later, so behavior is matched through tests, not code. | — |

## 6. Dependencies

| Crate | Version | Used for |
|---|---|---|
| `ropey` | git `2.x` (`dd48740`), features `metric_lines_lf`, `metric_chars`, `simd` | Text storage. Add `metric_utf16` when LSP arrives. |
| `tree-sitter` | 0.27 | Parsing and queries. |
| `streaming-iterator` | 0.1 | Iterating query matches (tree-sitter 0.27 API). |
| `tree-sitter-*` | §15.1 | Grammars. All use `tree-sitter-language` 0.1 and work with tree-sitter 0.27. |
| `tree-sitter-language` | 0.1 | The handle to a vendored grammar (§15.1). |
| `cc` | 1 (build) | Compiling the vendored grammars' parsers. |
| `regex-cursor` | 0.1.5, `default-features = false, features = ["perf-inline"]` | Regex search over rope chunks. |
| `termina` | 0.4 | Terminal I/O (`noel-tty` only). |
| `unicode-width`, `unicode-segmentation` | current | Display width, grapheme clusters. |
| `similar` | current | Line diffs for formatter output. |
| `slotmap` | current | Generational IDs for buffers, windows, markers. |
| `compact_str` | current | Grapheme storage in screen cells. |
| `anyhow` | current | Internal errors (`CmdError::Internal`). |
| `serde`, `toml` | current | Configuration. |
| `rustix` | current | `kill(SIGSTOP)` for suspend, process groups. |
| `signal-hook` | current | `SIGHUP`, `SIGTERM`, `SIGCONT` delivery as events. |
| `insta`, `proptest` (dev) | current | Snapshot and property tests. |
| `vt100` (dev) | current | Parsing real Emacs output in the terminal oracle (§24.5). |

Considered and rejected: ropey 1.x (char indexing, line-break feature flags
that other crates can change), `tree-house` (needs ropey 1.6),
`tree-sitter-highlight` (needs a contiguous source slice), `ratatui` (D6),
`crossterm` (kept as fallback), `tokio` (§D7), `fancy-regex` (only needed for
backreferences; see §8.6).

## 7. Workspace layout

```
noel/
├── Cargo.toml            workspace
├── crates/
│   ├── noel-text/        rope wrapper, positions, markers, undo, Emacs regex, search
│   ├── noel-syntax/      grammars, queries, parsing, highlight spans, indent, structure
│   ├── noel-core/        Editor, buffers, windows, keys, keymaps, commands,
│   │                     minibuffer, redisplay → Grid, processes, config
│   ├── noel-tty/         termina: setup/teardown, input → Key, Grid diff → escapes
│   └── noel/             binary: CLI, event loop wiring, signals
├── runtime/queries/<lang>/{highlights,indents}.scm
├── tests/oracle/         Emacs differential test cases and harness.el
├── justfile              development commands (§25)
├── docs/                 design.md, roadmap.md
├── README.md             overview, building and usage
├── LICENSE               MIT
└── third_party/emacs/    read-only reference
```

Dependency direction: `noel` → `noel-tty` → `noel-core` → `noel-syntax` →
`noel-text`. `noel-core` must never depend on `termina`. `Grid` and `Key`
are defined in `noel-core` and translated by `noel-tty`.

`noel-syntax` is its own crate because compiling the grammars' C sources is
the slowest part of a clean build. Keeping it separate means changes to
the core don't recompile them.

## 8. Text model (`noel-text`)

### 8.1 Positions

- A position is a `usize` byte offset that lies on a UTF-8 character
  boundary. This is checked at every API entry, in release builds too (§22).
- A line ends at LF only (`LineType::LF`). Form feed (`^L`), vertical tab,
  NEL, U+2028 and lone CR are ordinary characters, as in Emacs.
- Tree-sitter gets `Point { row, column }` where `column` is a byte offset
  within the line.
- Display columns (tabs, wide characters) are computed by redisplay and by
  column-aware commands (`C-n` goal column, `M-g TAB`, `current-column`).
- Character indices are only computed for the few places Emacs shows them:
  `C-x =` (`point=1234 of 5678`), `M-g c` (`goto-char`), and the oracle
  harness, which converts Emacs's 1-based character positions.

### 8.2 The edit primitive

```rust
impl Text {
    /// The only way to change text. Replaces `range` with `new`.
    pub fn replace(&mut self, range: Range<usize>, new: &str) -> Result<EditId, TextError>;
}
```

In order, `replace`:

1. Checks the range is valid and on character boundaries, and that the
   buffer is not read-only (`TextError::ReadOnly` becomes Emacs's
   "Buffer is read-only: #<buffer x>").
2. Computes tree-sitter points for `start` and `old_end` *before* changing
   anything.
3. Records undo entries (§8.4).
4. Updates the rope.
5. Adjusts markers (§8.3).
6. Appends an `Edit { start, old_end, new_end, start_point, old_end_point,
   new_end_point, tick }` to the change log.
7. Increments the modification tick.

Consumers read the change log by tick: the syntax layer (tree edits),
redisplay (what to redraw), lazy highlight (stale matches), compilation
(error positions). Nothing else may change the rope, with one exception:
loading a file replaces the whole rope with `Text::reset`, which records no
undo, clears the undo history, moves every marker to the start, and logs one
edit covering the whole text.

### 8.3 Markers

A marker is a position that moves with edits: point, mark, the mark ring,
window points and window starts, isearch's start, compilation error
locations, the yank range.

```rust
pub struct Marker { pos: usize, insertion: Insertion /* StayBefore | Advance */ }
```

Markers live in a `SlotMap<MarkerId, Marker>` per buffer, and each edit
adjusts them all, which is linear in the number of markers. That is fine
because there are dozens, not thousands. The rules are Emacs's:

- A marker before the edit doesn't move.
- A marker after the replaced range shifts by `new_end - old_end`.
- A marker inside a deleted range moves to `start`.
- A marker exactly at an insertion point stays before the new text, unless
  its insertion type is `Advance`.

Point is handled by the inserting command (insertion moves point), not by
the marker type. Markers are freed explicitly. Leaked markers are detected
in debug builds when the buffer is dropped.

### 8.4 Undo

noel reproduces Emacs's linear undo list exactly, because users notice when
undo behaves differently.

```rust
enum UndoEntry {
    Boundary,
    Insert { start: usize, end: usize },   // undone by deleting start..end
    Delete { at: usize, text: String },    // undone by inserting text at `at`
    PointBefore(usize),                    // point before the change group
    FirstChange { saved_tick: u64 },       // undoing this clears the modified flag
}
```

- The command loop adds a `Boundary` before each command that changes the
  buffer.
- **Amalgamation**: consecutive `self-insert-command`s, and consecutive
  `delete-char`/`delete-backward-char`s, share one group of up to 20 commands
  (`amalgamating-undo-limit`). This works by removing the boundary that was
  just added, as `undo-auto-amalgamate` does.
- **`undo`**: if the previous command was not `undo`, start a new undo
  sequence at the end of the list. Each `undo` applies entries back to the
  next boundary. Applying an entry is a normal `replace`, so it is recorded
  in the list itself, which is what makes "undo the undo" (redo) work after
  any other command breaks the chain. `C-g` breaks the chain too.
- **`undo-redo`** (`C-?`, `C-M-_`): undoes only previous undos. It needs a map
  from undo-generated groups to the groups they undid, like Emacs's
  `undo-equiv-table`.
- **Size limits**: trim the oldest groups, at boundaries only, past
  `undo-limit` (160 000 bytes) or `undo-strong-limit` (240 000).
- Special buffers (`*compilation*`, `*Messages*`, the minibuffer history)
  have undo disabled.
- Undo within the region (`undo` with an active region) is not planned.

### 8.5 Kill-related primitives

`noel-text` gives plain range deletion and extraction. The kill ring and its
append rules belong to `noel-core` (§9.4) because they depend on
`last-command`.

### 8.6 Search and Emacs regex syntax

Search runs directly on the rope using `regex-cursor`. A small adapter (about
20 lines, verified) implements `regex_cursor::Cursor` over ropey 2's
`ChunkCursor`. Literal searches (isearch, `query-replace`) compile an escaped
pattern through the same path.

**Backward search** (`C-r`, `re-search-backward`) means finding the match
that starts nearest before point. Search forward within a window
`[pos - n, pos)`, keep the last match that starts there, and double `n` until
one is found or the buffer start is reached.

**Emacs regex translation.** Users type Emacs regex syntax, which is
translated to `regex-syntax` 0.8 syntax:

| Emacs | Rust | Notes |
|---|---|---|
| `\(` `\)` `\(?:` | `(` `)` `(?:` | |
| `\{m,n\}` | `{m,n}` | |
| `\<` `\>` | `\<` `\>` | Supported by regex-cursor (verified). Rust's word characters include `_`, Emacs's don't. |
| `\_<` `\_>` | `\b{start}` `\b{end}` | Symbol boundaries. Close match in programming modes, where `_` is a symbol character. |
| `\b` `\B` | `\b` `\B` | |
| `\w` `\W` | `[\p{Alphabetic}\p{M}\p{Nd}]` and its negation | Excludes `_`, like Emacs. |
| `\s-` `\sw` `\s_` `\s.` | whitespace / word / symbol / punctuation classes | Other syntax classes are a translation error in v1. |
| `` \` `` `\'` | `\A` `\z` | |
| `^` `$` | `(?m)^` `(?m)$` | Special only where Emacs treats them as special (start of pattern or after `\(`, `\|`, newline); literal elsewhere. |
| `[[:alpha:]]` etc. | same | Rust's POSIX classes are ASCII-only; Emacs's are Unicode-aware. Translate to `\p{..}` classes. |
| `*?` `+?` `??` | same | |
| `\1`–`\9` | — | Backreferences. Error in v1. A later fallback could run `fancy-regex` on a materialized region. |
| `\=` (point), `\cC` (category) | — | Error. |

Two rules don't fit in the table. Emacs alternation, backslash-pipe, becomes
a bare pipe. Characters that are special in Rust but literal in Emacs
(parentheses, the pipe, braces) are escaped with a backslash.

**Case folding** follows Emacs: `case-fold-search` is on, and with
`search-upper-case 'not-yanks`, a typed uppercase letter makes the search
case-sensitive (text yanked into isearch doesn't count). Replacement
strings support `\&`, `\N` and `\\`. `\,(...)` and `\?` are errors. With
`case-replace` on, replacing a match that is all caps or capitalized
preserves that case.

The translator is tested against Emacs directly: a corpus of patterns and
texts searched with `re-search-forward` in batch Emacs, plus generated
patterns (§24.2).

## 9. Editor model (`noel-core`)

### 9.1 The editor

```rust
pub struct Editor {
    buffers: SlotMap<BufferId, Buffer>,
    buffer_mru: Vec<BufferId>,          // C-x b default, list-buffers order
    windows: WindowTree,                // §13.1
    selected: WindowId,
    minibuffer: MinibufferState,        // §12
    echo: EchoArea,
    kill_ring: KillRing,
    commands: CommandRegistry,          // §11.1
    keymaps: Keymaps,                   // §10.3
    settings: Settings,                 // §9.3
    languages: LanguageRegistry,        // §15.1
    faces: FaceTable,                   // §13.5
    processes: ProcessTable,            // §18
    histories: Histories,
    macros: MacroState,
    timers: Timers,
    events: Sender<Event>,              // handed to worker threads
    last_command: Option<CommandId>,
    this_command: Option<CommandId>,
}
```

### 9.2 Buffers

```rust
pub struct Buffer {
    name: String,                       // unique: "main.go", "main.go<2>", "*scratch*"
    text: Text,                         // rope + markers + undo + change log
    kind: BufferKind,                   // File, Scratch, Messages, Minibuffer, Compilation, Special
    file: Option<FileInfo>,             // path, mtime, size, eol, bom, mode bits
    default_directory: PathBuf,         // for C-x C-f, compile, shell commands
    language: Option<LanguageId>,       // None = text mode
    syntax: Option<SyntaxState>,        // tree, pending edits (§15.3)
    point: MarkerId,                    // used when no window shows the buffer
    mark: Option<MarkerId>,
    mark_active: bool,
    mark_ring: VecDeque<MarkerId>,      // mark-ring-max 16
    read_only: bool,
    saved_tick: u64,                    // modified = text.tick() != saved_tick
    local: LocalSettings,               // buffer-local overrides
    overlays: Overlays,                 // faces over ranges (§13.5)
}
```

Buffer names follow `uniquify-buffer-name-style`. With Emacs's
`post-forward-angle-brackets`, visiting a second `main.go` from another
directory names both buffers `main.go<dir>`, using the shortest directory
suffix that tells them apart; `forward` makes them `dir/main.go`, and nil
leaves the second `main.go<2>`. Non-file buffers with the same name get
`<2>`, `<3>`. Killing a file buffer that has unsaved changes asks
`Buffer main.go modified; kill anyway? (yes/no/save and then kill) `,
reading the answer with completion, as the oracle Emacs's
`read-multiple-choice` does in its long form; `RET`, no answer, saves and
kills, as `kill-buffer` takes anything but yes and no. With
`use-short-answers`, it asks `(yes, no, save and then kill, ?): ` instead,
each answer's key highlighted: `y` kills, `n` keeps, `s` saves first; `?`
or `C-h` lists the answers in `*Multiple Choice Help*`; another key rings
the bell, lists them and says `Invalid choice`. Before that, a buffer with
a running process asks `Buffer "*compilation*" has a running process;
kill it? (yes or no) `; killing it sends the process's group `SIGHUP`,
and the process's sentinel still runs when it ends.

**Disabled commands**: as in `emacs -Q`, `upcase-region` and
`downcase-region` ask before they run. `*Disabled Command*` shows how the
command was invoked and the first paragraph of its documentation, and
`Use this command? (no, yes, SPC (space bar) only once, ! use and enable
all): ` asks, as novice.el does: `n` or `C-g` runs nothing, `y` enables
the command for the session, `SPC` runs it once, and `!` enables every
disabled command for the session (`disabled-command-function` nil, which
also turns the question off from the start). With a user config, `y`
then asks `Enable command for future editing sessions also? (y or n)`,
and yes records it in the config's `[disabled-commands]` (§20), keeping
the rest of the file as it is; so do `M-x enable-command` and `M-x
disable-command`, as Emacs's write the init file. Started with `-q`,
they refuse to, as Emacs does, rather than lose the config's settings.

Built-in special buffers: `*scratch*` (text mode, since there is no Lisp),
`*Messages*`, `*Completions*`, `*compilation*`,
`*Shell Command Output*`, `*Buffer List*`, `*Help*`, and per-formatter error
buffers.

### 9.3 Settings ("variables")

Emacs variables become a typed registry:

```rust
pub struct SettingSpec {
    name: &'static str,        // "fill-column"
    doc: &'static str,
    kind: SettingKind,         // Bool, Int{min,max}, String, Enum(&[..]), Command
    scope: Scope,              // Global, or PerBuffer (may vary by language and buffer)
    default: Value,
}
```

Lookup order for per-buffer settings, highest priority first:

1. Value set in the buffer at runtime (`M-x set-variable`).
2. Project config.
3. User config for the language, as a mode hook would set it.
4. Built-in language default: what the Emacs mode sets locally, which
   beats an init file's `setq-default`. `require-final-newline` in text
   and programming modes is `mode-require-final-newline`'s value.
5. User config, global.
6. Built-in default.

`C-h v` shows the value, where it came from, and the doc string. Code reads
settings through typed accessors (`buf.setting::<FillColumn>()`), never by
string name.

The roadmap lists the initial settings. They include `fill-column`,
`tab-width`, `indent-tabs-mode`, `indent-offset`, `truncate-lines`,
`truncate-partial-width-windows`, `scroll-conservatively`, `scroll-margin`,
`scroll-preserve-screen-position`, `next-screen-context-lines`,
`case-fold-search`, `search-upper-case`, `case-replace`, `kill-ring-max`,
`require-final-newline`, `auto-save-interval`, `auto-save-timeout`,
`compile-command`, `compilation-read-command`, `compilation-ask-about-save`,
`compilation-window-height`, `split-height-threshold`,
`split-width-threshold`, `comment-column`, `show-paren-mode`,
`mode-require-final-newline`, `uniquify-buffer-name-style`,
`line-number-mode`, `column-number-mode`, `display-time-mode`,
`electric-indent-mode`, `large-file-warning-threshold`,
`frame-background-mode`, `noel-format-timeout`, and
`noel-osc52-clipboard`.

### 9.4 Kill ring and clipboard

- Holds up to `kill-ring-max` (120) strings.
- **Appending**: if the previous command was a kill command (command flag
  `KILL`), a forward kill (`C-k`, `M-d`, `C-w`) appends to the newest entry
  and a backward kill (`M-DEL`) prepends. Otherwise a new entry is pushed.
  `C-M-w` (`append-next-kill`) forces appending.
- **The yank pointer** marks the entry that `C-y` inserts. Every new kill
  resets it to the newest entry, and `M-y` moves it. So after `C-y M-y`, a
  later `C-y` inserts the same older entry again, not the newest kill
  (verified).
- **`yank`** (`C-y`) inserts the entry at the yank pointer, sets the mark at
  the start of the inserted text without activating it, and leaves point
  after it. `C-u C-y` swaps point and mark. `C-y N` inserts the Nth entry
  counting from the yank pointer, and moves the pointer there. The yanked
  range is remembered for `yank-pop`.
- **`yank-pop`** (`M-y`) right after a yank replaces the yanked text with the
  next older entry, moving the yank pointer, and cycles. Without a preceding yank (Emacs 28+), it
  offers the kill ring in the minibuffer with completion.
- **Copying to the system clipboard**: each new kill is also sent to the
  terminal with OSC 52 when `noel-osc52-clipboard` is on (default on). This
  works over SSH. Under tmux, it needs `set -g set-clipboard on`: tmux's
  default, `external`, ignores OSC 52 from programs running inside it.
- **Pasting from the system clipboard** uses the terminal's own paste, which
  arrives as a bracketed paste event. As Emacs's `xterm-paste` does with
  `xterm-store-paste-on-kill-ring t`, the text is pushed onto the kill ring
  and yanked. That makes it one undo step, with no auto-indentation and with
  mark set.
- **`C-y` never reads the system clipboard**, as in Emacs. The oracle Emacs never
  turns on its OSC 52 clipboard query automatically, because on terminals
  that ignore the query `C-y` would stall until a 2-second timeout. noel
  doesn't implement the query at all.

### 9.5 Mark and region

- Transient Mark mode semantics. `C-SPC` sets and activates the mark.
  Commands that change the buffer deactivate it afterward unless they opt
  out. `C-g` deactivates.
- `C-SPC C-SPC` pushes the mark without activating it. `C-u C-SPC` pops the
  mark ring. `C-x C-x` exchanges point and mark and reactivates.
- Shift selection (`shift-select-mode`): a shifted motion key, e.g.
  `S-<right>`, activates a temporary region that the next unshifted motion
  deactivates.
- `C-x C-SPC` (global mark ring) is planned for later.

## 10. Keys and keymaps

### 10.1 Key representation

```rust
pub struct Key { code: KeyCode, mods: Mods }  // Mods: CTRL | META | SHIFT | SUPER | HYPER
pub enum KeyCode { Char(char), Ret, Tab, Esc, Del, Backspace, Up, Down, Left, Right,
                   Home, End, PageUp, PageDown, Insert, Delete, F(u8) }
```

Keys are written and parsed using Emacs's `kbd` notation (`C-x C-f`, `M-%`,
`C-M-%`, `RET`, `TAB`, `SPC`, `DEL`, `ESC`, `<up>`, `<prior>`, `<next>`,
`<f3>`). The parser and printer are tested against Emacs's
`key-description` output. Key sequences are `SmallVec<[Key; 4]>`.

### 10.2 Decoding terminal input

The terminal layer turns termina events into `Key`s, using the same
normalization Emacs uses on a text terminal:

- `C-i` is `TAB`, `C-m` is `RET`, `C-[` is `ESC`, `C-h` is `C-h` (help),
  byte `0x7f` is `DEL`, `C-@` and `C-SPC` are the same key, and `C-_` and
  `C-/` are both `undo`.
- **Meta**: an Alt-modified key becomes `META`. `ESC` followed by a key is
  treated as Meta plus that key during keymap lookup, as Emacs does with
  `meta-prefix-char`. There is no timeout: `ESC` waits for the next key, as
  in Emacs. `ESC ESC ESC` runs `keyboard-escape-quit`.
- **Kitty keyboard protocol**: when the terminal supports it (detected at
  startup), noel enables the "disambiguate escape codes" and "report
  alternate keys" flags; with the second, a shifted key with Ctrl or Alt is
  the character it types, `C-_` and `M-%` as from a terminal's bytes, not
  `C-S--` and `M-S-5`. It still maps
  `C-i`/`C-m`/`C-[` to `TAB`/`RET`/`ESC` unless they are explicitly bound,
  so behavior matches Emacs. What it gains: keys like `C-;`, `C-.`, `C-,`,
  `C-RET` and `S-RET` become bindable, and Alt+key is never confused with
  ESC followed by a key.
- **Bracketed paste** arrives as one `Event::Paste(String)`, never as keys.

### 10.3 Keymaps

```rust
pub enum Binding { Command(CommandId), Prefix(KeymapId) }
pub struct Keymap { map: HashMap<Key, Binding>, default: Option<CommandId> }
```

Lookup order:

1. Overriding map, for a nested loop's modal keymap: isearch,
   `query-replace`'s answers, `y-or-n-p`.
2. Minor modes of the current buffer, e.g. compilation's.
3. The major mode (language) map.
4. The global map.

A sequence is resolved one key at a time:

- A prefix binding waits for more keys, echoing the prefix (`C-x-`) after
  `echo-keystrokes` (1 s).
- An undefined sequence reports `C-x C-z is undefined` and is dropped.
- A printable character with no binding runs `self-insert-command`
  (`Keymap::default`).

Global bindings are defined in Rust in `keymaps/global.rs`, transcribed from
`lisp/bindings.el` and the other Emacs files that define default keys. Each
binding has a comment naming its Emacs source. User bindings from the config
are applied on top.

## 11. Commands and the command loop

### 11.1 Command registry

```rust
pub struct CommandSpec {
    pub name: &'static str,                 // "kill-line"
    pub doc: &'static str,                  // first line shown by C-h k and M-x help
    pub args: &'static str,                 // argument list shown by C-h f: "&optional N"
    pub run: fn(&mut Editor, PrefixArg) -> CmdResult,
    pub flags: CmdFlags,                    // KILL, YANK, SHIFT_SELECT, CHANGES, PREFIX,
                                            // KEEP_REGION
}
```

Each module under `commands/` returns its specs, built with the `cmd!` macro,
from a `commands()` function, and `commands::register_all` registers them.
`M-x` completes over command names and aliases. `C-h k`, `C-h f`, `C-h b`,
`C-h w` and `C-h a` are built from the registry. Commands take `&mut
Editor`, which has the helpers for the current buffer and window, prompts
(§11.5), messages and quit checks.

The flags: `KILL` makes the next kill append; `YANK` lets `M-y` follow;
`SHIFT_SELECT` marks motion that shifted keys run with shift selection;
`CHANGES` fails up front in a read-only buffer; `PREFIX` marks the
prefix-argument commands, which pass the argument on; `KEEP_REGION` keeps
the region active although the command changes the buffer.

### 11.2 Prefix arguments

```rust
pub enum PrefixArg { None, Raw(u32 /* number of C-u */), Minus, Num(i64) }
```

This mirrors Emacs's raw prefix argument (`nil`, `(4)`, `(16)`, `-`, `N`).
`arg.count()` returns `prefix-numeric-value`. `C-u`, `C-u C-u`, `C-u 5`,
`M-5`, `M-- 3` and `C-- 3` all work. Digits typed after `C-u` extend the
number. The echo area shows `C-u 5-` while an argument is being typed.

### 11.3 `last-command` and `this-command`

Several commands behave differently depending on the previous command: kill
appending, `yank-pop`, `undo` chaining, `recenter-top-bottom` cycling,
`C-n`/`C-p` goal column, `C-s C-s` repeating a search,
`move-to-window-line-top-bottom` cycling. The editor's `last_command` and
`this_command` fields hold command names, and a command can set
`this_command` to another name, as `kill-region` does in Emacs, so that kill
appending works across different kill commands.

### 11.4 One iteration of the command loop

1. Read a complete key sequence (§10.3), recording it for keyboard macros.
2. Clear the echo area (unless a message was posted during this read).
3. Add an undo boundary to the current buffer, unless amalgamating.
4. Run the command inside `catch_unwind` (§22).
5. Post-command:
   - deactivate the mark if the buffer changed and the command doesn't keep
     the region;
   - shift `this_command` into `last_command`;
   - update show-paren;
   - schedule a reparse.
6. If more input is already queued, go back to step 1 without redisplaying,
   as Emacs does, so typed-ahead keys and pastes don't redraw each time.
   Otherwise reparse (§15.3) and redisplay (§13.3).

### 11.5 Reading input inside a command

`ed.read_string`, `ed.completing_read`, `ed.read_file_name`,
`ed.read_buffer`, `ed.y_or_n_p`, `ed.read_key` and `ed.read_char_choice`
each run a nested command loop with their own keymap, and return when that
loop exits (`RET`) or aborts (`C-g` gives `Err(Quit)`). While a nested loop
waits, it keeps handling non-key events, so compilation output keeps
streaming while a prompt is open.

`query-replace` is a nested loop too, reading answers until it's done.
isearch is not: as in Emacs, it is a mode with an overriding keymap
(`isearch-mode-map`). Each isearch key runs an ordinary command, and a key
the map doesn't bind ends the search before its command runs, as Emacs's
`search-exit-option` does. So `last-command`, prefix arguments and keyboard
macros behave exactly as in Emacs.

Recursive minibuffers are disabled, as with Emacs's default
`enable-recursive-minibuffers nil`. Prompting while a prompt is open fails
with "Command attempted to use minibuffer while in minibuffer".

### 11.6 Quit

The input thread sets an `AtomicBool` quit flag when it decodes `C-g`, and
also forwards the key. Long-running loops (search, replace-all, indenting a
region, waiting for a formatter) call `ed.check_quit()?`. When the main loop
then reads a `C-g` whose quit was already handled, it drops it. A plain `C-g`
runs `keyboard-quit`: deactivate the mark, cancel any prefix argument,
message "Quit".

### 11.7 Errors

```rust
pub enum CmdError { Quit, User(String), Internal(anyhow::Error) }
```

`User` errors ("End of buffer", "Search failed: \"foo\"", "No further
undo information") are shown in the echo area, ring the bell (`ding`),
discard queued keyboard macro input and are logged to `*Messages*`.
`Internal` errors are also shown, prefixed with the command name.

### 11.8 Keyboard macros

`C-x (` (`kmacro-start-macro`) or `<f3>`
(`kmacro-start-macro-or-insert-counter`, which inserts the macro counter
when a macro is already being recorded) starts recording keys at the
outermost key reader, which includes keys read by nested loops. `C-x )`
(`kmacro-end-macro`) or `<f4>` stops. `C-x e` or `<f4>` runs the macro (`e`
repeats). Running a macro feeds keys from a queue
that takes priority over terminal input, and redisplay is skipped until the
queue is empty. An error stops the macro, and so does the bell, which says
`Keyboard macro terminated by a command ringing the bell`.

The macro counter starts at the prefix argument of `C-x (`, or at what
`C-x C-k C-c` (`kmacro-set-counter`) set while no macro was being defined
or run. `C-x C-k C-i` inserts it as `<f3>` does while recording. `C-x C-k r`
(`apply-macro-to-region-lines`) runs the last macro at the start of each
line of the region, and `C-x C-k n` (`kmacro-name-last-macro`) makes it a
command, which keeps a counter of its own.

## 12. Minibuffer and echo area

- **The minibuffer is a buffer** (`BufferKind::Minibuffer`) shown in the
  one-line minibuffer window at the bottom, so every editing command works
  in it. The prompt is read-only text that point can't enter, in the
  `minibuffer-prompt` face. The window grows for long input, as with
  `resize-mini-windows grow-only`.
- **Completion** uses the `basic` and then `partial-completion` styles, so
  `M-x del-bl TAB` completes to `delete-blank-lines`; `emacs22` is optional.
  As Emacs's `completion-category-defaults` has it, buffer names use
  `basic` and then `substring` instead, and project files `substring`.
  - `TAB` completes as much as possible. Completing a unique match shows no
    message.
  - `TAB` on input that already is the only match says `[Sole completion]`.
  - A complete but non-unique match shows `[Complete, but not unique]`.
  - No match shows `[No match]`. These bracketed messages appear at the end
    of the minibuffer for 2 s.
  - A second `TAB`, or `?`, shows `*Completions*` in a window above the
    minibuffer. Completions are shown after a failed attempt
    (`completion-auto-help t`).
  - `RET` with a required match completes first, then accepts.
  - `M-<down>` and `M-<up>` select a candidate in `*Completions*` without
    changing the input (`minibuffer-completion-auto-choose` is off);
    `RET` then takes the selected candidate, and typing deselects it
    (`completion-auto-deselect`).
  - After partial or `substring` completion, point goes where typing a
    character would tell the candidates apart, if there is such a place
    (`TAB` on `txt` among `a.txt` and `src/c.txt` gives `.txt`, point
    before the dot).
- **File names**:
  - The prompt starts with the buffer's directory, abbreviated
    (`~/code/noel/`).
  - Typing `~/` or `/` after text starts a new path, and the old part is
    shown dimmed (`file-name-shadow-mode`). `$VAR` is expanded.
  - Directories complete with a trailing `/`.
  - Names ending in `completion-ignored-extensions` (`.o`, `~`, ...) are
    skipped when other matches exist.
- **Defaults** are shown as `(default foo)` in the prompt, and `M-n` inserts
  them.
- **History**: separate lists for commands, files, buffers, query-replace,
  regexps, shell commands and compile commands. `M-p`/`M-n` move through
  them. History is not saved between sessions in v1; `savehist` is off by
  default in Emacs too.
- **`y-or-n-p`** prompts `... (y or n) `. `y` or `SPC` means yes, `n` or `DEL`
  means no, `C-g` quits, and any other key rings the bell and shows
  `[Please answer y or n]` after the prompt, which stays open.
- **`yes-or-no-p`**, for the questions Emacs asks with it (reverting,
  killing a buffer with a process, exiting with modified buffers, ...),
  prompts `... (yes or no) ` and reads a line: `yes` or `no`, in any case.
  Another answer rings the bell, says `Please answer yes or no.` for two
  seconds and asks again. With `use-short-answers` it is a `y-or-n-p`
  question.
- **The echo area** shares the bottom line.
  - `message` shows text until the next key.
  - Every message is logged to `*Messages*`, and repeats are collapsed as
    `[2 times]`.
  - A message posted while the minibuffer is active is shown briefly in
    brackets after the input.
  - A message wider than the frame continues on the next row with `\` in
    the last column, as window text does, and the echo area grows to show
    it, up to a quarter of the frame (`max-mini-window-height` 0.25). The
    windows above share the rows out by size, and when the echo area
    shrinks again they get back the sizes they had, as Emacs's windows get
    their normal sizes back, unless the layout changed meanwhile.

## 13. Windows and display

### 13.1 Window tree

```rust
enum WindowNode { Leaf(WindowId), Split { dir: Dir, children: Vec<(WindowNode, u16)> } }
pub struct Window {
    buffer: BufferId,
    start: MarkerId,          // window-start, always at the start of a screen row
    point: MarkerId,          // window-point
    hscroll: u16,
    prev_buffers: Vec<BufferId>,
    rows: Vec<RowInfo>,       // layout from the last redisplay (§13.3)
}
```

The terminal is one frame: the window tree, plus the minibuffer window on
the last row. Each leaf window has text rows plus a mode line. A window with
a neighbor to its right gives up its last column to a `|` divider in the
`vertical-border` face, as Emacs does on a terminal. The divider runs through
the mode-line row too.

Minimum sizes are `window-min-height` 4 and `window-min-width` 10. Resizing
commands: `C-x ^`, `C-x {`, `C-x }`, `C-x +`, and `C-x 0`/`C-x 1`/`C-x 2`/
`C-x 3`. Each window has its own point. A buffer shown in two windows has
two independent points.

### 13.2 Where buffers are displayed

Simplified from Emacs's `display-buffer`:

1. `switch-to-buffer` (`C-x b`) uses the selected window.
2. Other displays (`*Completions*`, `*compilation*`, `*Help*`, shell output,
   `C-x 4 f`):
   1. If a window already shows the buffer, reuse it.
   2. Otherwise split the selected window "sensibly": below if its height is
      at least `split-height-threshold` (80); else to the right if its width
      is at least `split-width-threshold` (150); else, if it is the only
      window, below anyway.
   3. Otherwise reuse the least recently used other window.
3. When a newly created `*compilation*` window spans the full width, it is
   resized to `compilation-window-height` (15).
4. `*Completions*` goes at the bottom, above the minibuffer, sized to fit its
   contents (`completions-max-height` is nil). It takes rows from the
   windows above, which keep at least `window-min-height`.

These rules depend on terminal size. They are checked against real Emacs
with the terminal oracle (§24.5) at standard sizes on both sides of the
160-column threshold.

### 13.3 Redisplay pipeline

Redisplay is a pure function from editor state to a `Grid`, apart from
updating each window's `start` and `rows`.

1. **Keep point visible** (§13.6), which may move `window.start`.
2. **Lay out the frame**: rectangles for windows, mode lines, dividers and
   the minibuffer.
3. **Lay out each window**: produce screen rows from `start` until the window
   is full, recording each row's byte range in `rows`. `C-n`/`C-p` (which
   move by screen line, as with `line-move-visual t`), `M-r` and
   `move-to-window-line` use `rows`.
4. **Faces**: collect spans for the window's byte range. Layers, lowest
   first:
   1. `default`;
   2. syntax highlighting (§15.4);
   3. overlays (compilation error highlight, trailing whitespace if enabled);
   4. region;
   5. lazy highlight;
   6. isearch's current match;
   7. show-paren.

   Later layers override only the attributes they set.
5. **Draw** mode lines, dividers, and the minibuffer or echo area.
6. **Place the cursor**: at point in the selected window, or in the
   minibuffer when it is active. Non-selected windows show no cursor, as on
   an Emacs terminal.

### 13.4 Glyph rules

| Text | Display (as on an Emacs terminal) |
|---|---|
| TAB | Spaces to the next multiple of `tab-width`. |
| Control characters U+0000–U+001F (except TAB and LF), DEL | `^X`, two cells, `escape-glyph` face. `^L` shows as `^L`. |
| C1 controls U+0080–U+009F | `\NNN` octal in `escape-glyph` face. |
| U+00A0 no-break space | A space in the `nobreak-space` face. |
| Zero-width and format characters (U+200B, U+FEFF, ...) | Check with the terminal oracle, then match Emacs's `glyphless-char-display`. |
| Wide characters (East Asian Wide/Fullwidth) | Two cells. If one doesn't fit at the end of a row, it moves to the next row. |
| Grapheme clusters (ZWJ emoji, combining marks) | One unit, with the width of its first character's presentation. Terminals disagree here; `display-emoji-width` can override. |
| Line too long, wrapping | Last column shows `\` and the text continues on the next row. |
| Line too long, truncating | Last column shows `$`. Truncation applies when `truncate-lines` is on, or the window is narrower than `truncate-partial-width-windows` (50). |
| Region on a fully selected line | Highlight extends to the window edge (the region face has `:extend t`). |
| Text shown as other text (Markdown's hidden markup, §15.4) | Its replacement, maybe nothing, in the face of its first character; one over a newline joins lines as a fold does. |
| Hidden text (an outline fold, §15.4) | `...` where it starts, in the face of the character before it. The lines it joins are one visible line, which `C-a`, `C-e`, `C-k` and `C-n` treat as one, as Emacs's do; after a command, point inside it moves to its start or end, whichever is nearer where the command began but not that spot itself, as Emacs moves it: `C-f` at a folded heading's end goes past the fold, `C-b` after it to its start. |

### 13.5 Faces and themes

A `Face` has optional foreground and background colors, weight, slant,
underline (style and color), inverse video, strike-through and `inherit`.
Faces are merged attribute by attribute. The defaults are the oracle Emacs's,
picked by color depth and background (dark or light) as Emacs does for its
face specs. On a dark, 256-color or truecolor terminal:

| Face | Default (dark background, ≥88 colors) | 8-color fallback |
|---|---|---|
| `font-lock-comment-face` | fg `chocolate1` | red (16 colors: `red1`) |
| `font-lock-string-face` | fg `LightSalmon` | green |
| `font-lock-keyword-face` | fg `Cyan1` | cyan, bold |
| `font-lock-builtin-face` | fg `LightSteelBlue` | blue, bold |
| `font-lock-function-name-face` | fg `LightSkyBlue` | blue, bold |
| `font-lock-variable-name-face` | fg `LightGoldenrod` | yellow |
| `font-lock-type-face` | fg `PaleGreen` | green |
| `font-lock-constant-face` | fg `Aquamarine` | magenta |
| `font-lock-doc-face`, `font-lock-regexp-face` | inherit string | |
| `font-lock-function-call-face` | inherit function-name | |
| `font-lock-variable-use-face`, `font-lock-property-name-face` | inherit variable-name | |
| `font-lock-preprocessor-face` | inherit builtin | |
| `font-lock-number-face`, `font-lock-operator-face`, `font-lock-punctuation-face` | no attributes | |
| `region` | bg `blue3`, extend | |
| `isearch` | bg `palevioletred2`, fg `brown4` | bg magenta4, fg cyan1 |
| `lazy-highlight` | bg `paleturquoise4` | bg turquoise3 |
| `show-paren-match` / `-mismatch` | bg `steelblue3` / fg white on `purple` | |
| `mode-line` / `mode-line-inactive` | bg `grey20` fg white (light background: bg `grey75` fg black) / bg `grey30` fg `grey80` | inverse video |
| `vertical-border` | inherit `mode-line-inactive` | |
| `minibuffer-prompt`, `escape-glyph` | fg cyan | |
| `error` / `warning` / `success` | bold `Pink` / bold `DarkOrange` / bold `Green1` | |

The light-background and 16-color variants come from `lisp/font-lock.el` and
`lisp/faces.el`. The table was checked against the oracle Emacs's
`face-default-spec`.

- **Colors** are stored as RGB, using the X11 color names that Emacs uses,
  in a built-in table of the names noel needs. With fewer colors available
  they are approximated to the nearest xterm-256 or ANSI color, as
  `tty-color-approximate` does.
- **Color depth**: truecolor if `COLORTERM` is `truecolor` or `24bit`; 256 if
  `TERM` contains `256color`; otherwise 8.
- **Background** comes from an OSC 11 query at startup, then `COLORFGBG`,
  then dark. `frame-background-mode` overrides it.

Users can override faces in the config by name (§20).

### 13.6 Scrolling and keeping point visible

After each command, if point is outside the window:

- With `scroll-conservatively` above 100, scroll by the
  smallest number of rows that brings point into view, never recentering.
  Point ends up on the top or bottom row. `scroll-margin` (0) is respected.
- `C-v`/`M-v` scroll by a window height minus `next-screen-context-lines`
  (2). With `scroll-preserve-screen-position`, point keeps its screen row.
  At the end of the buffer they signal "End of buffer", as Emacs does.
- `C-l` (`recenter-top-bottom`) cycles through middle, top and bottom. As
  with `recenter-redisplay 'tty`, it also forces a full repaint of the
  terminal.
- `M->` (`end-of-buffer`) with the end of the buffer off screen recenters,
  putting point on the third row from the bottom (`recenter -3`), instead of
  scrolling minimally.
- `C-M-v`/`C-M-S-v` run `C-v`/`M-v` in the other window, with the same
  `scroll-preserve-screen-position` and buffer-edge rules, as the oracle Emacs's
  `scroll-other-window` runs `scroll-up-command`.

Long lines: `window.start` is always at the start of a screen row and may be
in the middle of a logical line. Layout only goes forward, from a row start
whose column is known: the start of a logical line or, in a line longer than
`long-line-threshold` (50 000 bytes), the start of a layout segment.

- Such a line is laid out in segments of 32 rows' worth of bytes (the
  window's text width less one, times 32), each starting a new row at column
  0, so finding the row that shows a position never lays out the whole line.
- For plain ASCII the segment boundaries fall where the rows would break
  anyway. Elsewhere a segment can end in a short row, followed by `\`.
- `current-column` counts runs of printable ASCII a rope chunk at a time,
  so it stays exact and fast on long lines.

Lines longer than `long-line-threshold` also turn off syntax highlighting for
the buffer, as Emacs 29+'s long-line optimizations do.

### 13.7 Mode line

The oracle Emacs `-nw`, as recorded by the terminal oracle (§24.5), here
with `column-number-mode` and `display-time-mode`:

```
-UU-:**- F1  notes.txt      All (1,1)      (Text) 6:33PM 0.93 ---------
-UUU:%*-d F1  *Completions*   14% (17,0)     (Completion List) 6:33PM 0.93
```

noel reproduces this layout field by field, from Emacs's default
`mode-line-format`, and fills the rest of the row with dashes:

| Field | Values |
|---|---|
| Coding | `-UU` (keyboard and terminal), then the buffer's: `U` for UTF-8, `-` for a file seen only as ASCII, whose coding system Emacs leaves undecided |
| End of line | `:` Unix, `\` DOS |
| Modified / read-only | `**`, `--`, `%%`, `%*` |
| Remote | `-` (files are always local) |
| Dedicated | `d` for a dedicated window, such as `*Completions*` |
| Frame | `F1`, with a space before and two after |
| Buffer name | in bold, padded to 12 columns, then three spaces |
| Position | `Top` / `Bot` / `All` / `NN%`; percentages round up. Emacs 31's mode line has no minimum widths, so nothing pads it |
| Line and column | ` (LINE,COL)` in at least 10 columns, column 0-based |
| Mode | `(Text)`, `(Rust)`, with minor-mode lighters such as ` Ovwrt` and ` Def`; `(Compilation:run)` / `(Compilation:exit [2])` for compile buffers |
| Time | 12-hour clock and the load average from `/proc/loadavg`, updated every 60 s |

noel shows no VC indicator (Emacs shows one, e.g. `Git-main`, when VC is
on). The inactive window's mode line uses `mode-line-inactive`.

### 13.8 Screen grid and diff

```rust
pub struct Cell { text: CompactString /* one grapheme, or empty for a wide char's 2nd cell */,
                  face: ResolvedStyle }
pub struct Grid { width: u16, height: u16, cells: Vec<Cell>, cursor: Option<(u16, u16)> }
```

`noel-tty` keeps the last grid it drew. For each changed row it writes the
span from the first to the last changed cell. It tracks the current style so
it only emits SGR changes, moves the cursor only when needed, and ends with
the cursor at point.

A frame is wrapped in synchronized output (DEC mode 2026) when the terminal
supports it. Full repaints happen after a resize, after resuming from
suspend, and on `C-l`.

Later optimization (roadmap): detect a block of rows that moved vertically
(by row hashes) and use a scroll region (`DECSTBM` plus `SU`/`SD`) to move
them, then repaint only the uncovered rows. This is what Emacs's terminal
redisplay does, and it matters over slow SSH connections.

## 14. Terminal layer (`noel-tty`)

- **Start**: enter raw mode and the alternate screen, enable bracketed paste,
  then send capability queries:
  - kitty keyboard flags `CSI ? u`;
  - synchronized output (`DECRQM 2026`);
  - background color (OSC 11);
  - primary device attributes (DA1) last.

  Every terminal answers DA1, so its reply marks the end of the replies;
  give up after 100 ms. Push kitty flags if supported. The mouse stays off.
- **Stop**: undo everything in reverse order. This also runs from the panic
  hook and on fatal signals.
- **Input thread**: blocks on termina's event reader and translates events
  to `Event::Key`, `Event::Paste`, `Event::Resize`, `Event::FocusIn`/`Out` and
  `Event::TermReply`. It sets the quit flag on `C-g` (§11.6).
- **Output**: `fn draw(&mut self, grid: &Grid)`, `fn osc52_copy(&mut self, s:
  &str)`, `fn bell(&mut self)`, `fn suspend(&mut self)`, `fn resume(&mut self)`.
- **Suspend** (`C-z`, `C-x C-z`): in raw mode `C-z` arrives as a key, not a
  signal. `suspend-frame` restores the terminal and sends itself `SIGSTOP`.
  The binary catches `SIGTSTP` to deliver it as an event, and `SIGSTOP`
  can't be caught. When the process continues, it re-enters raw mode and the
  alternate screen and repaints everything. An external `SIGTSTP` is handled
  the same way. When no job-control shell could continue noel (it leads its
  session, or its parent is in its process group), suspending does nothing,
  so the terminal can't hang.
- **tmux**: OSC 52 needs `set-clipboard on`. Synchronized output works with
  tmux 3.4+. Extended keys need `extended-keys on`. Detection must fall back
  cleanly when these are missing.

Everything above `noel-tty` sees only `Key`, `Event` and `Grid`, so moving
from termina to crossterm would be contained in this crate.

## 15. Syntax (`noel-syntax`)

### 15.1 Languages

A language entry holds:

- name and mode-line name;
- file-name patterns;
- grammar;
- highlight and indent query sources;
- comment syntax (`comment-start`, `comment-end`, the regex that skips a
  comment start);
- word and symbol characters;
- indentation strategy and default offset;
- whether to use tabs;
- electric characters that trigger reindentation;
- formatter.

The table below lists each language with the file-name patterns that select
it.

Tier 1 is what the author's Emacs config sets up. Tier 2 covers Emacs built-in modes the author
gets without configuration and is likely to use. Tier 3, Dockerfile and
justfile, has no mode in the author's Emacs: noel adds them, following
Emacs's conventions. Every grammar listed was compiled and test-parsed
against tree-sitter 0.27 (§A).

| Language | Files | Grammar crate | Highlight queries | Indent | Formatter |
|---|---|---|---|---|---|
| Go | `*.go` | `tree-sitter-go` 0.25.0 | noel's own | rules, tabs, 8 | none |
| Go module | `go.mod` | vendored `gomod` | noel's own | generic, tabs | none |
| TypeScript | `*.ts` | `tree-sitter-typescript` 0.23.2 (`LANGUAGE_TYPESCRIPT`) | noel's own: ECMAScript's, then TypeScript's | rules, 2 | none built in |
| TSX | `*.tsx` | same (`LANGUAGE_TSX`) | noel's own: ECMAScript's, TypeScript's, then JSX's | same | same |
| Rust | `*.rs` | `tree-sitter-rust` 0.24.2 | noel's own | rules, 4 | none (optional `rustfmt`) |
| YAML | `*.yml`, `*.yaml` | `tree-sitter-yaml` 0.7.2 | noel's own | `indent-relative`, as yaml-ts-mode | none |
| JSON | `*.json` | `tree-sitter-json` 0.24.8 | noel's own | rules, 2 | none |
| SQL | `*.sql` | vendored `sql` | grammar's `queries/` | `indent-relative`, as sql-mode | none |
| Protobuf | `*.proto` | `tree-sitter-proto` 0.6.0 | noel's own | generic, 2 | none |
| Terraform/HCL | `*.tf`, `*.tfvars`, `*.hcl` | `tree-sitter-hcl` 1.1.0 | **none shipped**; vendor from Helix or write | generic, 2 | none built in |
| Bazel/Starlark | `BUILD`, `BUILD.bazel`, `WORKSPACE`, `MODULE.bazel`, `*.bzl`, `*.bazel` | `tree-sitter-starlark` 1.3.0 | crate | Python-style cycling, 4 | none built in |
| Shell | `*.sh`, `*.bash`, `.bashrc`, shebang | `tree-sitter-bash` 0.25.1 | noel's own | generic, 4 | none |
| Makefile | `Makefile`, `*.mk`, `GNUmakefile` | `tree-sitter-make` 1.1.1 | crate | `TAB` inserts a tab in recipes | none |
| Python | `*.py`, shebang | `tree-sitter-python` 0.25.0 | noel's own | Python-style cycling, 4 | none |
| Markdown | `*.md`, `*.markdown`, `*.mdx` | `tree-sitter-md` 0.5.4, block and inline grammars | noel's own, after markdown-ts-mode (§15.4) | none | none |
| TOML | `*.toml` | `tree-sitter-toml-ng` 0.7.0 | noel's own | generic, 2 | none |
| C | `*.c`, `*.h` | `tree-sitter-c` 0.24.2 | noel's own | rules (GNU style), 2 | none |
| JavaScript | `*.js`, `*.mjs`, `*.cjs` | `tree-sitter-javascript` 0.25.0 | noel's own | rules (shared with TypeScript), 4 | none |
| Diff | `*.diff`, `*.patch` | `tree-sitter-diff` 0.1.0 | crate | none | none |
| Dockerfile | `Dockerfile`, `Containerfile`, either followed by `.*`, `*.dockerfile`, `*.Dockerfile` | vendored `dockerfile` | grammar's `queries/` | generic, 4 | none |
| Justfile | `justfile`, `Justfile`, `.justfile`, `*.just`, shebang | vendored `just` | grammar's `queries/just/` | justfile (§15.5), 4 | none |
| Text | everything else, `COMMIT_EDITMSG` | none | none | indent-relative | none |

Notes:

- **Vendored grammars** live in `crates/noel-syntax/grammars/`, one
  directory each: upstream's `grammar.js`, scanner, tests and queries at
  a recorded commit, with noel's changes marked `noel:` and listed in
  the directory's `UPSTREAM.md`. `just grammars` regenerates the parsers
  with the tree-sitter CLI pinned in the justfile and runs each grammar's
  tests; `build.rs` compiles them. The grammars and why each is vendored:
  - `gomod`: `tree-sitter-gomod` 1.0.1 depends on tree-sitter 0.20. noel
    adds `godebug`, ends the last line at the end of the file, and parses
    empty blocks (`require ()`), checked against `go mod edit -json`.
  - `dockerfile`: `tree-sitter-dockerfile` 0.2.0 is built for tree-sitter
    0.20. noel splits instructions as BuildKit's parser does (trailing
    spaces, indented instructions, the end of the file, blank lines after
    a continuation) and accepts `ARG` lists, flags without values and
    legacy `ENV name value`. `# escape=` with a backtick isn't supported.
  - `just`: `tree-sitter-just` 0.2.0 is older than upstream's grammar
    (`[arg(...)]` attributes). Unchanged.
  - `sql`: at the `tree-sitter-sequel` 0.3.11 release, as upstream's
    newer grammar is two and a half times the size for T-SQL. noel adds
    the Postgres and SQLite forms the author's files use (`CHECK` with any
    expression, `COLLATE` and `AUTOINCREMENT` columns, SQLite triggers and
    `INSERT OR IGNORE`) and `ON CONFLICT` targets, checked against
    Postgres's parser and SQLite by `just sql-referee`.
- **Language detection order**, as the oracle Emacs's `set-auto-mode` has it:
  1. a `-*- mode: NAME -*-` cookie on the first line;
  2. a `#!` interpreter line (so `x.py` starting with `#!/bin/bash` is a
     shell script);
  3. file-name patterns, last match wins, as in `auto-mode-alist`.
- **Mode names** in the mode line are those of the author's Emacs modes,
  the tree-sitter ones among them (`Go`, `Go Mod`, `Rust`, `TypeScript`,
  `TypeScript[TSX]`, `JavaScript`, `JSON`, `YAML`, `TOML`, `Bash`, `C/*`,
  `Protocol-Buffers`, `Bazel`) and, for tier 2, of Emacs's built-in ones
  (`GNUmakefile`, `Python`). Tier 3's are `Dockerfile`, as Emacs's
  `dockerfile-ts-mode` has it, and `Just`.

### 15.2 Queries

- Queries live in `runtime/queries/<lang>/highlights.scm` (and `indents.scm`
  where used). They are copied from the grammar crate at a recorded version,
  embedded with `include_str!`, and overridable from
  `~/.config/noel/queries/<lang>/`. `M-x noel-reload-queries` reloads them
  without restarting.
- Capture names follow the common tree-sitter convention (`keyword`,
  `string`, `comment`, `function`, `function.call`, `function.method`,
  `type`, `type.builtin`, `variable`, `variable.parameter`, `constant`,
  `constant.builtin`, `number`, `property`, `attribute`, `operator`,
  `punctuation.*`).
- Upstream queries sometimes use `@function` for both definitions and calls.
  Where that makes highlighting busier than the author's current regex-based
  modes, edit the vendored query to use `function.call` for calls.
- The text predicates `#eq?`, `#match?` and `#any-of?` are evaluated by the
  tree-sitter crate against rope text (verified). Other predicates in copied
  queries are removed or implemented.
- Precedence follows the tree-sitter highlighting convention the upstream
  queries are written for since tree-sitter-highlight 0.22: a more deeply
  nested node wins, and for the same node the *last* matching pattern wins.
  A capture with no face lets the face around it show through. Go's and
  JSON's upstream queries were written for earliest-wins and are reordered.
- `just sync-queries` vendors the queries from the grammar crates at their
  Cargo.lock versions. noel's edits are kept as a patch per language
  (`runtime/queries/<lang>/highlights.patch`) that the recipe applies, so
  a re-sync reproduces the committed files; `just sync-queries save`
  records new edits and `just sync-queries check` verifies them.

### 15.3 Parsing

- A buffer's `SyntaxState` holds the parser, the current tree, and edits not
  yet applied, taken from the change log.
- After a command, and before redisplay, apply the pending edits with
  `Tree::edit` and parse incrementally. The parser reads text with
  `parse_with_options` and a callback that returns rope chunks (verified:
  about 1 ms for an insertion into a 90 KB file in a release build).
- Each parse has a time budget through the progress callback: 50 ms after an
  edit, 500 ms on open.
  - If it runs out, keep the edited old tree, which stays positionally
    valid, and highlight with it.
  - Then retry on a worker thread with an O(1) rope clone. When the worker
    finishes, apply any edits made since the snapshot to its tree, and use
    that tree as the old tree for the next incremental parse.
- Files larger than `syntax-max-file-size` (default 5 MB), or with lines
  over `long-line-threshold`, are not parsed.

### 15.4 Highlighting

For each window, run the highlight query over the window's byte range (set
with `QueryCursor::set_byte_range`), reading text from the rope, and produce
`(range, face)` spans. This takes about a millisecond for a screenful, so
there is no cache in v1. Measure before adding one.

Capture names map to faces through a theme table. A capture that isn't in
the table falls back to its longest dotted prefix that is (`function.method.call` →
`function.call` → `function`). A capture with no match at all gets no face.
Initial table, aiming to look like the author's current Emacs:

| Capture | Face |
|---|---|
| `comment` | `font-lock-comment-face` |
| `comment.documentation` | `font-lock-doc-face` |
| `string`, `string.special` | `font-lock-string-face` |
| `string.escape` | `font-lock-escape-face` |
| `string.regexp` | `font-lock-regexp-face` |
| `keyword`, `keyword.*` | `font-lock-keyword-face` |
| `function` | `font-lock-function-name-face` |
| `function.call`, `function.method.call` | none by default; `font-lock-function-call-face` if enabled. Go and TypeScript capture calls as `function`, as go-mode and typescript-mode highlight them; Rust uses `function.call`. |
| `function.builtin` | `font-lock-builtin-face` |
| `type`, `type.builtin` | `font-lock-type-face` |
| `constant`, `constant.builtin`, `boolean` | `font-lock-constant-face` |
| `number` | `font-lock-number-face` (no attributes, as in Emacs) |
| `variable.parameter` | `font-lock-variable-name-face` |
| `variable`, `variable.member`, `property` | none |
| `attribute` | `font-lock-preprocessor-face` |
| `operator`, `punctuation.*` | none |
| `tag` (JSX) | `font-lock-function-name-face` |
| `module` | `font-lock-constant-face` |
| `embedded` (interpolations) | `font-lock-variable-name-face` |
| `variable.definition` | `font-lock-variable-name-face` |
| `function.macro` | `font-lock-preprocessor-face` |
| `error` (ERROR nodes) | none (no squiggles in v1) |

**Languages whose Emacs mode is a tree-sitter one** (JSON, Rust, Go,
TypeScript, TSX, JavaScript, YAML, TOML, shell, go.mod, Protobuf, C and
Python, and Markdown below) have a query of noel's own, written against the
grammar's node types to give the faces the oracle shows, and their
captures name a rank and a face, `@r1.font-lock-keyword-face`, rather
than the table's names. A character shows the face of the lowest rank over
it, and of the outermost node within a rank, so a JSON key's face hides
the escapes in it (`crates/noel-syntax/src/ranked.rs`). They use the
faces of Emacs's tree-sitter modes too: `font-lock-property-use-face`,
`font-lock-bracket-face`, `font-lock-delimiter-face` and the rest.

**Markdown** is highlighted as Emacs's `markdown-ts-mode` fontifies it,
with its `markdown-ts-*` faces (headings bold in the function-name
color, markup in `shadow`, code in the constant color, links in `link`).
Its block grammar parses the buffer, and the inline grammar the text of
each `inline` node the window overlaps, when it is drawn. The two queries,
`markdown/highlights.scm` and `markdown_inline/highlights.scm`, are noel's
own (D12), written against the grammars' node types to give the faces the
oracle shows. Each capture names a rank with its face: a character gets
the faces of all the captures over it, in the order of their ranks,
outer nodes first within one. It shows them merged as Emacs merges a
face list, the first face's attributes over the next's, so an emphasis
marker is italic and in `shadow`. A face with `:extend` on a
newline fills the rest of its row, in any buffer.
The code of a fenced block whose tag names a language is highlighted as
that language, as markdown-ts-mode fontifies it in the language's
tree-sitter mode: each block parsed on its own with the language's
grammar, and shown with its query's faces and none of Markdown's. Tags
are markdown-ts-mode's, ignoring case: a tree-sitter mode's name
(`rust`, `python`, `typescript`) or its short names (`rs`, `py`, `ts`,
`sh`, `yml`). Where markdown-ts-mode's features differ from the
language's own mode's, noel follows them: YAML's and TOML's delimiters
are in `font-lock-delimiter-face`, and a Python f-string is string
throughout. A block in a block quote keeps the quote's face, as in
Emacs. Tags whose Emacs mode is a conventional one (`diff`, `sql`,
`makefile`, `elisp`) aren't highlighted; Emacs fontifies those with the
mode's own rules.
markdown-ts-mode also has `outline-minor-mode` on (` Outl` in the mode
line), with `outline-minor-mode-cycle`. `TAB` on a heading cycles its
subtree between hiding it, showing its subheadings and showing it all
(`outline-cycle`, saying `Hide all`, `Only headings`, `Show all`), and
does nothing anywhere else; `S-TAB` on a heading cycles the whole buffer
between its top-level headings, all its headings and all its text
(`outline-cycle-buffer`), and is undefined anywhere else, as there. The
headings are markdown-ts-mode's outline's: each section starting with an
ATX heading, at the depth of the sections it is in. Hidden text shows as
`...` (§13.4). A search that finds hidden text shows its entry and the
headings over it (`outline-show-entry-and-parents`), for good, where
Emacs hides it again if the search moves on.

markdown-ts-mode's other keys that noel has:

| Key | Command |
|---|---|
| `RET` | `markdown-ts-newline`: in a list item, a new line indented to the item's text; in a block quote, one with its `>`s; on such a line still blank, a plain line at column 0, which ends the list or quote |
| `M-RET` | `markdown-ts-insert-list-item`: a new item after this one with its marker (an ordered one's number plus one), taking the text after point; at the start of an item, an empty one above |
| `M-<left>`, `M-<right>` | `markdown-ts-promote`, `markdown-ts-demote`: a heading's level (and its closing `#`s), every heading's in an active region, or a list item's nesting |
| `M-<up>`, `M-<down>` | `markdown-ts-move-subtree-up`, `-down`: the list item or section past its sibling, folded as it was |
| `C-c C-n`, `C-c C-p`, `C-c C-u`, `C-c C-f`, `C-c C-b` | outline's heading motions |
| `C-c C-c` | `markdown-ts-toggle-checkbox` |
| `C-c C-r` | `markdown-ts-renumber-list`, from the first number or the prefix argument |
| `C-c C-x C-f` | `markdown-ts-emphasize`: a key for the markers (`b`, `B`, `i`, `I`, `a`, `s`, `c`) around the region, the word at point, or an empty pair; `SPC` removes the outermost around point or of the region |
| `C-c C-,` | `markdown-ts-insert-structure`: a fenced code block (asking for its language) around the region or empty, a quote, a divider or a table |
| `C-c C-v n`, `C-c C-v p` | to the next or previous fenced code block, not the one point is in; with a prefix argument, to that one's closing or opening fence |
| `C-c C-x C-v` | `markdown-ts-toggle-inline-images`, which says so; a terminal shows no images either way |
| `C-c C-x C-m` | `markdown-ts-toggle-hide-markup`: hides the markup, as markdown-ts-mode does — emphasis, code and heading markers, quote markers, fences, link brackets and destinations, escapes' backslashes — and shows `●`, `○`, `◼`, `•` for list markers by depth, `☐`/`☑` for task boxes, `¶` for a hard break, an entity's character, and a thematic break as an underline across its row; code blocks get a background. Point inside hidden text moves out the way it moved, a character further if that would leave it where it showed (§13.4) |
| At a pipe table: `TAB`, `S-TAB`; `RET`, `S-RET` | markdown-ts-in-table-mode's: to the next or previous cell, realigning the table (each column as wide as its widest cell, cells justified as the delimiter row says); to the next or previous row at the same column, adding a row past the last (`C-u`: a copy) |
| At a pipe table: `M-RET`, `M-S-<up>`, `M-S-<down>`, `M-<up>`, `M-<down>` | insert a row below or above (a `.` in its first cell, as the grammar needs), delete one, move one past its neighbor |
| At a pipe table: `M-S-<right>`, `M-S-<left>`, `M-<left>`, `M-<right>` | insert a column to the left, delete one, move one past its neighbor |
| At a pipe table: `C-c C-c`, `C-c C-t a`, `C-c C-t t`; `C-c C-, t` anywhere | align the table, set a column's alignment, transpose the table; insert a 3×3 table |
| `RET`, `C-j`, `M-RET`, `M-q` in a code block's code | markdown-ts-code-block-in-context-mode's: a plain newline, and `M-q` leaves the code alone, as the oracle Emacs's run in the block's language does |

They find the node at a position as Emacs's `treesit-node-at` does, so the
empty line after a heading counts as the heading, as there. Comments are HTML
comments, and `M-g i` lists the ATX headings and the code blocks with a
description after their language.

### 15.5 Indentation

`TAB` runs `indent-for-tab-command` (with `tab-always-indent t`):

- with an active region, indent every line in it;
- otherwise indent the current line, and if point was in the indentation,
  move it to the first non-blank character;
- for a cycling language (below), repeated `TAB` moves the line to the next
  candidate column, wrapping around;
- in a Makefile recipe, `TAB` inserts a tab (`insert-tab`);
- with a prefix argument, the rest of the expression that starts on the
  line moves by as much as the line did.

`RET` inserts a newline and indents the new line (`electric-indent-mode`).
Where the Emacs mode's indentation function can reindent (go-mode and
its go-dot-mod-mode, rust-mode, js-mode, typescript-mode, json-ts-mode,
sh-mode, hcl-mode and terraform-mode), `RET` first reindents the line it
ends; python-mode and CC Mode set `electric-indent-inhibit`, and the
others use `indent-relative`, so they don't. `C-j` inserts a newline without
indenting. Typing one of the language's electric characters reindents the
line. They are those of the author's Emacs modes: `}`, `)` and `:` in Go;
`}` in Rust; `{}():;,` in JavaScript and JSON; `{}[]` in HCL and Terraform;
CC Mode's electric keys `{}():;,` in C (and `#`) and Protobuf; none
elsewhere. In Python, as python-mode's own hook has it, only a colon ending
a line that starts with `else`, `elif`, `except` or `finally` reindents
it, and indenting such a line says which block it closes
(`Closes if x:`).

`C-M-\` (`indent-region`) indents each non-empty line in the region and
says `Indenting region...done` (CC Mode: `Indenting region... done`). With
a numeric argument, it indents each line to that column. A cycling line
already at one of its candidates keeps it: python-mode would
move it to their deepest level, into the block above, which changes the
program. In Python, the lines python-mode's `indent-region` skips are left
alone too: those after a blank or comment line, and those that start,
close or end a block.

The edit is the one the Emacs mode makes: go-mode and CC Mode replace the
whole indentation when its column is wrong; the others use
`indent-line-to`, which keeps the whitespace that doesn't have to change.

Indentation strategies, per language:

1. **Rules**: a list of *(matcher, anchor, offset)* entries, checked in
   order for the node at the start of the line. This is the same idea as
   Emacs's tree-sitter indentation, implemented independently.
   - Matchers: `parent-is`, `node-is`, `field-is`, `n-p-gp`, `no-node`,
     `match`, `query`, and `and`/`or`/`not`.
   - Anchors: `parent-bol`, `parent`, `standalone-parent`, `first-sibling`,
     `prev-sibling`, `prev-line`, `column-0`, `point-min`.
   - Offsets: integers, or the language's `indent-offset`.

   Rule tables for Go, Rust, TypeScript/TSX/JavaScript, JSON and C are
   written for noel from each grammar's node types, not translated from
   Emacs (§4), and tuned until the round-trip tests (§24.6) pass. Where
   the formatters and the Emacs modes disagree on the shape of the code,
   the formatters win; offsets are the modes' (JavaScript's
   `js-indent-level` of 4), which a config can change.
2. **Generic nesting**: indent is the indentation of the line where the
   innermost enclosing bracket node starts, plus `indent-offset`. A line
   that starts with a closing bracket lines up with the opening line. Used
   for Protobuf, HCL, TOML, shell, and as a fallback.
3. **Cycling** (Python, Starlark): compute a list of plausible
   columns, best first. For Python-style languages: one level deeper after
   a line ending in `:`, then the previous line's indentation, then each
   enclosing block's level. Lines starting with `return`, `pass`, `break`,
   `continue` or `raise` dedent the line after them. Repeated `TAB` cycles
   through the list, as `python-mode` does.
4. **Justfile**: a recipe's lines are shell, or another language after a
   shebang, so `TAB` leaves them where they are. A new line after a
   recipe's header goes one level in, and one after a line of the recipe
   lines up with it. Everything else is at column 0.
5. **None**: text mode uses `indent-relative`.

Lines inside multi-line strings and comments keep their indentation,
except the `*` lines of a block comment. In code that doesn't parse, the
brackets around the line decide, unless the tree's only errors come after
the line (a block being typed, closed by the parser with a missing
bracket).

Correctness is measured against the author's formatters (§24.6): for
formatter-clean code, reindenting every line must change nothing.

### 15.6 Structure-aware commands

- **Words and symbols**: word characters are letters, digits, and the
  punctuation the Emacs mode's syntax table makes word constituents: `$`
  in Go, Rust, JSON, C and Protobuf; `$` and `%` in YAML, TOML, HCL,
  Starlark, Diff, go.mod, Dockerfile and justfile; `%` in Makefiles; `$`,
  `%` and `'` in text; none in JavaScript/TypeScript, Python, shell and
  SQL. `M-f`/`M-b`/`M-d` move by words, so `M-f` stops inside `foo_bar`.
  Symbol characters are the word characters plus the symbol constituents
  of the mode's syntax table: `_` everywhere, `$` in JS/TS, and more in
  YAML, shell, SQL and Makefiles (the language table in `noel-syntax`
  lists them).
- **Sexps** (`C-M-f`, `C-M-b`, `C-M-k`, `C-M-SPC`, `C-M-t`, `C-M-u`, `C-M-d`):
  brackets and strings come from the syntax tree, which knows which
  brackets are code and which are in strings or comments. Everything else
  is a symbol. Without a tree, fall back to scanning characters. This is
  how the syntax-table modes move, and the step the tree-sitter modes'
  motion starts from (below).
- **Defuns** (`C-M-a`, `C-M-e`, `C-M-h`): per-language node types (Go
  `function_declaration` and `method_declaration`, Rust `function_item` and
  `impl_item`, and so on).
- **In tree-sitter modes** (JSON, Rust, Go, TypeScript, TSX, JavaScript,
  YAML, whose `C-M-f` alone still scans characters, TOML, shell, C and
  Python), sexps and defuns move as
  treesit's commands do (`crates/noel-syntax/src/structure/treesit.rs`):
  - Each language names the node kinds that are its lists and defuns,
    noel's own kinds, checked against the oracle's recordings.
  - `C-M-f`, `C-M-n`, `C-M-u` and `C-M-d` take the step the character scan
    above takes, if it stays inside the list around point and doesn't pass
    the next list. Otherwise they go past the next list, or fail with "No
    more list to move across", naming the list's last (or first) token.
  - `show-paren-mode` matches the first and last tokens of a list, and
    falls back to the character scan elsewhere.
  - `C-M-a` and `C-M-e` move between defun nodes, nested ones included:
    without entering one, then to the start of the line if only blanks
    are before it, or to the next line if only blanks are after it.
  - `C-M-h` is lisp.el's `mark-defun` over those motions.
  - `blink-matching-paren` searches the text before point alone, parsed
    on its own, as Emacs does when it narrows the buffer to it.
  - In Python, as python-ts-mode has it, `C-M-f` moves over sexp nodes,
    nearly every node, keywords and operators too, but scans characters
    in strings and comments; `C-M-n` and `C-M-u` go by those sexps, by the
    tree alone, and `C-M-d` into lists.
  - `C-M-t` swaps the named nodes before and after point, falling back to
    the character scan's sexps where there aren't any.
  - `M-q` outside comments and strings reindents the innermost defun
    around point, or says "No defun detected at point".
  - Strings still come from the tree where the mode's syntax table
    disagrees: go-ts-mode gives a raw string's backquotes no string
    syntax, so Emacs takes a bracket or `//` in one for code; noel
    doesn't. rust-ts-mode starts a raw string at its quote, so `r` is a
    symbol of its own; noel moves over `r"..."` as one string.
- **Comments**:
  - `M-;` (`comment-dwim`) comments or uncomments an active region;
    otherwise it jumps to the line's comment, or inserts one at
    `comment-column` (32), or at the code's indentation on a blank line.
  - `C-x C-;` comments the current line.
  - `M-j` continues a comment on a new line.
  - Each language has single-line and block comment syntax.
- **Paren matching** (`show-paren-mode`): when point is just before an
  opening bracket or just after a closing one, highlight both brackets after
  `show-paren-delay` (0.125 s), using `show-paren-match`, or both in
  `show-paren-mismatch` if they don't match. Typing a closing bracket whose
  partner is off-screen shows "Matches `<line text>`" in the echo area
  until the next key (`blink-matching-paren`); a mismatch says "Mismatched parentheses", and
  a closer with no opener "No matching parenthesis found".
- **Filling**: `M-q` is `fill-paragraph` in text, YAML, TOML and Diff,
  which fills the paragraph at or after point to `fill-column`. Paragraphs
  are separated by blank lines; lines after the first take the second
  line's prefix (blanks and list or quotation marks, as adaptive fill
  finds them), and sentences that ended with two spaces or a line keep two
  spaces. In programming modes `M-q` is `prog-fill-reindent-defun`: in a
  comment or string, or before a `#` comment on the line, it fills the
  paragraph there; elsewhere it reindents the defun around or before
  point. In C and Protobuf it is CC Mode's `c-fill-paragraph`, which only
  fills comments and strings.
  - A line comment's paragraph is the lines with the same marker (`//`,
    `///`, `#`, `--`) in the same column, up to a line with only the
    marker; its text is refilled behind the marker. A comment after code
    continues in its column.
  - A block comment keeps `/*`, its ` * ` lines and `*/`; a string keeps
    its quotes. A Python docstring's closing quotes go on a line of their
    own after a blank one (python-mode's `pep-257` style).

  `C-x f` sets `fill-column`.
- **imenu** (`M-g i`): a definition chosen by name from the buffer's index
  (`noel_syntax::imenu`). Each language's index is the one the author's
  Emacs mode builds, or, where that mode builds none, the one the oracle
  Emacs's tree-sitter mode builds; protocol buffers, which have neither, get one
  in that style. The rules are noel's own, compared with recordings of
  what the modes build (`just imenu-dumps`), with the deliberate
  differences listed in `tests/imenu/known-divergences.txt`. Where a mode
  reads definitions from lines, so does noel, so that code being written
  doesn't hide the rest; the syntax tree tells comments and strings, and a
  buffer without one is parsed for the index. The index is kept, with
  markers for its positions, until `*Rescan*` or a revert.

## 16. isearch and query-replace

**isearch** (`C-s`, `C-r`, `C-M-s`, `C-M-r`) is a nested loop with a stack
of states (search string, point, success, wrapped) that `DEL` pops.

- Prompts: `I-search:`, `Failing I-search:`, `Wrapped I-search:`,
  `Overwrapped I-search:`, `Regexp I-search:`, `I-search backward:`.
- `C-s`/`C-r` again finds the next or previous match, and switches
  direction. With an empty string they reuse the last search.
- `M-s w` and `M-s _` search for words or symbols with any characters
  that aren't part of them between (`Word I-search:`, `Symbol I-search:`),
  as the buffer's mode has them, and toggle those modes inside isearch;
  `M-s .` searches for the symbol at point. The ends must be at word or
  symbol boundaries, except the last word's end while typing. `M-%` from
  such a search replaces whole words or symbols. The search ring, and
  `M-%`'s defaults, remember a search's case folding and words or
  symbols, as Emacs keeps them on the string.
  - `C-w` yanks the next word from the buffer into the search string.
  - `M-y` yanks the newest kill.
  - `M-e` edits the search string in the minibuffer.
  - `M-c` toggles case sensitivity, `M-r` toggles regexp search.
  - `M-%` and `C-M-%` switch to `query-replace` with the current string.
- `C-g` first removes the part of the string that fails to match. If the
  whole string matches, it cancels and returns to the starting point.
- `RET` exits at the match. Any other command key exits and then runs
  (§11.5).
- Exiting leaves the mark at the starting point ("Mark saved where search
  started"). The current match uses the `isearch` face. Other visible
  matches get `lazy-highlight` after a short idle delay (0.25 s).
- A failed search followed by `C-s` wraps around the buffer.

**query-replace** (`M-%`) and **query-replace-regexp** (`C-M-%`, `qrr`):

- Prompts `Query replace (default foo → bar): ` for the search string, then
  the replacement, both with history.
- Answers:
  - `SPC`/`y`: replace; `DEL`/`n`: skip;
  - `!`: replace the rest; `.`: replace this one and stop;
  - `,`: replace and stay; `^`: go back to the previous match;
  - `q`/`RET`: exit; `E`: edit the replacement; `u`/`U`: undo the last or
    all replacements; `?`: help.
- Limited to the region when one is active. Case is preserved in
  replacements (§8.6).
- How undo groups replacements must match Emacs; check it with the oracle.
- Ends with `Replaced 3 occurrences`.

Also in the search set: `replace-string`, `replace-regexp`, `how-many`,
`flush-lines` and `keep-lines`.

## 17. Files

### 17.1 Opening

`C-x C-f`, `C-x 4 f` and `C-x C-v`, plus command-line arguments:
`noel [-nw] [-q|-Q] [+LINE[:COL]] FILE...`. `-nw` is accepted and ignored
so shell aliases keep working, and `-q`/`-Q` skip the user config.

- A missing file opens an empty buffer with the message `(New file)`.
- A directory gives the error `/path/ is a directory` (there is no Dired).
- A file larger than `large-file-warning-threshold` (10 MB) asks
  `File x is large (12.3 MiB), really open? (y or n)`.
- An unreadable file gives an error.
- A file without write permission opens read-only (`%%`).
- Opening a file that is already open switches to its buffer. Paths are
  compared after resolving symlinks, as with Emacs's `find-file-existing-other-name`.

`C-x p f` (`project-find-file`) completes over the files of the current
project, as project.el's defaults have it: the Git repository containing
the buffer's directory (a submodule's parent), whose files are what
`git ls-files -c --exclude-standard --sparse -o --deduplicate` lists
(`--sparse` from git 2.35, `--deduplicate` from 2.31), but for the
directories it lists, plus the submodules'. With no files it says
`Empty file list`.
Candidates are relative to their common directory and complete with the
`substring` style first. Outside a repository it asks for a project: one
used earlier in the session (noel doesn't save the list, as Emacs does),
or any directory, whose files are then all those under it. Only Git is
recognized. `C-x p c`, `C-x p !` and `C-x p &` run `compile`, `M-!` and
`M-&` in the project's root; `C-x p b` switches among the buffers whose
directory is in the project; `C-x p k` kills those that visit files or
are in compilation, diff, fundamental or special modes, or hold `M-&`'s
output, after asking.

The `C-x x` prefix has Emacs 28's buffer commands: `g` reverts without
asking when nothing would be lost, `u` renames the buffer uniquely, `i`
inserts another buffer, `r` renames and `t` toggles truncation.

### 17.2 Encoding and line endings

- The file must be valid UTF-8. Invalid UTF-8 opens read-only with a warning
  in v1; editing other encodings is a non-goal.
- A UTF-8 BOM is removed on load and written back on save.
- If the file's first line ends in CRLF and so does every other line, the
  buffer holds LF only, remembers `eol = Dos`, and shows `\` in the mode
  line. Saving writes CRLF.
- Mixed line endings are kept as they are, so the CRs show as `^M`, as in
  Emacs.

### 17.3 Saving

`C-x C-s`, `C-x C-w`, `C-x s` (`save-some-buffers`, with answers
`y`/`n`/`!`/`q`/`.`), and exiting with `C-x C-c`. The question also takes
`M-~`, which skips the buffer and marks it unmodified; `d`, which shows
the buffer's changes in `*Diff*`, and `C-r`, which shows the buffer, both
asking again; `C-f`, which quits and shows the buffer; `C-h` and `?`,
which explain the answers; and, as `map-y-or-n-p` takes them from
`query-replace-map`, `C-l` and the scrolling keys. What they show goes
away when the questions are over (`save-window-excursion`), but for the
selected window's point. As in Emacs 31, the question is read in the
minibuffer (`map-y-or-n-p-map`): a character that isn't an answer says
`[Type C-h for help]` after it, and other keys do what they do in the
minibuffer, so `ESC y` is `M-y`. `query-replace-map`'s answers that mean
nothing here (`e`, `^`, `U`) say `Type C-h for help` for a second. Each
answer is shown after the question. The terminal's `<escape>` key isn't
an answer, as noel can't tell it from the `ESC` of a Meta key.

`M-x diff-buffer-with-file` runs `diff -u` on a buffer's file and a copy
of the buffer, showing the command, the diff and `Diff finished` in
`*Diff*`. A read-only diff takes diff-mode's keys there: `n` and `p`
between hunks, special-mode's (`g` runs the diff again), and in any diff
`RET`, `o` and `C-c C-c` (`diff-goto-source`) go to the text the hunk at
point changes, in the file its header names, found near the hunk's line as
either side has it, case mattering (on a removed line, the new side if the
file has both), or ignoring whitespace. Any diff takes the read-only keys
with Meta (`M-n`, `M-RET`), but not special-mode's, so `M-DEL` kills a
word there. A hunk whose lines aren't what its header counts is an error,
or offered to be mended (`diff-sanity-check-hunk`); `\ No newline at end
of file` lines are fine. `C-c C-f` (`next-error-follow-minor-mode`) goes
to the source of each hunk line point moves to, as Emacs does.

1. An unmodified buffer reports `(No changes need to be saved)` and runs no
   formatter.
2. If the file changed on disk since it was read or saved (mtime or size),
   ask `x has changed since visited or saved.  Save anyway? (y or n)`.
3. Run the formatter (§19).
4. Write.
   - By default, write in place, as Emacs does with
     `make-backup-files nil`. That keeps the inode, hard links, ownership
     and permissions, and follows symlinks. Then `fsync`.
   - `file-precious-flag` instead writes a temporary file in the same
     directory, copies the mode bits, and renames it over the original.
5. Update `saved_tick`, mtime and size, delete the auto-save file, and show
   `Wrote /path/to/file`.

The final newline is never added (`require-final-newline nil`).

### 17.4 Files changed outside noel

On `FocusIn`, on switching to a buffer, and before saving, compare the
file's mtime and size with what was recorded:

- If the buffer is unmodified and `auto-revert` is off (the default), show
  `x changed on disk; M-x revert-buffer to reload`.
- The first edit of an unmodified buffer whose file changed asks
  `x changed on disk; really edit the buffer? (y, n, r or C-h)`, as Emacs's
  `ask-user-about-supersession-threat` does. `y` makes the edit, `n` signals
  `File changed on disk: /path/to/x`, and `r` rereads the file and signals
  `File reverted: /path/to/x`. If only the timestamp changed and the
  contents still match the buffer, there is no question: the new timestamp
  is recorded, as `userlock--check-content-unchanged` does.

`M-x revert-buffer` asks for confirmation and reloads, keeping point where
possible. Undoing the reread brings back the text before it, modified, as
the file's modification time has changed since.

With `global-auto-revert-mode` on, an unmodified buffer whose file changed
is reread instead of pointed out, saying `Reverting buffer ‘x’`: when it is
switched to, on `FocusIn`, and every `auto-revert-interval` (5) seconds for
every file buffer, where Emacs uses file notifications. Point and window
points at the end of the buffer stay at its end.

### 17.5 Auto-save

With `auto-save-default`, on as in Emacs, a modified buffer is auto-saved after `auto-save-interval` (300) input events
or `auto-save-timeout` (30 s) idle. Unlike Emacs's default of `#file#` next
to the file, the copy is written to
`$XDG_STATE_HOME/noel/auto-save/!path!to!file` (Emacs's `!`-mangled naming),
to keep repositories clean.

The copy is deleted after a successful save, or when the buffer is killed
without saving. Opening a file with a newer auto-save shows
`x has auto save data; consider M-x recover-this-file`. All modified buffers
are auto-saved on a crash or a fatal signal (§22), whatever
`auto-save-default` says.

## 18. Processes

All subprocesses run through one `ProcessTable`:

- Spawned with `sh -c COMMAND` in the buffer's `default_directory`, with
  stdout and stderr merged into one pipe and stdin either closed or fed
  from a string. Formatters run a program and its arguments instead, with
  stderr kept apart.
- Environment: `TERM=dumb` and `NOEL=1` are added.
- Asynchronous processes (`M-x compile`, `M-&`) have a reader thread,
  which sends what it reads, and a waiter thread, which sends the exit
  status, through the table's channel; each send wakes the event loop
  (`Event::Wake`). The main loop decodes UTF-8 (lossy for broken bytes,
  keeping a sequence a read cut in two), appends to the process's buffer,
  and runs the sentinel once the process has exited and its output has
  ended, or 200 ms after it exited if something it started holds the pipe
  open.
- Synchronous ones (`M-!`, `M-|`, formatters) are waited for by the
  command, which `C-g` and a timeout can cut short.
- Each process gets its own process group, so killing it also kills its
  children. `kill-compilation` sends `SIGINT` to the group; exiting noel
  sends `SIGKILL`.

**`M-x compile`**:

1. Save modified buffers without asking (`compilation-ask-about-save nil`).
2. Run `compile-command` (default `make -k -jN `, N being two thirds of the
   processors rounded up, as compile.el has it; overridable per project, §20)
   without prompting (`compilation-read-command nil`); `C-u M-x compile`
   prompts with history.
3. Stream output into `*compilation*`, with Emacs's header and footer
   (`Compilation started at ...`, `Compilation finished at ..., duration
   N s`).
4. The mode line shows `:run`, `:exit [N]`.

In `*compilation*`:

- `g` runs `recompile`; `C-c C-k` kills the compilation.
- `RET` on an error, `M-g n`/`M-g M-n`/``C-x ` `` and `M-g p` jump to the
  error, showing the source in another window and briefly highlighting the
  error line.
- A `=>` arrow marks the current message, as Emacs's overlay arrow does on
  a terminal.
- Basic SGR color sequences in the output are turned into faces; others are
  removed.

**Error patterns**: each pattern has fixtures captured from the real tool.

| Pattern | Example |
|---|---|
| GNU style | `file:line:col: message`, `file:line: message` (Go compiler and vet, gcc, buildifier) |
| rustc/cargo (`rust`, `rust-panic`) | `error[E0308]: ...` with ` --> src/main.rs:12:5` under it, one message over both lines; `thread 'main' (12) panicked at src/main.rs:2:5:`. A backtrace's `at ./src/main.rs:8:5` is the `ada` rule's, which takes `./src/main.rs:8` for the file, as it does in Emacs |
| ruff | `F401 ...` or `invalid-syntax: ...` with ` --> pkg/app.py:1:8` under it |
| GCC's nested notes | `  • note` with `    demo.cc:13:6:` under it |
| Ansible | `fatal: [host]: FAILED!`, `[WARNING]:`, `[ERROR]:` (no file), `included: FILE`, `Origin: FILE:LINE:COL` |
| TypeScript | `src/a.ts(12,5): error TS2322` and `src/a.ts:12:5 - error TS2322` |
| Go test | `    foo_test.go:12: message`, relative to the package directory |

Lines containing `warning:` or `note:` get warning or info severity.
The rules are the oracle Emacs's own, which are all the author's Emacs
has: its config has no rust-mode, whose rules for rustc and cargo came
first.

**Shell commands**:

- `M-!` runs a command, waiting for it; `C-g` kills it. The output, with
  error output mixed in, goes to the echo area if it fits there (a quarter
  of the frame, `max-mini-window-height`) and `*Shell Command Output*`
  isn't already shown; otherwise that buffer is shown in another window,
  from the top. `C-u M-!` inserts the output at point, leaving the mark
  after it. A command ending in `&` runs as with `M-&`.
- `M-|` sends the region as input. `C-u M-|` replaces the region with the
  output, leaving point and the mark around it.
- `M-&` runs the command in the background, with output in
  `*Async Shell Command*` (`shell-command-mode`, whose mode line shows
  `:run`, then `:no process`), and says how it ended in the echo area
  (`make: finished.`). While a command runs there, another asks
  `A command is running in the default buffer.  Use a new buffer?` and uses
  `*Async Shell Command*<2>` (`async-shell-command-buffer`). The command
  gets no input: Emacs's buffer is a comint buffer, which noel doesn't
  have.
- With no output, the echo area says how the command ended, in Emacs's
  words: `(Shell command succeeded with no output)`,
  `(Shell command failed with code 1 and no output)`. Otherwise the output
  is shown, and the output buffer's mode line says ` - Exit [1]`.
- `shell-command-dont-erase-buffer` keeps old output.
- `TAB` in the prompt completes a program name from `PATH` where a command
  goes, and a file name elsewhere.

On exit with running processes, ask
`Active processes exist; kill them and exit anyway? (yes or no)`.

## 19. Formatting on save

```toml
[language.go.format-on-save]
command = ["goimports"]                     # stdin → stdout
quiet = true
[language.typescript.format-on-save]
command = ["dprint", "fmt", "--stdin", "{file}"]
```

A language's formatter is the project config's, once the project file is
trusted (§20), else the user config's. As in `emacs -Q`, which runs
nothing before saving, there is none built in. The project config turns
the user's off with `format-on-save = false`, which needs no trust.

With `quiet = true`, a formatter runs as a `before-save-hook` that checks
`executable-find` first, such as the author's for goimports: only if
installed, saying nothing then, and when it fails just `goimports
failed`. The steps below are for one that isn't quiet.

1. When a buffer with a formatter is saved (§17.3 step 3), send its text to
   the command's stdin, in the file's directory. `{file}` expands to the
   file's path.
2. The command waits for the result, through the process layer's
   `run_sync`, which reads and writes the pipes on threads. `C-g` cancels
   the formatter **and the save**, as quitting a `before-save-hook` does
   in Emacs. So does the timeout, `noel-format-timeout` (10 s; 0 means
   none), with `goimports timed out after 10 seconds`. Neither Emacs nor
   the author's packages have a timeout, hence the noel name.
3. **Exit 0**: compute a line diff between the buffer and the output
   (`similar`) and apply the hunks from last to first with `Text::replace`,
   as one undo group. Point, mark and window starts move with the edits, the
   way `gofmt-before-save` behaves with its RCS patch. Two refinements keep
   them on the same characters where the RCS patch would move them to the
   start of a hunk: lines that differ only in whitespace are paired in the
   diff (a reindented block is one edit per line), and each edit leaves
   out what its ends have in common with the new text. Output that is
   empty for a non-blank buffer counts as a failure, so a misconfigured
   command (`dprint fmt` without `--stdin`) can't empty the buffer.
4. **Non-zero exit**: show stderr (or stdout, or the exit code, if stderr
   is empty) in `*<name> Errors*` (e.g. `*goimports Errors*`) in
   compilation mode, so errors can be jumped to, and save the unformatted
   text, as `gofmt-before-save` does. As in go-mode and `dprint.el`, a
   `<name> errors:` line comes first, and `<standard input>` and `<stdin>`
   become the file's name. The next success kills the buffer, and the
   window made for it.
5. Write the file.

Messages follow go-mode's `gofmt`: `Applied goimports`, `Buffer is already
formatted` (go-mode: `gofmted`), `Could not apply goimports`; saving then
shows `Wrote ...` over them. A formatter that can't be started doesn't
stop the save, unlike in Emacs, where the error leaves `before-save-hook`:
the file is written and Emacs's error, `Searching for program: No such file
or directory, goimports`, is shown after `Wrote`.

`M-x format-buffer` runs the formatter without saving.

## 20. Configuration

- **User config**: `$XDG_CONFIG_HOME/noel/config.toml`. Keys use Emacs
  setting names.
- **Errors**: problems in the config (unknown key, wrong type, unknown
  command) are listed in `*Warnings*` at startup. They never prevent
  startup. `noel --check-config` validates and exits.
- **Project config**: the nearest `.noel.toml` going up from the file,
  read when the file is visited. It may set per-buffer settings and
  `compile-command` in `[settings]` and `[language.NAME]`, and formatters
  in `[language.NAME.format-on-save]`; other sections and global settings
  are warned about in `*Warnings*`. Settings that run programs
  (`compile-command`, formatters) require trusting the file once:
  `Trust /path/.noel.toml? (y or n)`, asked when one would first be used,
  never when visiting. Until then they are ignored, and the user config's
  or the built-in ones apply. The answer is stored in the state
  directory's trust store, like Emacs's safe-local-variable checks for
  `.dir-locals.el`: `trust/!path!to!.noel.toml` holds `yes` or `no` and
  the text it was about, so either answer holds until the file changes.
  `M-x compile` gets its command from `project::compile_command`, which
  asks.

```toml
[settings]
fill-column = 76
tab-width = 4
indent-tabs-mode = false
use-short-answers = true
scroll-conservatively = 9999
uniquify-buffer-name-style = "forward"
confirm-nonexistent-file-or-buffer = "nil"   # a symbol: "nil", not false
frame-background-mode = "dark"     # or "light"; default: detect
noel-osc52-clipboard = true

[aliases]
qrr = "query-replace-regexp"

[keys.global]
"C-c c" = "compile"

# (put 'upcase-region 'disabled nil)
[disabled-commands]
upcase-region = false

# What a mode hook would set.
[language.go]
tab-width = 4
indent-offset = 4
format-on-save = { command = ["goimports"], quiet = true }

[language.typescript]
indent-offset = 2

[language.sql.format-on-save]
command = ["pg_format", "-s2", "-g", "-u1", "-"]

[faces]
font-lock-comment-face = { fg = "chocolate1" }
```

The built-in defaults are `emacs -Q`'s (§2.3), so a config holds what an
init file would change: `setq-default`s in `[settings]`, mode hooks'
settings in `[language.NAME]`, which beat the mode's own as a hook's do,
and `defalias`es in `[aliases]`. A setting whose Emacs value is nil and
whose noel kind is a number takes the number its doc string names for
nil (`split-height-threshold = 65535`). `just config-diff` compares the
config with an Emacs config, `~/.emacs.d` or `$EMACS_DIR`, loaded in batch:
it lists every setting, language setting, disabled command or alias the
two give different values (`noel --print-settings` prints noel's side).

## 21. Event loop and threads

```rust
enum Event {
    Key(Key), Paste(String), Resize { cols: u16, rows: u16 }, FocusIn, FocusOut,
    Signal(Signal),
    /// Work finished on another thread (a background parse, process output):
    /// look again.
    Wake,
}
```

Threads other than the input thread don't put their results in the event
queue: they keep them where the editor looks (the process table's channel,
a parse worker's result) and send `Wake`.

- **Main thread**: owns `Editor`. It waits with
  `rx.recv_timeout(next_timer_deadline)`, handles everything already queued,
  and redisplays only when no input is pending. Timers (the clock, auto-save,
  show-paren delay, lazy highlight, `echo-keystrokes`) are deadlines checked
  by the loop, with no timer thread.
- **Input thread**: termina reader to `Event`s, sets the quit flag (§11.6).
- **Process threads**: a reader and a waiter per asynchronous subprocess,
  and readers for a synchronous one while its command waits (§18).
- **Workers**: formatters, background parsing. They are short-lived, take
  copies of what they need (an O(1) rope clone), and report through the
  channel.
- **Signals** (`SIGHUP`, `SIGTERM`, `SIGTSTP`, `SIGCONT`) arrive as
  `Event::Signal`. Window resizes arrive from termina as `Resize`.

Nested command loops (§11.5) call the same `next_event()` function, so
everything keeps working while a prompt is open.

## 22. Robustness

- **Commands run inside `catch_unwind`.** A panic is logged to `*Messages*`
  and to `$XDG_STATE_HOME/noel/crash.log` with a backtrace, triggers an
  auto-save of every modified buffer, and shows `noel bug in <command>:
  <message>`. Editing continues. `Text::replace` checks everything before it
  changes anything, so a panicking command does not leave half an edit
  behind.
- **Redisplay panics** are caught too. Two in a row cause an auto-save of
  everything, restore the terminal, and exit with a message.
- **A panic anywhere else** in the command loop is caught by the binary,
  which logs it the same way, auto-saves every modified buffer and exits
  with status 70.
- **The panic hook** restores the terminal before printing anything. After a
  caught panic, the next frame takes the terminal back and repaints.
- **`M-x debug-panic`** (debug builds only) panics on purpose to test all
  this. With a prefix argument, the next two redisplays panic instead.
- **`SIGHUP` or `SIGTERM`** (a closed terminal or an SSH drop): auto-save all
  modified buffers, restore the terminal if one is still there, and exit.
  Emacs does the same.
- **Invariant checks in `noel-text` are always on**, including in release
  builds. They use explicit checks, not `debug_assert!`. Detecting a broken
  invariant is better than corrupting a file.

## 23. Performance budgets

| Operation | Budget |
|---|---|
| Key press to flushed frame, 100 KB file | p99 < 2 ms |
| Key press to flushed frame, 10 MB file (no syntax) | p99 < 8 ms |
| Incremental reparse after typing | < 5 ms (measured ≈ 1 ms, 90 KB Rust file) |
| Highlighting a visible screen | < 1 ms |
| Open 10 MB file to first frame | < 300 ms |
| Startup to first frame (`noel file.rs`) | < 50 ms |
| Memory | < 3 × file size, plus a fixed overhead |

`just bench` replays recorded key sequences through the headless
editor and reports per-key latency. Benchmarks run before and after any
change to the text, syntax or display code.

## 24. Testing

### 24.1 Unit tests

Every crate has unit tests.

### 24.2 Property tests

With `proptest`:

- random edit sequences on `Text` must agree with a `String` model;
- markers stay ordered and in bounds;
- undoing everything restores the original text and the unmodified flag;
- undo then redo is a no-op;
- the Emacs regex translator agrees with an Emacs-generated corpus;
- random key sequences never panic.

### 24.3 Headless integration tests

```rust
Harness::new().file("t.rs", "fn main() {\n    foo(bar);\n}\n")
    .keys("C-n C-a C-k C-k C-y C-y")
    .assert_text("fn main() {\n    foo(bar);\n    foo(bar);\n}\n");
```

Screens are compared as `insta` snapshots of the `Grid` rendered as text,
with a second rendering that shows faces.

### 24.4 Emacs batch oracle

Cases live in `tests/oracle/`, one file each:

```
# kill-line twice appends; yank twice
--- file t.rs
fn main() {
<point>    foo(bar);
}
--- keys
C-k C-k C-y C-y
```

- `just oracle` runs each case in `emacs -Q --batch` with
  `harness.el`. The harness makes `emacs -Q` deterministic (§2.3), queues
  the keys in `unread-command-events`, and enters `recursive-edit`, so
  Emacs's real command loop runs the keys (undo boundaries, `last-command`,
  amalgamation). Once the queue is empty, a `post-command-hook` dumps the
  buffer text, point, mark, whether the mark is active, the top of the kill
  ring and the last message. This works (verified).
- The results are committed as `*.expected.json`, so `cargo test` checks
  noel against them without needing Emacs installed.
- Limits:
  - Batch Emacs has no real window, so window and scrolling commands can't
    be tested here; use §24.5.
  - Prompts must be answered within the key sequence.
  - Every buffer is in text mode unless a case names a mode
    (`--- mode go-ts-mode`), which the harness turns on as `tests/author.el`
    has it, loading the author's packages from `~/.emacs.d` for the
    languages Emacs has no mode for. Indentation is also checked against
    the formatters (§24.6).
  - Cases check `emacs -Q`'s behavior unless they say otherwise: `--- set
    NAME VALUE` sets a setting, as an init file would, in both Emacs and
    noel, so the author's settings have cases too. Headless tests set
    them with `Harness::set`.

### 24.5 Emacs terminal oracle

For display behavior:

- Run `emacs -nw -Q -l harness-tty.el` in a pseudo-terminal at standard
  sizes: 80×24, 100×30 and 200×50. Only the last is wider than the
  150-column split threshold, so both window-splitting paths are covered.
  Send keys, and parse the output into screen text with the `vt100` crate.
- Compare that with noel's grid as text, masking the clock and load
  average.
- Covers: scrolling, `C-l`, continuation and truncation glyphs, the mode
  line, window splitting, `*Completions*` and `*compilation*` placement,
  `C-v` at the end of the buffer.
- Feasibility was checked by capturing a real `-nw` mode line through
  `script`.

### 24.6 Indentation round trips

Take formatter-clean files (output of `gofmt`/`goimports`, `rustfmt`,
`dprint`, `buildifier`, `terraform fmt`, `pg_format`), strip all
indentation, run `indent-region`, and require the original back. The corpus
comes from the author's own repositories (kept outside the repo) plus small
committed samples.

### 24.7 Error pattern fixtures

Output in `tests/compile/fixtures/`: captured from `go build`, `go vet`,
`go test`, `cargo build`, `cargo test`, `cargo run`, `gcc`, `make -k` and
`ruff check`, and written from the documented formats of `tsc`,
`terraform validate`, `buildifier --lint=warn`, `ansible-playbook` and
GCC 15's nested diagnostics, which aren't installed. `just
compile-oracle` loads each into `compilation-mode` in the oracle Emacs
and records, per line, the messages Emacs finds (rule,
severity, file, line, column, end) and the faces it gives; it also records
what `ansi-color` does with a corpus of SGR sequences. `cargo test` checks
the pattern parser and SGR filter against the recordings, with deliberate
differences listed in `tests/compile/known-divergences.txt`.

### 24.8 Formatter tests

Small fake formatter scripts cover success, failure, timeout and huge output.

### 24.9 Fuzzing

`cargo fuzz` targets: key sequences into the headless editor, and the Emacs
regex translator.

## 25. Development environment

- **Toolchain**: noel builds with clang 21 from `/opt/llvm-21`. The
  author's `~/.cargo/config.toml` sets it as the linker (with `lld`), and as
  `CC`, `CXX` and `AR` for C code compiled by build scripts, such as the
  tree-sitter grammars; the repository has no cargo config of its own.
  Verified: a test build was linked by LLD 21.1.6 and its C code compiled by
  clang 21.1.6.
- **Git**: `.gitignore` ignores `target/` and `third_party/emacs/`, a
  210 MB source export with no `.git`.
  `third_party/emacs-version.txt` stays tracked, and `just fetch-emacs`
  restores the snapshot from the commit it names, using the emacs-mirror
  GitHub archive. Verified: the fetched tree is identical to the current
  one.
- **`AGENTS.md`** (top level) should cover:
  - this document and the roadmap;
  - `third_party/` is read-only and its `CLAUDE.md`/`AGENTS.md` don't apply;
  - the oracle Emacs (§4) is the oracle, and how to add an oracle case;
  - development commands are `just` recipes;
  - code style follows the surrounding code;
  - every new command needs an oracle case or an explanation of why it
    can't have one.
- **`justfile`**: the top-level `justfile` holds the development commands.
  Run `just` to list them. Recipes that run `cargo` need the workspace, which
  phase 0 creates.

  | Recipe | What it does | Available from |
  |---|---|---|
  | `just build`, `just test`, `just run ARGS` | Build, test, or run noel | phase 0 |
  | `just fmt`, `just fmt-check`, `just lint` | `cargo fmt`; `cargo clippy` with warnings as errors | phase 0 |
  | `just layering` | Fail if `noel-core` depends on `termina` (§7) | phase 0 |
  | `just check` | `fmt-check`, `lint`, `layering` and `test`: what must pass before a commit | phase 0 |
  | `just bench` | Benchmarks (§23) | phase 1 |
  | `just fetch-emacs` | Download the Emacs snapshot pinned in `third_party/emacs-version.txt` | now |
  | `just install-emacs` | Build the pinned Emacs commit into `/opt/emacs-REV` and link `/opt/bin/emacs`, the oracle Emacs (§4) | now |
  | `just oracle` | Regenerate batch oracle expectations with the oracle Emacs (§24.4) | phase 0 |
  | `just oracle-tty` | Record terminal oracle screens with the oracle Emacs (§24.5) | phase 3 |
  | `just regex-oracle` | Record the oracle Emacs's regexp matches for the search corpus (§8.6) | phase 4 |
  | `just sync-queries` | Copy highlight queries from the grammar crates at their pinned versions (§15.2) | phase 5 |
  | `just grammars` | Regenerate the vendored grammars' parsers with the pinned tree-sitter CLI and run their tests; `just grammars check` fails if one is out of date (§15.1) | phase 6 |
  | `just sql-referee [FILES]` | Check SQL with Postgres's parser (`pglast`, through `uv`) and SQLite's, beside the vendored SQL grammar: with no files, each example of noel's grammar changes; with files, how each fares (§15.1) | phase 6 |
  | `just highlight-dumps` | Record the author's Emacs's faces for the highlight samples (§15.4) | phase 5 |
  | `just imenu-dumps` | Record the imenu index the author's Emacs modes, or Emacs's tree-sitter modes, build for the samples in `tests/imenu` (§15.6) | phase 6 |
  | `just compile-oracle` | Record the oracle Emacs's messages, faces and SGR handling for the error-pattern fixtures (§24.7) | phase 6 |

## 26. Open questions

None at the moment.

Resolved on 2026-10-25:

- **License**: MIT, chosen on 2026-10-27; no Emacs code is copied or translated (§4, D12).
- **Mojo**: out of scope.
- **Toolchain**: clang 21 from `/opt/llvm-21` (§25).
- **Development commands**: a top-level `justfile` (§25).
- **Clipboard reading**: `C-y` never reads the system clipboard, as in
  Emacs. The terminal's paste covers it (§9.4).
- **Auto-save location**: a separate state directory (§17.5).
- **Features beyond the author's config**: none are used, so Dired, `M-x shell`, VC,
  `M-x man`, `M-x grep`, `occur`, registers and rectangles are non-goals
  (§2.2).
- **Terminal sizes**: standard sizes (§24.5).

## Appendix A: verification log (2026-10-25)

| Claim | How it was verified |
|---|---|
| ropey 2 (`2.0.0-beta.1` and `2.x` at `dd48740`) works with tree-sitter 0.27 and regex-cursor 0.1.5 | Test program: incremental parsing via `parse_with_options` reading rope chunks, a highlight query over a byte range with `#eq?` reading rope text, and a regex search across chunk boundaries through a `ChunkCursor` adapter, on a 90-chunk file. |
| Form feed is not a line break with `metric_lines_lf` | Same program: 4001 lines counted for 2000 × (`fn` line + `^L` line). |
| regex-cursor supports `\<`, `\>`, `\b{start}`, `\b{end}` | Compiled them in a test. |
| All §15.1 grammar crates load in tree-sitter 0.27 | Each parsed a sample (ABI 14 or 15) and its highlight query compiled. `tree-sitter-gomod` 1.0.1 failed: it depends on tree-sitter 0.20, so it was later vendored (2026-10-26) with the Dockerfile and just grammars, regenerated at ABI 15 with tree-sitter CLI 0.27.1. |
| TypeScript needs the JavaScript highlight queries | TS alone has 5 capture names; TS+JS has 22; TSX with JSX has 24. All compiled. |
| Emacs defaults quoted in this document | Read from the oracle Emacs in batch mode: `split-width-threshold` 150 (160 in Emacs 30.1), `recenter-redisplay` `tty`, `xterm-store-paste-on-kill-ring` t, `kill-ring-max` 120, `comment-column` 32 (40 is `*scratch*`'s local value, which an earlier check read by mistake), `completion-styles`, and the face specs in §13.5. |
| Batch oracle via the real command loop | `harness.el` with `unread-command-events` + `recursive-edit` produced correct results, including undo boundaries and amalgamation. |
| Mode line layout | Captured from `emacs -nw -Q` running under `script`. |
| `C-y` inserts at the yank pointer, which `M-y` moves | Oracle run: after killing `aaa`, `bbb` and `ccc`, the keys `C-y M-y C-a C-y` leave `bbb  bbb`. |
| Emacs `-nw` clipboard behavior | Read the oracle Emacs's `term/xterm.el` and `term/tmux.el`. OSC 52 copying is turned on for xterm-like terminals that report version 203 or later. The clipboard query for yanking is never turned on automatically. Under tmux, neither is turned on. |
